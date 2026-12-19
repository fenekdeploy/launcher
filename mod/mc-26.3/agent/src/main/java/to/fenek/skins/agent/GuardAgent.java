package to.fenek.skins.agent;

import java.io.IOException;
import java.io.InputStream;
import java.lang.classfile.ClassFile;
import java.lang.classfile.ClassHierarchyResolver;
import java.lang.classfile.ClassModel;
import java.lang.classfile.MethodModel;
import java.lang.classfile.MethodTransform;
import java.lang.classfile.Opcode;
import java.lang.classfile.constantpool.ClassEntry;
import java.lang.classfile.instruction.InvokeInstruction;
import java.lang.constant.ClassDesc;
import java.lang.constant.ConstantDescs;
import java.lang.constant.MethodTypeDesc;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.atomic.AtomicInteger;

/**
 * "Stop the broken thing" in 26.x with no mod loader, on only with
 * {@code -Dfenekskins.guard}: the call that ticks an entity, a block entity or an
 * inventory item is swapped for a static hook that takes the same arguments and the
 * object whose method makes the call, as the loaders' {@code @Redirect} does.
 *
 * <p>The same scheme as the older releases' agent, with the JDK's class-file API: the
 * swaps are the calls of {@code GuardTargets.targets} in threes, the game's method the
 * swap is in, the call swapped in it and the hook, which takes the call's object (unless
 * it is static), its arguments and then the object the method runs on. Compiling
 * {@code GuardTargets} against the game checks that each name is still there. A method of
 * an interface means each class that names that interface itself, where the call may not
 * be in all of them.
 */
final class GuardAgent {
    private GuardAgent() {}

    static final String TARGETS = "to/fenek/skins/agent/GuardTargets";
    static final String PROPERTY = "fenekskins.guard";

    /** A call of the game's or a hook, as {@code GuardTargets} names it. */
    record Call(Opcode opcode, String owner, String name, String desc, boolean itf) {
        static Call of(InvokeInstruction call) {
            return new Call(call.opcode(), call.owner().asInternalName(), call.name().stringValue(),
                    call.typeSymbol().descriptorString(), call.isInterface());
        }

        boolean is(InvokeInstruction call) {
            return call.opcode() == opcode && call.owner().asInternalName().equals(owner)
                    && call.name().equalsString(name) && call.typeSymbol().descriptorString().equals(desc);
        }
    }

    /** A call swapped for a hook in a method of the game's. */
    record Swap(Call in, Call call, Call hook) {
        /** The method is an interface's: the swap is in each class that implements it itself. */
        boolean anyImplementor() {
            return in.itf();
        }
    }

    /** Adds the guard's transformer when the launcher turned the guard on and this jar has targets. */
    static void install(Instrumentation instrumentation) {
        if (System.getProperty(PROPERTY) == null) {
            return;
        }
        List<Swap> swaps = swaps();
        if (swaps.isEmpty()) {
            System.err.println("Fenek Skins: this game has no guard; it runs unguarded");
            return;
        }
        instrumentation.addTransformer(new Transformer(swaps));
    }

    /** The swaps in {@code GuardTargets.targets}, as this jar has them; empty when there are none. */
    static List<Swap> swaps() {
        try (InputStream in = GuardAgent.class.getClassLoader().getResourceAsStream(TARGETS + ".class")) {
            if (in == null) {
                return List.of();
            }
            ClassModel model = ClassFile.of().parse(in.readAllBytes());
            List<Swap> swaps = new ArrayList<>();
            for (MethodModel method : model.methods()) {
                if (method.methodName().equalsString("targets")) {
                    swaps.addAll(read(method));
                }
            }
            return swaps;
        } catch (IOException | RuntimeException e) {
            return List.of();
        }
    }

    /** The method's calls in threes; none at all when one three is not a swap. */
    static List<Swap> read(MethodModel method) {
        List<Call> calls = new ArrayList<>();
        method.code().ifPresent(code -> code.forEach(element -> {
            if (element instanceof InvokeInstruction call) {
                calls.add(Call.of(call));
            }
        }));
        if (calls.size() % 3 != 0) {
            return List.of();
        }
        List<Swap> swaps = new ArrayList<>();
        for (int i = 0; i < calls.size(); i += 3) {
            Swap swap = new Swap(calls.get(i), calls.get(i + 1), calls.get(i + 2));
            if (!fits(swap)) {
                return List.of();
            }
            swaps.add(swap);
        }
        return swaps;
    }

    /** Whether the hook is static, gives nothing back and takes what the call does and then the object. */
    static boolean fits(Swap swap) {
        MethodTypeDesc hook = MethodTypeDesc.ofDescriptor(swap.hook().desc());
        MethodTypeDesc call = MethodTypeDesc.ofDescriptor(swap.call().desc());
        if (swap.hook().opcode() != Opcode.INVOKESTATIC || swap.in().opcode() == Opcode.INVOKESTATIC
                || !hook.returnType().equals(ConstantDescs.CD_void) || !call.returnType().equals(ConstantDescs.CD_void)) {
            return false;
        }
        List<ClassDesc> wanted = new ArrayList<>();
        if (swap.call().opcode() != Opcode.INVOKESTATIC) {
            wanted.add(ClassDesc.ofInternalName(swap.call().owner()));
        }
        wanted.addAll(call.parameterList());
        List<ClassDesc> params = hook.parameterList();
        if (params.size() != wanted.size() + 1 || !params.getLast().isClassOrInterface()) {
            return false;
        }
        for (int i = 0; i < wanted.size(); i++) {
            ClassDesc want = wanted.get(i);
            // An object may come as Object: the hook casts it (a type it can't name).
            if (!params.get(i).equals(want) && !(want.isClassOrInterface() && params.get(i).equals(ConstantDescs.CD_Object))) {
                return false;
            }
        }
        return true;
    }

    static final class Transformer implements ClassFileTransformer {
        private final List<Swap> swaps;

        Transformer(List<Swap> swaps) {
            this.swaps = swaps;
        }

        @Override
        public byte[] transform(ClassLoader loader, String name, Class<?> redefined, ProtectionDomain domain,
                byte[] bytes) {
            if (name == null || bytes == null) {
                return null;
            }
            List<Swap> here = new ArrayList<>();
            List<String> interfaces = null;
            for (Swap swap : swaps) {
                boolean mine = swap.in().owner().equals(name);
                if (!mine && swap.anyImplementor()) {
                    if (interfaces == null) {
                        interfaces = interfaces(bytes);
                    }
                    mine = interfaces.contains(swap.in().owner());
                }
                if (mine) {
                    here.add(swap);
                }
            }
            if (here.isEmpty()) {
                return null;
            }
            try {
                byte[] out = swap(bytes, here, loader);
                if (out != null) {
                    Agent.reach(loader);
                }
                return out;
            } catch (RuntimeException e) {
                System.err.println("Fenek Skins: the guard left a class unchanged (" + e.getClass().getSimpleName()
                        + ")");
                return null;
            }
        }

        private static List<String> interfaces(byte[] bytes) {
            try {
                return ClassFile.of().parse(bytes).interfaces().stream().map(ClassEntry::asInternalName).toList();
            } catch (RuntimeException e) {
                return List.of();
            }
        }
    }

    /**
     * The class with each swap made; null when nothing was swapped, or when a swap in the
     * class's own method found no call to swap (an implementor of an interface may have none).
     * The stack maps are made again, with the classes the game's loader has.
     */
    static byte[] swap(byte[] bytes, List<Swap> swaps, ClassLoader loader) {
        ClassLoader from = loader == null ? ClassLoader.getSystemClassLoader() : loader;
        ClassFile files = ClassFile.of(ClassFile.ClassHierarchyResolverOption.of(
                ClassHierarchyResolver.defaultResolver().orElse(ClassHierarchyResolver.ofResourceParsing(from))));
        ClassModel model = files.parse(bytes);
        int total = 0;
        for (Swap swap : swaps) {
            int sites = 0;
            for (MethodModel method : model.methods()) {
                if (owns(method, swap) && method.code().isPresent()) {
                    for (var element : method.code().get()) {
                        if (element instanceof InvokeInstruction call && swap.call().is(call)) {
                            sites++;
                        }
                    }
                }
            }
            if (sites == 0 && !swap.anyImplementor()) {
                System.err.println("Fenek Skins: the guard found no tick to swap; the class runs unguarded");
                return null;
            }
            total += sites;
        }
        if (total == 0) {
            return null;
        }
        AtomicInteger made = new AtomicInteger();
        byte[] out = files.transformClass(model, (cls, element) -> {
            if (element instanceof MethodModel method) {
                List<Swap> mine = swaps.stream().filter(swap -> owns(method, swap)).toList();
                if (!mine.isEmpty()) {
                    cls.transformMethod(method, MethodTransform.transformingCode((code, insn) -> {
                        if (insn instanceof InvokeInstruction call) {
                            for (Swap swap : mine) {
                                if (swap.call().is(call)) {
                                    code.aload(0);
                                    code.invokestatic(ClassDesc.ofInternalName(swap.hook().owner()),
                                            swap.hook().name(), MethodTypeDesc.ofDescriptor(swap.hook().desc()));
                                    made.incrementAndGet();
                                    return;
                                }
                            }
                        }
                        code.with(insn);
                    }));
                    return;
                }
            }
            cls.with(element);
        });
        return made.get() == total ? out : null;
    }

    /** Whether the swap is in this method: not static, and named and typed as the swap's. */
    private static boolean owns(MethodModel method, Swap swap) {
        return (method.flags().flagsMask() & ClassFile.ACC_STATIC) == 0 && method.methodName().equalsString(swap.in().name())
                && method.methodType().equalsString(swap.in().desc());
    }
}
