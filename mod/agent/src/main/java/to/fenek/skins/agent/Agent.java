package to.fenek.skins.agent;

import to.fenek.skins.invite.Invite;
import to.fenek.skins.shot.Shots;
import java.io.IOException;
import java.io.InputStream;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.net.URL;
import java.security.ProtectionDomain;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.FrameNode;
import org.objectweb.asm.tree.InsnList;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

/**
 * Fenek Skins without a mod loader, for the releases with obfuscated names
 * (before 26.1). The launcher adds {@code -javaagent:} to the game's command line; this
 * rewrites {@code PlayerInfo}'s skin getters so every value they return passes through a
 * hook in {@link AgentHooks}, as the loaders' Mixin does, and the few server methods the
 * invite door needs.
 *
 * <p>The jar is remapped to the released game's names, which rewrites calls but not
 * strings. So the targets are read from {@code AgentHooks.targets}: each game method called
 * there is followed by a call to its hook, and both names are the game's own after
 * remapping. A hook {@code hook(method(args), object, args)} that takes the method's result,
 * its object and its arguments is called before each return of that method, and so is a hook
 * {@code hook(object)} with no result, of a method with none; a hook
 * {@code hook(method(), other)} on an object of another class is called after each call to
 * that method in that class; a hook {@code hook(arg, object)} that takes and gives back the
 * first argument of a method with no result, given its object and its other arguments too
 * ({@code hook(arg, object, others)}, written after a call of the method), is called first
 * thing in it. A class is rewritten only with all its hooks; the invite's ones
 * say so ({@link Invite#hook}), and the door opens only once all have. The screenshot line
 * gets its words ({@link Shots}) only with the click hook's class sure to be rewritten too.
 */
public final class Agent {
    private Agent() {}

    private static final String HOOKS = AgentHooks.class.getName().replace('.', '/');
    /**
     * Hooks only some releases of a game layer have (the chat a player's line comes to from
     * 1.19.1): a class of their own beside {@link AgentHooks}, read the same way.
     */
    static final String CHAT_HOOKS = "to/fenek/skins/agent/ChatHooks";
    /**
     * Which screens' {@code init()} ends in a hook: a class of the game's package, for its
     * protected methods, from 1.14 on and before.
     */
    private static final List<String> MENU_TARGETS = Arrays.asList("net/minecraft/client/gui/screens/MenuTargets",
            "net/minecraft/client/gui/MenuTargets");
    /** 1.7.10's protected tick, with a hook of {@link #HOOKS}. */
    private static final String TICK_TARGETS = "net/minecraft/server/integrated/TickTargets";
    /** The hooks {@link #MENU_TARGETS} name. */
    static final String MENU_HOOKS = "to/fenek/skins/game/InviteMenu";
    private static final String MESSAGE = "Fenek Skins: ";
    private static final List<String> INVITE = Arrays.asList(Invite.AUTH, Invite.PUBLISHED, Invite.OP,
            Invite.PERMISSIONS, Invite.STOPPING, Invite.TICKED);
    /** The hook the screenshot line goes through, and the one a clicked word's event does. */
    static final String SHOT = "shot";
    static final String CLICKED = "clicked";
    /** The hook each screen the game sets passes through: a lost room may restart. */
    static final String RESTART = "restart";

    /**
     * OptiFine on its own runs the game in LaunchWrapper's class loader, which defines the
     * game's classes itself from the class path; on Java 9 and later that path does not
     * hold this jar, so the calls the rewritten class makes would not resolve. That loader
     * is given this jar once, before the class is returned.
     */
    static void reach(ClassLoader loader) {
        if (loader == null || !"net.minecraft.launchwrapper.LaunchClassLoader".equals(loader.getClass().getName())
                || loader.getResource(HOOKS + ".class") != null) {
            return;
        }
        try {
            URL jar = Agent.class.getProtectionDomain().getCodeSource().getLocation();
            loader.getClass().getMethod("addURL", URL.class).invoke(loader, jar);
        } catch (ReflectiveOperationException | RuntimeException e) {
            System.err.println(MESSAGE + "LaunchWrapper did not take the agent (" + e.getClass().getSimpleName() + ")");
        }
    }

    /**
     * A method of the game's and the hook it passes through: at its returns, after its calls in
     * {@link #in}, or first thing in it ({@link #entry}).
     */
    static final class Pair {
        final MethodInsnNode getter;
        final MethodInsnNode hook;
        /** The class rewritten: the method's own for a return hook, the caller's for a call hook. */
        final String in;
        final boolean call;
        final boolean entry;

        Pair(MethodInsnNode getter, MethodInsnNode hook) {
            this(getter, hook, getter.owner, false, false);
        }

        Pair(MethodInsnNode getter, MethodInsnNode hook, String in, boolean call) {
            this(getter, hook, in, call, false);
        }

        Pair(MethodInsnNode getter, MethodInsnNode hook, String in, boolean call, boolean entry) {
            this.getter = getter;
            this.hook = hook;
            this.in = in;
            this.call = call;
            this.entry = entry;
        }
    }

    public static void premain(String args, Instrumentation instrumentation) {
        // The guard does not need the skins' targets, nor they it.
        GuardAgent.install(instrumentation);
        List<Pair> pairs = targets();
        if (pairs.isEmpty()) {
            System.err.println("Fenek Skins: the agent's targets were not found; the game runs unchanged");
            return;
        }
        instrumentation.addTransformer(new Transformer(pairs));
    }

    /** The pairs in the {@code targets} of the hooks classes and of the game's packages, as this jar has them. */
    static List<Pair> targets() {
        List<Pair> pairs = new ArrayList<>();
        try {
            pairs.addAll(targets(HOOKS, HOOKS));
            pairs.addAll(targets(CHAT_HOOKS, CHAT_HOOKS));
            for (String menus : MENU_TARGETS) {
                pairs.addAll(targets(menus, MENU_HOOKS));
            }
            pairs.addAll(targets(TICK_TARGETS, HOOKS));
        } catch (IOException e) {
            pairs.clear();
        }
        return pairs;
    }

    /** The pairs in one class's {@code targets}, with hooks of {@code hooks}; none when this jar has no such class. */
    private static List<Pair> targets(String from, String hooks) throws IOException {
        List<Pair> pairs = new ArrayList<>();
        try (InputStream in = Agent.class.getClassLoader().getResourceAsStream(from + ".class")) {
            if (in == null) {
                return pairs;
            }
            ClassNode node = new ClassNode();
            new ClassReader(in).accept(node, ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
            for (MethodNode method : node.methods) {
                if (!method.name.equals("targets")) {
                    continue;
                }
                MethodInsnNode getter = null;
                for (AbstractInsnNode insn : method.instructions.toArray()) {
                    if (!(insn instanceof MethodInsnNode)) {
                        continue;
                    }
                    MethodInsnNode call = (MethodInsnNode) insn;
                    if (call.getOpcode() == Opcodes.INVOKEVIRTUAL) {
                        getter = call;
                    } else if (call.getOpcode() == Opcodes.INVOKESTATIC && call.owner.equals(hooks) && getter != null) {
                        Pair pair = pair(getter, call);
                        if (pair != null) {
                            pairs.add(pair);
                        }
                        getter = null;
                    }
                }
            }
        }
        return pairs;
    }

    /**
     * The pair a hook makes with the method before it: a return hook takes the method's
     * result, its object and its arguments and returns the same type; a call hook takes the
     * result of a method without arguments and an object of another class. Null otherwise.
     */
    static Pair pair(MethodInsnNode getter, MethodInsnNode hook) {
        Type value = Type.getReturnType(getter.desc);
        Type[] args = Type.getArgumentTypes(getter.desc);
        Type[] params = Type.getArgumentTypes(hook.desc);
        if (value.getSort() == Type.VOID && args.length >= 1 && args[0].getSort() == Type.OBJECT
                && params.length == args.length + 1 && params[0].equals(args[0])
                && Type.getReturnType(hook.desc).equals(args[0])
                && params[1].getSort() == Type.OBJECT && params[1].getInternalName().equals(getter.owner)) {
            for (int i = 1; i < args.length; i++) {
                if (!params[i + 1].equals(args[i])) {
                    return null;
                }
            }
            return new Pair(getter, hook, getter.owner, false, true);
        }
        // The end of a method with no result: the hook gets its object.
        if (value.getSort() == Type.VOID && params.length == 1
                && params[0].getSort() == Type.OBJECT && Type.getReturnType(hook.desc).getSort() == Type.VOID) {
            return new Pair(getter, hook);
        }
        if (!Type.getReturnType(hook.desc).equals(value) || params.length < 2 || !params[0].equals(value)
                || params[1].getSort() != Type.OBJECT) {
            return null;
        }
        String object = params[1].getInternalName();
        if (object.equals(getter.owner) && params.length == args.length + 2) {
            for (int i = 0; i < args.length; i++) {
                if (!params[i + 2].equals(args[i])) {
                    return null;
                }
            }
            return new Pair(getter, hook);
        }
        if (!object.equals(getter.owner) && params.length == 2 && args.length == 0) {
            return new Pair(getter, hook, object, true);
        }
        return null;
    }

    static final class Transformer implements ClassFileTransformer {
        /** Class → its pairs. */
        private final Map<String, List<Pair>> classes = new HashMap<>();

        /**
         * Whether a class with a click hook will be rewritten, read from this loader without
         * loading it: the chat screen may load only after the first screenshot.
         */
        boolean clickable(ClassLoader loader) {
            for (Map.Entry<String, List<Pair>> entry : classes.entrySet()) {
                boolean clicks = false;
                for (Pair pair : entry.getValue()) {
                    clicks |= pair.hook.name.equals(CLICKED);
                }
                if (!clicks) {
                    continue;
                }
                ClassLoader from = loader == null ? ClassLoader.getSystemClassLoader() : loader;
                try (InputStream in = from.getResourceAsStream(entry.getKey() + ".class")) {
                    if (in != null && hook(readAll(in), entry.getValue()) != null) {
                        return true;
                    }
                } catch (IOException | RuntimeException e) {
                    // Not this one.
                }
            }
            return false;
        }

        Transformer(List<Pair> pairs) {
            for (Pair pair : pairs) {
                List<Pair> list = classes.get(pair.in);
                if (list == null) {
                    list = new ArrayList<>();
                    classes.put(pair.in, list);
                }
                list.add(pair);
            }
        }

        @Override
        public byte[] transform(ClassLoader loader, String name, Class<?> redefined,
                ProtectionDomain domain, byte[] bytes) {
            List<Pair> pairs = name == null ? null : classes.get(name);
            if (pairs == null) {
                return null;
            }
            try {
                byte[] hooked = hook(bytes, pairs);
                if (hooked != null) {
                    reach(loader);
                    for (Pair pair : pairs) {
                        if (INVITE.contains(pair.hook.name)) {
                            Invite.hook(pair.hook.name);
                        }
                        if (pair.hook.name.equals(SHOT) && clickable(loader)) {
                            Shots.hooked();
                        }
                    }
                }
                return hooked;
            } catch (RuntimeException e) {
                // The game runs unchanged rather than not at all; without its hooks the door stays shut.
                System.err.println("Fenek Skins: a class left unchanged (" + e.getClass().getSimpleName() + ")");
                return null;
            }
        }
    }

    /**
     * The class with each pair's hook in; null when one is missing (a method, or a call of
     * it), so the class is left as it is. No branches are added, so the stack map frames
     * stay valid once they keep what a hook loads ({@link #keep}).
     */
    static byte[] hook(byte[] bytes, List<Pair> pairs) {
        ClassNode node = new ClassNode();
        new ClassReader(bytes).accept(node, ClassReader.EXPAND_FRAMES);
        for (Pair pair : pairs) {
            if (!(pair.call ? calls(node, pair) : pair.entry ? entry(node, pair) : returns(node, pair))) {
                return null;
            }
        }
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        return writer.toByteArray();
    }

    /** The hook first thing in the pair's method: its argument goes through it, given the object too. */
    private static boolean entry(ClassNode node, Pair pair) {
        for (MethodNode method : node.methods) {
            if ((method.access & Opcodes.ACC_STATIC) == 0 && method.name.equals(pair.getter.name)
                    && method.desc.equals(pair.getter.desc) && method.instructions.size() > 0) {
                InsnList call = new InsnList();
                call.add(new VarInsnNode(Opcodes.ALOAD, 1));
                call.add(new VarInsnNode(Opcodes.ALOAD, 0));
                Type[] args = Type.getArgumentTypes(method.desc);
                int slot = 1 + args[0].getSize();
                int stack = 2;
                for (int i = 1; i < args.length; i++) {
                    call.add(new VarInsnNode(args[i].getOpcode(Opcodes.ILOAD), slot));
                    slot += args[i].getSize();
                    stack += args[i].getSize();
                }
                call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, pair.hook.owner, pair.hook.name, pair.hook.desc,
                        false));
                call.add(new VarInsnNode(Opcodes.ASTORE, 1));
                method.instructions.insert(call);
                method.maxStack = Math.max(method.maxStack, stack);
                keep(node, method, false);
                return true;
            }
        }
        return false;
    }

    private static byte[] readAll(InputStream in) throws IOException {
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        byte[] buffer = new byte[8192];
        int n;
        while ((n = in.read(buffer)) > 0) {
            out.write(buffer, 0, n);
        }
        return out.toByteArray();
    }

    /** The hook before every return of the pair's method, given the result, the object and the arguments. */
    private static boolean returns(ClassNode node, Pair pair) {
        MethodNode found = null;
        for (MethodNode method : node.methods) {
            if ((method.access & Opcodes.ACC_STATIC) == 0 && method.name.equals(pair.getter.name)
                    && method.desc.equals(pair.getter.desc)) {
                found = method;
            }
        }
        if (found == null) {
            return false;
        }
        // A getter returns an object, or a boolean (1.7.10's hasCape) or a number.
        int returns = Type.getReturnType(found.desc).getOpcode(Opcodes.IRETURN);
        Type[] args = Type.getArgumentTypes(found.desc);
        if (returns == Opcodes.RETURN) {
            args = new Type[0];
        }
        int size = 1;
        for (AbstractInsnNode insn : found.instructions.toArray()) {
            if (insn.getOpcode() == returns) {
                InsnList call = new InsnList();
                call.add(new VarInsnNode(Opcodes.ALOAD, 0));
                int slot = 1;
                for (Type arg : args) {
                    call.add(new VarInsnNode(arg.getOpcode(Opcodes.ILOAD), slot));
                    slot += arg.getSize();
                }
                size = slot;
                call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, pair.hook.owner, pair.hook.name,
                        pair.hook.desc, false));
                found.instructions.insertBefore(insn, call);
            }
        }
        found.maxStack += size;
        keep(node, found, true);
        return true;
    }

    /**
     * The method's stack map frames with the object, and its arguments too when a hook loads
     * them, where a frame dropped them: the game's own code may stop listing {@code this} once it
     * no longer reads it (1.21.4's {@code IntegratedServer.isPublished}), and a hook placed there
     * would fail the verifier. Neither is ever stored over in the game's code, so it is still there.
     */
    static void keep(ClassNode node, MethodNode method, boolean args) {
        if (method.name.equals("<init>")) {
            return;
        }
        List<Object> wanted = new ArrayList<>();
        wanted.add(node.name);
        if (args) {
            for (Type arg : Type.getArgumentTypes(method.desc)) {
                wanted.add(frameType(arg));
            }
        }
        for (AbstractInsnNode insn : method.instructions.toArray()) {
            if (!(insn instanceof FrameNode) || ((FrameNode) insn).type != Opcodes.F_NEW) {
                continue;
            }
            FrameNode frame = (FrameNode) insn;
            List<Object> locals = frame.local == null ? new ArrayList<>() : new ArrayList<>(frame.local);
            for (int i = 0; i < wanted.size(); i++) {
                Object want = wanted.get(i);
                boolean wide = want == Opcodes.LONG || want == Opcodes.DOUBLE;
                if (i >= locals.size()) {
                    locals.add(want);
                } else if (locals.get(i) == Opcodes.TOP) {
                    locals.set(i, want);
                    if (wide) {
                        // The second half of the old empty slots, if it was listed.
                        if (i + 1 < locals.size() && locals.get(i + 1) == Opcodes.TOP) {
                            locals.remove(i + 1);
                        }
                    }
                } else if (!locals.get(i).equals(want)) {
                    break;
                }
            }
            frame.local = locals;
        }
    }

    private static Object frameType(Type type) {
        switch (type.getSort()) {
            case Type.BOOLEAN:
            case Type.BYTE:
            case Type.CHAR:
            case Type.SHORT:
            case Type.INT:
                return Opcodes.INTEGER;
            case Type.FLOAT:
                return Opcodes.FLOAT;
            case Type.LONG:
                return Opcodes.LONG;
            case Type.DOUBLE:
                return Opcodes.DOUBLE;
            default:
                return type.getInternalName();
        }
    }

    /** The hook after every call of the pair's method in the class's own methods, given the result and {@code this}. */
    private static boolean calls(ClassNode node, Pair pair) {
        int sites = 0;
        for (MethodNode method : node.methods) {
            if ((method.access & Opcodes.ACC_STATIC) != 0) {
                continue;
            }
            boolean here = false;
            for (AbstractInsnNode insn : method.instructions.toArray()) {
                if (insn instanceof MethodInsnNode) {
                    MethodInsnNode call = (MethodInsnNode) insn;
                    if (call.getOpcode() == Opcodes.INVOKEVIRTUAL && call.name.equals(pair.getter.name)
                            && call.desc.equals(pair.getter.desc) && call.owner.equals(pair.getter.owner)) {
                        InsnList hook = new InsnList();
                        hook.add(new VarInsnNode(Opcodes.ALOAD, 0));
                        hook.add(new MethodInsnNode(Opcodes.INVOKESTATIC, pair.hook.owner, pair.hook.name,
                                pair.hook.desc, false));
                        method.instructions.insert(insn, hook);
                        here = true;
                        sites++;
                    }
                }
            }
            if (here) {
                method.maxStack += 1;
                keep(node, method, false);
            }
        }
        return sites > 0;
    }
}
