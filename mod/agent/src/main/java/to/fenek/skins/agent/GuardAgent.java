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
import org.objectweb.asm.tree.InnerClassNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

/**
 * "Stop the broken thing" in the game with no mod loader, on only with
 * {@code -Dfenekskins.guard}: the call that ticks an entity, a block entity or an
 * inventory item is swapped for a static hook that takes the same arguments and the
 * object whose method makes the call, as the loaders' {@code @Redirect} does. What glows
 * in the dark is drawn by swaps of the same kind, always on: the call that draws
 * the player or the cape becomes a hook that draws it and then its glow.
 *
 * <p>As with {@link AgentHooks#targets}, the names come from the remapped jar: a release
 * with the guard has {@code GuardTargets.targets}, one with the glow
 * {@code GlowTargets.targets} (and its nested classes' own), whose calls go in threes. The first is
 * the game's method the swap is in; the second the call swapped in it; the third the hook,
 * which takes the call's object (unless it is static), its arguments and then the object
 * the method runs on, and may take that method's own arguments after it (what the glow
 * draws with). A method of an interface means each class that names that interface
 * itself, where the call may not be in all of them. No branches are added, so the stack
 * map frames stay valid once they keep {@code this} ({@link Agent#keep}).
 */
final class GuardAgent {
    private GuardAgent() {}

    static final String TARGETS = "to/fenek/skins/agent/GuardTargets";
    static final String PROPERTY = "fenekskins.guard";
    static final String GLOW = "to/fenek/skins/agent/GlowTargets";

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

        /** The hook takes the method's own arguments too, after its object. */
        boolean withArgs() {
            int call = Type.getArgumentTypes(this.call.desc).length
                    + (this.call.getOpcode() == Opcodes.INVOKESTATIC ? 0 : 1);
            return Type.getArgumentTypes(hook.desc).length > call + 1;
        }
    }

    /**
     * Adds the transformer for the glow's swaps this jar has, and the guard's when the
     * launcher turned the guard on.
     */
    static void install(Instrumentation instrumentation) {
        List<Swap> swaps = swaps(GLOW);
        if (System.getProperty(PROPERTY) != null) {
            List<Swap> guard = swaps(TARGETS);
            if (guard.isEmpty()) {
                System.err.println("Fenek Skins: this game has no guard; it runs unguarded");
            }
            swaps.addAll(guard);
        }
        if (!swaps.isEmpty()) {
            instrumentation.addTransformer(new Transformer(swaps));
        }
    }

    /** The swaps in {@code GuardTargets.targets}, as this jar has them; empty when there are none. */
    static List<Swap> swaps() {
        return swaps(TARGETS);
    }

    /** The swaps in one targets class's {@code targets}, as this jar has them; empty when there are none. */
    static List<Swap> swaps(String targets) {
        List<Swap> swaps = new ArrayList<>();
        try (InputStream in = GuardAgent.class.getClassLoader().getResourceAsStream(targets + ".class")) {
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
            // A nested class of the game's kind names what only such a class can (a method
            // of its own kind, through super), in its own targets.
            for (InnerClassNode inner : node.innerClasses) {
                if (inner.name.startsWith(targets + "$")) {
                    swaps.addAll(swaps(inner.name));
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

    /**
     * Whether the hook is static, gives nothing back and takes what the call does, then the
     * object, then either nothing more or all of the method's own arguments.
     */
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
        Type[] own = Type.getArgumentTypes(swap.in.desc);
        int object = wanted.size();
        if (params.length != object + 1 && (own.length == 0 || params.length != object + 1 + own.length)
                || params[object].getSort() != Type.OBJECT) {
            return false;
        }
        if (params.length > object + 1) {
            wanted.add(params[object]);
            wanted.addAll(Arrays.asList(own));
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
                System.err.println("Fenek Skins: a swap left a class unchanged (" + e.getClass().getSimpleName()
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
                        if (swap.withArgs()) {
                            int slot = 1;
                            for (Type arg : Type.getArgumentTypes(method.desc)) {
                                hook.add(new VarInsnNode(arg.getOpcode(Opcodes.ILOAD), slot));
                                slot += arg.getSize();
                            }
                        }
                        hook.add(new MethodInsnNode(Opcodes.INVOKESTATIC, swap.hook.owner, swap.hook.name,
                                swap.hook.desc, false));
                        method.instructions.insertBefore(call, hook);
                        method.instructions.remove(call);
                        here++;
                    }
                }
                if (here > 0) {
                    int loaded = 1;
                    if (swap.withArgs()) {
                        for (Type arg : Type.getArgumentTypes(method.desc)) {
                            loaded += arg.getSize();
                        }
                    }
                    method.maxStack += loaded;
                    Agent.keep(node, method, swap.withArgs());
                    sites += here;
                }
            }
            if (sites == 0 && !swap.anyImplementor()) {
                System.err.println("Fenek Skins: a call to swap was not found; the class is left unchanged");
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
