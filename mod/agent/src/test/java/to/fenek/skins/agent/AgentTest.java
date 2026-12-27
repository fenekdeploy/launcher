package to.fenek.skins.agent;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Set;
import org.junit.jupiter.api.Test;
import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Label;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;
import org.objectweb.asm.Type;
import org.objectweb.asm.tree.AbstractInsnNode;
import org.objectweb.asm.tree.ClassNode;
import org.objectweb.asm.tree.FrameNode;
import org.objectweb.asm.tree.InsnNode;
import org.objectweb.asm.tree.JumpInsnNode;
import org.objectweb.asm.tree.LabelNode;
import org.objectweb.asm.tree.MethodInsnNode;
import org.objectweb.asm.tree.MethodNode;
import org.objectweb.asm.tree.VarInsnNode;

class AgentTest {
    /** As the obfuscated game has it: PlayerInfo is "a", PlayerSkin is "b". */
    private static final Type HOOK = Type.getMethodType("(Lb;La;)Lb;");
    private static final String HOOKS = AgentHooks.class.getName().replace('.', '/');

    private static byte[] playerInfo(int getters) {
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS) {
            @Override
            protected String getCommonSuperClass(String a, String b) {
                return "java/lang/Object";
            }
        };
        writer.visit(Opcodes.V1_8, Opcodes.ACC_PUBLIC, "a", null, "java/lang/Object", null);
        for (int i = 0; i < getters; i++) {
            MethodVisitor m = writer.visitMethod(Opcodes.ACC_PUBLIC, "g" + i, "()Lb;", null, null);
            m.visitCode();
            Label other = new Label();
            m.visitInsn(Opcodes.ICONST_0);
            m.visitJumpInsn(Opcodes.IFEQ, other);
            m.visitInsn(Opcodes.ACONST_NULL);
            m.visitInsn(Opcodes.ARETURN);
            m.visitLabel(other);
            m.visitInsn(Opcodes.ACONST_NULL);
            m.visitInsn(Opcodes.ARETURN);
            m.visitMaxs(0, 0);
            m.visitEnd();
        }
        MethodVisitor s = writer.visitMethod(Opcodes.ACC_PUBLIC | Opcodes.ACC_STATIC, "s", "()Lb;", null, null);
        s.visitCode();
        s.visitInsn(Opcodes.ACONST_NULL);
        s.visitInsn(Opcodes.ARETURN);
        s.visitMaxs(0, 0);
        s.visitEnd();
        writer.visitEnd();
        return writer.toByteArray();
    }

    private static List<String> calls(byte[] bytes, String method) {
        ClassNode node = new ClassNode();
        new ClassReader(bytes).accept(node, 0);
        List<String> calls = new ArrayList<>();
        for (MethodNode m : node.methods) {
            if (m.name.equals(method)) {
                for (AbstractInsnNode insn : m.instructions.toArray()) {
                    if (insn instanceof MethodInsnNode) {
                        MethodInsnNode call = (MethodInsnNode) insn;
                        calls.add(call.owner + "." + call.name + call.desc);
                    }
                }
            }
        }
        return calls;
    }

    private static Agent.Pair pair(String getter) {
        return new Agent.Pair(
                new MethodInsnNode(Opcodes.INVOKEVIRTUAL, "a", getter, "()Lb;", false),
                new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, "skin", HOOK.getDescriptor(), false));
    }

    @Test
    void theGetterPassesEveryReturnThroughItsHook() {
        byte[] hooked = Agent.hook(playerInfo(2), Arrays.asList(pair("g1")));
        assertNotNull(hooked);
        String hook = HOOKS + ".skin" + HOOK.getDescriptor();
        assertEquals(Arrays.asList(hook, hook), calls(hooked, "g1"));
        assertEquals(Collections.emptyList(), calls(hooked, "g0"));
        assertEquals(Collections.emptyList(), calls(hooked, "s"));
    }

    @Test
    void aMissingGetterLeavesTheClassAlone() {
        assertNull(Agent.hook(playerInfo(1), Arrays.asList(pair("g0"), pair("g5"))));
        assertNull(Agent.hook(playerInfo(0), Arrays.asList(pair("g0"))));
    }

    @Test
    void theTargetsAreReadFromThisJar() {
        // Unremapped in tests: the methods and hooks in Mojang names.
        List<Agent.Pair> pairs = Agent.targets();
        List<String> names = new ArrayList<>();
        for (Agent.Pair pair : pairs) {
            assertTrue(pair.hook.owner.equals(HOOKS) || pair.hook.owner.equals(Agent.CHAT_HOOKS)
                    || pair.hook.owner.equals(Agent.MENU_HOOKS), pair.hook.owner);
            names.add(pair.hook.name);
            if (pair.hook.name.equals("skin")) {
                assertEquals("net/minecraft/client/multiplayer/PlayerInfo", pair.in);
            }
        }
        assertTrue(names.contains("skin"), names.toString());
        // The invite door: the listener and the server at their returns, the login after
        // its Mojang check. All four in a release that has the door, none in one that has not yet.
        List<String> door = Arrays.asList("local", "auth", "published", "op");
        boolean any = false;
        for (String name : door) {
            any |= names.contains(name);
        }
        for (String name : door) {
            assertEquals(any, names.contains(name), name + " in " + names);
        }
        for (Agent.Pair pair : pairs) {
            assertEquals(pair.hook.name.equals("auth") || pair.hook.name.equals(Agent.CLICKED), pair.call, pair.hook.name);
            boolean entry = pair.hook.name.equals(Agent.SHOT) || pair.hook.name.equals("safe")
                    || pair.hook.name.equals(Agent.RESTART);
            assertEquals(entry, pair.entry, pair.hook.name);
            if (pair.hook.name.equals(Agent.RESTART)) {
                assertEquals("net/minecraft/client/Minecraft", pair.in);
                assertEquals("setScreen", pair.getter.name);
            }
        }
        // The screenshot line's words ("Screenshot to a friend"): the chat's line first thing, the clicked
        // word's event in a screen, both or neither.
        assertEquals(names.contains(Agent.SHOT), names.contains(Agent.CLICKED), names.toString());
        // "Invite friends" in the game's menus: the end of both screens' init(), wherever there is a door.
        Set<String> menus = new HashSet<>();
        for (Agent.Pair pair : pairs) {
            if (pair.hook.owner.equals(Agent.MENU_HOOKS)) {
                assertEquals("init()V", pair.getter.name + pair.getter.desc);
                menus.add(pair.hook.name + " " + pair.in);
            }
        }
        assertEquals(any ? new HashSet<>(Arrays.asList("pause net/minecraft/client/gui/screens/PauseScreen",
                "lan net/minecraft/client/gui/screens/ShareToLanScreen")) : new HashSet<>(), menus);
    }

    /** A hook at the end of a method with no result gets the object alone, before each return. */
    @Test
    void theEndOfAMethodWithNoResultCallsItsHook() {
        ClassNode node = new ClassNode();
        node.version = Opcodes.V1_8;
        node.name = "t/Menu";
        node.superName = "java/lang/Object";
        MethodNode init = new MethodNode(Opcodes.ACC_PROTECTED, "init", "(I)V", null, null);
        LabelNode other = new LabelNode();
        init.instructions.add(new VarInsnNode(Opcodes.ILOAD, 1));
        init.instructions.add(new JumpInsnNode(Opcodes.IFEQ, other));
        init.instructions.add(new InsnNode(Opcodes.RETURN));
        init.instructions.add(other);
        init.instructions.add(new FrameNode(Opcodes.F_NEW, 2, new Object[] {"t/Menu", Opcodes.INTEGER}, 0, new Object[0]));
        init.instructions.add(new InsnNode(Opcodes.RETURN));
        init.maxLocals = 2;
        init.maxStack = 1;
        node.methods.add(init);
        ClassWriter writer = new ClassWriter(0);
        node.accept(writer);
        Agent.Pair pair = Agent.pair(new MethodInsnNode(Opcodes.INVOKEVIRTUAL, "t/Menu", "init", "(I)V", false),
                new MethodInsnNode(Opcodes.INVOKESTATIC, "t/Hooks", "end", "(Lt/Screen;)V", false));
        ClassNode out = new ClassNode();
        new ClassReader(Agent.hook(writer.toByteArray(), Arrays.asList(pair))).accept(out, 0);
        int calls = 0;
        for (AbstractInsnNode insn : out.methods.get(0).instructions.toArray()) {
            if (insn.getOpcode() == Opcodes.INVOKESTATIC) {
                assertEquals(Opcodes.ALOAD, insn.getPrevious().getOpcode());
                assertEquals(Opcodes.RETURN, insn.getNext().getOpcode());
                calls++;
            }
        }
        assertEquals(2, calls);
    }

    /** A door with a check that takes an argument, and a login that calls the door's check without one. */
    private static final String DOOR = "t/Door";
    private static final String LOGIN = "t/Login";

    private static byte[] door() {
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS) {
            @Override
            protected String getCommonSuperClass(String a, String b) {
                return "java/lang/Object";
            }
        };
        writer.visit(Opcodes.V1_8, Opcodes.ACC_PUBLIC, DOOR, null, "java/lang/Object", null);
        constructor(writer);
        // boolean op(String nick, int level): false on two paths.
        MethodVisitor op = writer.visitMethod(Opcodes.ACC_PUBLIC, "op", "(Ljava/lang/String;I)Z", null, null);
        op.visitCode();
        Label other = new Label();
        op.visitVarInsn(Opcodes.ILOAD, 2);
        op.visitJumpInsn(Opcodes.IFEQ, other);
        op.visitInsn(Opcodes.ICONST_0);
        op.visitInsn(Opcodes.IRETURN);
        op.visitLabel(other);
        op.visitInsn(Opcodes.ICONST_0);
        op.visitInsn(Opcodes.IRETURN);
        op.visitMaxs(0, 0);
        op.visitEnd();
        MethodVisitor online = writer.visitMethod(Opcodes.ACC_PUBLIC, "online", "()Z", null, null);
        online.visitCode();
        online.visitInsn(Opcodes.ICONST_1);
        online.visitInsn(Opcodes.IRETURN);
        online.visitMaxs(0, 0);
        online.visitEnd();
        writer.visitEnd();
        return writer.toByteArray();
    }

    private static byte[] login(boolean calls) {
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS);
        writer.visit(Opcodes.V1_8, Opcodes.ACC_PUBLIC, LOGIN, null, "java/lang/Object", null);
        constructor(writer);
        MethodVisitor check = writer.visitMethod(Opcodes.ACC_PUBLIC, "check", "(L" + DOOR + ";)Z", null, null);
        check.visitCode();
        if (calls) {
            check.visitVarInsn(Opcodes.ALOAD, 1);
            check.visitMethodInsn(Opcodes.INVOKEVIRTUAL, DOOR, "online", "()Z", false);
        } else {
            check.visitInsn(Opcodes.ICONST_1);
        }
        check.visitInsn(Opcodes.IRETURN);
        check.visitMaxs(0, 0);
        check.visitEnd();
        writer.visitEnd();
        return writer.toByteArray();
    }

    private static void constructor(ClassWriter writer) {
        MethodVisitor init = writer.visitMethod(Opcodes.ACC_PUBLIC, "<init>", "()V", null, null);
        init.visitCode();
        init.visitVarInsn(Opcodes.ALOAD, 0);
        init.visitMethodInsn(Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false);
        init.visitInsn(Opcodes.RETURN);
        init.visitMaxs(0, 0);
        init.visitEnd();
    }

    /** What the rewritten test classes call. */
    public static final class Hooks {
        static final List<String> SEEN = new ArrayList<>();

        private Hooks() {}

        public static boolean op(boolean op, Object door, String nick, int level) {
            SEEN.add("op " + op + " " + door.getClass().getName() + " " + nick + " " + level);
            return nick.equals("Friend") || op;
        }

        public static String shot(String message, Object chat) {
            SEEN.add("shot " + message + " " + chat.getClass().getName());
            return message + "!";
        }

        public static String safe(String message, Object chat, long at, String tag) {
            SEEN.add("safe " + message + " " + chat.getClass().getName() + " " + at + " " + tag);
            return message + "?";
        }

        public static boolean published(boolean published, Object server) {
            SEEN.add("published " + published + " " + server.getClass().getName());
            return !published;
        }

        public static boolean seen(boolean seen, Object server, String nick, long at, int times) {
            SEEN.add("seen " + seen + " " + server.getClass().getName() + " " + nick + " " + at + " " + times);
            return seen;
        }

        public static boolean auth(boolean online, Object login) {
            SEEN.add("auth " + online + " " + login.getClass().getName());
            return false;
        }
    }

    private static final String TEST_HOOKS = Hooks.class.getName().replace('.', '/');

    private static final class Loader extends ClassLoader {
        Loader() {
            super(AgentTest.class.getClassLoader());
        }

        Class<?> define(String name, byte[] bytes) {
            return defineClass(name.replace('/', '.'), bytes, 0, bytes.length);
        }
    }

    @Test
    void aHookWithArgumentsGetsTheResultTheObjectAndTheArguments() throws Exception {
        Agent.Pair op = new Agent.Pair(new MethodInsnNode(Opcodes.INVOKEVIRTUAL, DOOR, "op", "(Ljava/lang/String;I)Z", false),
                new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "op", "(ZLjava/lang/Object;Ljava/lang/String;I)Z", false));
        byte[] hooked = Agent.hook(door(), Arrays.asList(op));
        assertNotNull(hooked);
        Class<?> door = new Loader().define(DOOR, hooked);
        Object instance = door.getConstructor().newInstance();
        java.lang.reflect.Method method = door.getMethod("op", String.class, int.class);
        Hooks.SEEN.clear();
        assertEquals(true, method.invoke(instance, "Friend", 0));
        assertEquals(false, method.invoke(instance, "Other", 3));
        assertEquals(Arrays.asList("op false t.Door Friend 0", "op false t.Door Other 3"), Hooks.SEEN);
    }

    @Test
    void aCallHookFollowsEachCallInTheCallersClass() throws Exception {
        Agent.Pair auth = new Agent.Pair(new MethodInsnNode(Opcodes.INVOKEVIRTUAL, DOOR, "online", "()Z", false),
                new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "auth", "(ZLjava/lang/Object;)Z", false), LOGIN, true);
        assertNull(Agent.hook(login(false), Arrays.asList(auth)), "no call, no change");
        byte[] hooked = Agent.hook(login(true), Arrays.asList(auth));
        assertNotNull(hooked);
        Loader loader = new Loader();
        Class<?> door = loader.define(DOOR, door());
        Class<?> login = loader.define(LOGIN, hooked);
        Hooks.SEEN.clear();
        Object result = login.getMethod("check", door).invoke(login.getConstructor().newInstance(),
                door.getConstructor().newInstance());
        assertEquals(false, result);
        assertEquals(Collections.singletonList("auth true t.Login"), Hooks.SEEN);
    }

    @Test
    void aHookPairsWithTheMethodBeforeItByItsTypes() {
        MethodInsnNode getter = new MethodInsnNode(Opcodes.INVOKEVIRTUAL, "a", "m", "(Lc;I)Z", false);
        MethodInsnNode online = new MethodInsnNode(Opcodes.INVOKEVIRTUAL, "a", "n", "()Z", false);
        Agent.Pair back = Agent.pair(getter, new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, "op", "(ZLa;Lc;I)Z", false));
        assertNotNull(back);
        assertFalse(back.call);
        assertEquals("a", back.in);
        Agent.Pair call = Agent.pair(online, new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, "auth", "(ZLd;)Z", false));
        assertNotNull(call);
        assertTrue(call.call);
        assertEquals("d", call.in);
        String[] bad = {"(ZLa;Lc;)Z", "(ZLa;Lc;J)Z", "(ZLa;Lc;I)I", "(ILa;Lc;I)Z", "(Z)Z", "(ZI)Z", "(ZLd;Lc;I)Z"};
        for (String desc : bad) {
            assertNull(Agent.pair(getter, new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, "op", desc, false)), desc);
        }
        assertNull(Agent.pair(getter, new MethodInsnNode(Opcodes.INVOKESTATIC, HOOKS, "auth", "(ZLd;)Z", false)),
                "a call hook needs a method without arguments");
    }

    /** A class "t/Chat" whose add(String) keeps what it was given, and last() gives it back. */
    private static byte[] chat() {
        ClassWriter writer = new ClassWriter(ClassWriter.COMPUTE_FRAMES | ClassWriter.COMPUTE_MAXS) {
            @Override
            protected String getCommonSuperClass(String a, String b) {
                return "java/lang/Object";
            }
        };
        writer.visit(Opcodes.V1_8, Opcodes.ACC_PUBLIC, CHAT, null, "java/lang/Object", null);
        writer.visitField(Opcodes.ACC_PUBLIC, "last", "Ljava/lang/String;", null, null).visitEnd();
        constructor(writer);
        MethodVisitor add = writer.visitMethod(Opcodes.ACC_PUBLIC, "add", "(Ljava/lang/String;)V", null, null);
        add.visitCode();
        Label loop = new Label();
        add.visitLabel(loop);
        add.visitVarInsn(Opcodes.ALOAD, 0);
        add.visitVarInsn(Opcodes.ALOAD, 1);
        add.visitFieldInsn(Opcodes.PUTFIELD, CHAT, "last", "Ljava/lang/String;");
        add.visitVarInsn(Opcodes.ALOAD, 1);
        add.visitMethodInsn(Opcodes.INVOKEVIRTUAL, "java/lang/String", "length", "()I", false);
        add.visitIntInsn(Opcodes.BIPUSH, 100);
        add.visitJumpInsn(Opcodes.IF_ICMPGT, loop);
        add.visitInsn(Opcodes.RETURN);
        add.visitMaxs(0, 0);
        add.visitEnd();
        MethodVisitor say = writer.visitMethod(Opcodes.ACC_PUBLIC, "say", "(Ljava/lang/String;JLjava/lang/String;)V", null, null);
        say.visitCode();
        say.visitVarInsn(Opcodes.ALOAD, 0);
        say.visitVarInsn(Opcodes.ALOAD, 1);
        say.visitFieldInsn(Opcodes.PUTFIELD, CHAT, "last", "Ljava/lang/String;");
        say.visitInsn(Opcodes.RETURN);
        say.visitMaxs(0, 0);
        say.visitEnd();
        writer.visitEnd();
        return writer.toByteArray();
    }

    private static final String CHAT = "t/Chat";

    @Test
    void anEntryHookPassesTheArgumentThroughFirstThing() throws Exception {
        MethodInsnNode add = new MethodInsnNode(Opcodes.INVOKEVIRTUAL, CHAT, "add", "(Ljava/lang/String;)V", false);
        Agent.Pair shot = Agent.pair(add, new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "shot",
                "(Ljava/lang/String;Lt/Chat;)Ljava/lang/String;", false));
        assertNotNull(shot);
        assertTrue(shot.entry);
        assertFalse(shot.call);
        assertEquals(CHAT, shot.in);
        Agent.Pair printed = Agent.pair(new MethodInsnNode(Opcodes.INVOKEVIRTUAL, CHAT, "add", "(Ljava/lang/String;I)V", false),
                new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "printed", "(Ljava/lang/String;Lt/Chat;I)Ljava/lang/String;", false));
        assertNotNull(printed, "a line with its number is hooked too");
        assertTrue(printed.entry);
        assertNull(Agent.pair(add, new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "shot",
                "(Ljava/lang/String;Lt/Other;)Ljava/lang/String;", false)), "the object is the method's own");
        assertNull(Agent.pair(add, new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "shot",
                "(Ljava/lang/String;Lt/Chat;)Ljava/lang/Object;", false)), "it gives back the argument's type");
        byte[] hooked = Agent.hook(chat(), Arrays.asList(new Agent.Pair(add, new MethodInsnNode(Opcodes.INVOKESTATIC,
                TEST_HOOKS, "shot", "(Ljava/lang/String;Ljava/lang/Object;)Ljava/lang/String;", false), CHAT, false, true)));
        assertNotNull(hooked);
        Class<?> chat = new Loader().define(CHAT, hooked);
        Object instance = chat.getConstructor().newInstance();
        Hooks.SEEN.clear();
        chat.getMethod("add", String.class).invoke(instance, "line");
        assertEquals("line!", chat.getField("last").get(instance));
        assertEquals(Collections.singletonList("shot line t.Chat"), Hooks.SEEN);
    }

    @Test
    void anEntryHookAlsoGetsTheOtherArguments() throws Exception {
        MethodInsnNode say = new MethodInsnNode(Opcodes.INVOKEVIRTUAL, CHAT, "say", "(Ljava/lang/String;JLjava/lang/String;)V", false);
        Agent.Pair safe = Agent.pair(say, new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "safe",
                "(Ljava/lang/String;Lt/Chat;JLjava/lang/String;)Ljava/lang/String;", false));
        assertNotNull(safe);
        assertTrue(safe.entry);
        assertNull(Agent.pair(say, new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "safe",
                "(Ljava/lang/String;Lt/Chat;ILjava/lang/String;)Ljava/lang/String;", false)), "the arguments' types");
        assertNull(Agent.pair(say, new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "safe",
                "(Ljava/lang/String;Lt/Chat;J)Ljava/lang/String;", false)), "all of them");
        byte[] hooked = Agent.hook(chat(), Arrays.asList(new Agent.Pair(say, new MethodInsnNode(Opcodes.INVOKESTATIC,
                TEST_HOOKS, "safe", "(Ljava/lang/String;Ljava/lang/Object;JLjava/lang/String;)Ljava/lang/String;", false),
                CHAT, false, true)));
        assertNotNull(hooked);
        Class<?> chat = new Loader().define(CHAT, hooked);
        Object instance = chat.getConstructor().newInstance();
        Hooks.SEEN.clear();
        chat.getMethod("say", String.class, long.class, String.class).invoke(instance, "line", 7L, "tag");
        assertEquals("line?", chat.getField("last").get(instance));
        assertEquals(Collections.singletonList("safe line t.Chat 7 tag"), Hooks.SEEN);
    }

    /**
     * A class whose stack map frames drop what is no longer read, as 1.21.4's obfuscated
     * IntegratedServer does: {@code r()} lists no {@code this} after its branch, {@code seen()}
     * no arguments.
     */
    private static byte[] server() {
        ClassWriter writer = new ClassWriter(0);
        writer.visit(Opcodes.V1_8, Opcodes.ACC_PUBLIC, "t/Server", null, "java/lang/Object", null);
        writer.visitField(Opcodes.ACC_PUBLIC, "p", "I", null, null).visitEnd();
        MethodVisitor init = writer.visitMethod(Opcodes.ACC_PUBLIC, "<init>", "()V", null, null);
        init.visitCode();
        init.visitVarInsn(Opcodes.ALOAD, 0);
        init.visitMethodInsn(Opcodes.INVOKESPECIAL, "java/lang/Object", "<init>", "()V", false);
        init.visitInsn(Opcodes.RETURN);
        init.visitMaxs(1, 1);
        init.visitEnd();
        for (String desc : new String[] {"()Z", "(Ljava/lang/String;JI)Z"}) {
            MethodVisitor m = writer.visitMethod(Opcodes.ACC_PUBLIC, desc.equals("()Z") ? "r" : "seen", desc, null, null);
            m.visitCode();
            Label no = new Label();
            Label end = new Label();
            m.visitVarInsn(Opcodes.ALOAD, 0);
            m.visitFieldInsn(Opcodes.GETFIELD, "t/Server", "p", "I");
            m.visitInsn(Opcodes.ICONST_M1);
            m.visitJumpInsn(Opcodes.IF_ICMPLE, no);
            m.visitInsn(Opcodes.ICONST_1);
            m.visitJumpInsn(Opcodes.GOTO, end);
            m.visitLabel(no);
            m.visitFrame(Opcodes.F_FULL, 0, null, 0, null);
            m.visitInsn(Opcodes.ICONST_0);
            m.visitLabel(end);
            m.visitFrame(Opcodes.F_FULL, 0, null, 1, new Object[] {Opcodes.INTEGER});
            m.visitInsn(Opcodes.IRETURN);
            m.visitMaxs(2, 5);
            m.visitEnd();
        }
        writer.visitEnd();
        return writer.toByteArray();
    }

    @Test
    void aHookStillHasItsObjectAndArgumentsWhereTheFramesDroppedThem() throws Exception {
        byte[] hooked = Agent.hook(server(), Arrays.asList(
                new Agent.Pair(new MethodInsnNode(Opcodes.INVOKEVIRTUAL, "t/Server", "r", "()Z", false),
                        new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "published", "(ZLjava/lang/Object;)Z", false)),
                new Agent.Pair(new MethodInsnNode(Opcodes.INVOKEVIRTUAL, "t/Server", "seen", "(Ljava/lang/String;JI)Z", false),
                        new MethodInsnNode(Opcodes.INVOKESTATIC, TEST_HOOKS, "seen",
                                "(ZLjava/lang/Object;Ljava/lang/String;JI)Z", false))));
        assertNotNull(hooked);
        // Defining and calling it runs the verifier, which threw "Bad local variable type" before.
        Class<?> server = new Loader().define("t/Server", hooked);
        Object instance = server.getConstructor().newInstance();
        Hooks.SEEN.clear();
        assertEquals(false, server.getMethod("r").invoke(instance));
        server.getField("p").setInt(instance, -1);
        assertEquals(true, server.getMethod("r").invoke(instance));
        assertEquals(false, server.getMethod("seen", String.class, long.class, int.class).invoke(instance, "Friend", 7L, 2));
        assertEquals(Arrays.asList("published true t.Server", "published false t.Server",
                "seen false t.Server Friend 7 2"), Hooks.SEEN);
    }
}
