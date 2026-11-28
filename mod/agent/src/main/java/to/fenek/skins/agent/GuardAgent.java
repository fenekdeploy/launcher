package to.fenek.skins.agent;

import java.io.IOException;
import java.io.InputStream;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

/**
 * "Stop the broken thing" in the game with no mod loader, on only with
 * {@code -Dfenekskins.guard}: the call that ticks an entity, a block entity or an
 * inventory item is swapped for a static hook that takes the same arguments and the
 * object whose method makes the call, as the loaders' {@code @Redirect} does.
 *
 * <p>As with {@link AgentHooks#targets}, the names come from the remapped jar: a release
 * with the guard has {@code GuardTargets.targets}, whose calls go in threes. The first is
 * the game's method the swap is in; the second the call swapped in it; the third the hook,
 * which takes the call's object (unless it is static), its arguments and then the object
 * the method runs on. A method of an interface means each class that names that interface
 * itself, where the call may not be in all of them. No branches are added, so the stack
 * map frames stay valid once they keep {@code this} ({@link Agent#keep}).
 */
final class GuardAgent {
    private GuardAgent() {}

    static final String TARGETS = "to/fenek/skins/agent/GuardTargets";
    static final String PROPERTY = "fenekskins.guard";

    /** A call swapped for a hook in a method of the game's. */
    static final class Swap {
        final MethodInsnNode in;
        final MethodInsnNode call;
        final MethodInsnNode hook;

        Swap(MethodInsnNode in, MethodInsnNode call, MethodInsnNode hook) {
            this.in = in;
            this.call = call;
            this.hook = hook;
        }

        /** The method is an interface's: the swap is in each class that implements it itself. */
        boolean anyImplementor() {
            return in.itf;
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
        List<Swap> swaps = new ArrayList<>();
        try (InputStream in = GuardAgent.class.getClassLoader().getResourceAsStream(TARGETS + ".class")) {
            if (in == null) {
                return swaps;
            }
            ClassNode node = new ClassNode();
            new ClassReader(in).accept(node, ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
            for (MethodNode method : node.methods) {
                if (method.name.equals("targets")) {
                    swaps.addAll(read(method));
                }
            }
        } catch (IOException | RuntimeException e) {
            swaps.clear();
        }
        return swaps;
    }

    /** The method's calls in threes; none at all when one three is not a swap. */
    static List<Swap> read(MethodNode method) {
        List<MethodInsnNode> calls = new ArrayList<>();
        for (AbstractInsnNode insn : method.instructions.toArray()) {
            if (insn instanceof MethodInsnNode) {
                calls.add((MethodInsnNode) insn);
            }
        }
        List<Swap> swaps = new ArrayList<>();
        if (calls.size() % 3 != 0) {
            return swaps;
        }
        for (int i = 0; i < calls.size(); i += 3) {
            Swap swap = new Swap(calls.get(i), calls.get(i + 1), calls.get(i + 2));
            if (!fits(swap)) {
                swaps.clear();
                return swaps;
            }
            swaps.add(swap);
        }
        return swaps;
    }

    /** Whether the hook is static, gives nothing back and takes what the call does and then the object. */
    static boolean fits(Swap swap) {
        if (swap.hook.getOpcode() != Opcodes.INVOKESTATIC || swap.in.getOpcode() == Opcodes.INVOKESTATIC
                || !Type.getReturnType(swap.hook.desc).equals(Type.VOID_TYPE)
                || !Type.getReturnType(swap.call.desc).equals(Type.VOID_TYPE)) {
            return false;
        }
        List<Type> wanted = new ArrayList<>();
        if (swap.call.getOpcode() != Opcodes.INVOKESTATIC) {
            wanted.add(Type.getObjectType(swap.call.owner));
        }
        wanted.addAll(Arrays.asList(Type.getArgumentTypes(swap.call.desc)));
        Type[] params = Type.getArgumentTypes(swap.hook.desc);
        if (params.length != wanted.size() + 1 || params[params.length - 1].getSort() != Type.OBJECT) {
            return false;
        }
        for (int i = 0; i < wanted.size(); i++) {
            Type want = wanted.get(i);
            // An object may come as Object: the hook casts it (a type the jar can't name).
            if (!params[i].equals(want) && !(want.getSort() == Type.OBJECT
                    && params[i].getInternalName().equals("java/lang/Object"))) {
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
            List<Swap> here = null;
            String[] interfaces = null;
            for (Swap swap : swaps) {
                boolean mine = swap.in.owner.equals(name);
                if (!mine && swap.anyImplementor()) {
                    if (interfaces == null) {
                        interfaces = interfaces(bytes);
                    }
                    mine = Arrays.asList(interfaces).contains(swap.in.owner);
                }
                if (mine) {
                    if (here == null) {
                        here = new ArrayList<>();
                    }
                    here.add(swap);
                }
            }
            if (here == null) {
                return null;
            }
            try {
                byte[] swapped = swap(bytes, here);
                if (swapped != null) {
                    Agent.reach(loader);
                }
                return swapped;
            } catch (RuntimeException e) {
                System.err.println("Fenek Skins: the guard left a class unchanged (" + e.getClass().getSimpleName()
                        + ")");
                return null;
            }
        }

        private static String[] interfaces(byte[] bytes) {
            try {
                return new ClassReader(bytes).getInterfaces();
            } catch (RuntimeException e) {
                return new String[0];
            }
        }
    }

    /**
     * The class with each swap made; null when nothing was swapped, or when a swap in the
     * class's own method found no call to swap (an implementor of an interface may have none).
     */
    static byte[] swap(byte[] bytes, List<Swap> swaps) {
        ClassNode node = new ClassNode();
        new ClassReader(bytes).accept(node, ClassReader.EXPAND_FRAMES);
        int total = 0;
        for (Swap swap : swaps) {
            int sites = 0;
            for (MethodNode method : node.methods) {
                if ((method.access & Opcodes.ACC_STATIC) != 0 || !method.name.equals(swap.in.name)
                        || !method.desc.equals(swap.in.desc)) {
                    continue;
                }
                int here = 0;
                for (AbstractInsnNode insn : method.instructions.toArray()) {
                    if (!(insn instanceof MethodInsnNode)) {
                        continue;
                    }
                    MethodInsnNode call = (MethodInsnNode) insn;
                    if (call.getOpcode() == swap.call.getOpcode() && call.owner.equals(swap.call.owner)
                            && call.name.equals(swap.call.name) && call.desc.equals(swap.call.desc)) {
                        InsnList hook = new InsnList();
                        hook.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        hook.add(new MethodInsnNode(Opcodes.INVOKESTATIC, swap.hook.owner, swap.hook.name,
                                swap.hook.desc, false));
                        method.instructions.insertBefore(call, hook);
                        method.instructions.remove(call);
                        here++;
                    }
                }
                if (here > 0) {
                    method.maxStack += 1;
                    Agent.keep(node, method, false);
                    sites += here;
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
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        return writer.toByteArray();
    }
}
