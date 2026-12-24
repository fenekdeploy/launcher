package to.fenek.compat;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.nio.charset.StandardCharsets;
import java.security.ProtectionDomain;
import java.util.List;
import java.util.function.IntBinaryOperator;

/**
 * How long a weak phone catches its world up before a frame.
 *
 * <p>The game steps its side of the world 20 times a second and, when it is behind, up to
 * 10 times before a frame. While one step takes about 50 ms it never gets even, so every
 * frame carries 10 steps: on the lab's weakest phone the first 75 seconds in a world drew
 * 2 frames a second, until Java had compiled the code. The option {@code ticks=<ms>}
 * starts no further step once a frame's steps have taken that long (there it drew 6 to 7,
 * and the world went no slower). A frame whose steps are quick still does all of them, so
 * a phone that is only slow to draw loses nothing. 0 leaves the game as it is, and {@code
 * ,say} after the number prints every five seconds how many steps were due and done and
 * how long they took, for the phone lab.
 *
 * <p>The game's loop reads {@code iload <step>; bipush 10; iload <due>; invokestatic
 * Math.min; if_icmpge}, the same in 1.21.4 and 26.4.1. Only a class that names its counter
 * {@code clientTick} and holds that sequence once is changed: the step's number takes the
 * place of the 10, and the call goes to a new method of the same class, both instructions
 * of the same length. The new method finds
 * {@link #steps} through the system class loader, as {@link Bridges} finds the guard, so it is
 * reached from whatever class loader or module the game is in, and does the game's own
 * {@code Math.min} when anything there fails; any code of the game can ask for that object,
 * so it holds numbers only. Anything else is left as it was.
 */
public final class CatchUp implements ClassFileTransformer {
    static final String OPTION = "ticks=";
    /** What the lab reads in the game's output. */
    static final String SAID = "[launcher-compat] client steps: ";

    static final String FAILED = "[launcher-compat] client steps not limited: ";

    /** What the game's changed loop asks. */
    private static volatile IntBinaryOperator steps;

    static final String ADDED = "launcher$steps";
    private static final int MAX_MS = 500;
    private static final String SAY = ",say";
    private static final String DESCRIPTOR = "(II)I";
    private static final byte[] COUNTER = "clientTick".getBytes(StandardCharsets.US_ASCII);
    private static final long EVERY = 5_000_000_000L;

    /** The game's own most steps before a frame. */
    private static final int MOST = 10;

    private static final int BIPUSH = 0x10;
    private static final int ILOAD = 0x15;
    private static final int ILOAD_0 = 0x1a;
    private static final int INVOKESTATIC = 0xb8;
    private static final int IF_ICMPGE = 0xa2;

    private final Instrumentation inst;

    /** The loop is changed: no other class is, on whatever thread it loads. */
    private volatile boolean changed;

    private CatchUp(Instrumentation inst) {
        this.inst = inst;
    }

    static void install(String option, Instrumentation inst) {
        boolean says = option.endsWith(SAY);
        int ms = -1;
        try {
            ms = Integer.parseInt(says ? option.substring(0, option.length() - SAY.length()) : option);
        } catch (NumberFormatException e) {
            // Below.
        }
        if (ms < 0 || ms > MAX_MS) {
            System.out.println(FAILED + "limit");
            return;
        }
        steps = new Steps(ms, says);
        inst.addTransformer(new CatchUp(inst));
    }

    /** Called by the new method of the game's class. */
    public static IntBinaryOperator steps() {
        return steps;
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (changed || redefined != null || bytes == null || !SpawnChunks.holds(bytes, COUNTER)) {
            return null;
        }
        try {
            byte[] out = limited(bytes);
            if (out != null) {
                changed = true;
                inst.removeTransformer(this);
            }
            return out;
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread class");
            return null;
        }
    }

    /**
     * The class with its loop's call sent to a new method, or {@code null} when the loop is
     * not there once. The new method is {@code CatchUp.steps().applyAsInt(step, due)} by
     * reflection, and {@code Math.min(10, due)} when that throws.
     */
    static byte[] limited(byte[] bytes) throws IOException {
        ClassFile c = new ClassFile(bytes);
        byte[] found = null;
        int at = -1;
        int most = -1;
        int step = -1;
        for (ClassFile.Method method : c.methods) {
            int attribute = c.codeOf(method);
            if (attribute < 0) {
                continue;
            }
            byte[] code = method.attributes.get(attribute);
            // After max_stack, max_locals and the code's length, up to its end.
            int end = 8 + (u(code, 4) << 24 | u(code, 5) << 16 | u(code, 6) << 8 | u(code, 7));
            int before = -1;
            for (int i = 8; i < end; i += ClassFile.instructionLength(code, 8, i - 8)) {
                int call = callOf(c, code, i, end);
                if (call >= 0) {
                    if (found != null) {
                        return null;
                    }
                    found = code;
                    at = call;
                    most = i;
                    step = before < 0 ? -1 : loaded(code, before);
                }
                before = i;
            }
        }
        if (found == null || step < 0) {
            return null;
        }
        int loader = c.addClass("java/lang/ClassLoader");
        int system = c.addMethodRef(loader, "getSystemClassLoader", "()Ljava/lang/ClassLoader;", false);
        int load = c.addMethodRef(loader, "loadClass", "(Ljava/lang/String;)Ljava/lang/Class;", false);
        int find = c.addMethodRef(c.addClass("java/lang/Class"), "getMethod",
                "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;", false);
        int invoke = c.addMethodRef(c.addClass("java/lang/reflect/Method"), "invoke",
                "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;", false);
        int min = c.addMethodRef(c.addClass("java/lang/Math"), "min", DESCRIPTOR, false);
        int throwable = c.addClass("java/lang/Throwable");
        int map = c.addUtf8("StackMapTable");
        int operator = c.addClass("java/util/function/IntBinaryOperator");
        int apply = c.addMethodRef(operator, "applyAsInt", DESCRIPTOR, true);
        int added = c.addMethodRef(c.thisClass, ADDED, DESCRIPTOR, false);
        ByteArrayOutputStream code = new ByteArrayOutputStream();
        op(code, INVOKESTATIC, system);
        op(code, 0x13, c.addString(CatchUp.class.getName())); // ldc_w
        op(code, 0xB6, load); // invokevirtual
        op(code, 0x13, c.addString("steps"));
        code.write(0x01); // aconst_null: no parameters
        op(code, 0xB6, find);
        code.write(0x01);
        code.write(0x01);
        op(code, 0xB6, invoke);
        op(code, 0xC0, operator); // checkcast
        code.write(ILOAD_0);
        code.write(ILOAD_0 + 1);
        op(code, 0xB9, apply); // invokeinterface
        code.write(3);
        code.write(0);
        code.write(0xAC); // ireturn
        int handler = code.size();
        code.write(0x57); // pop
        code.write(BIPUSH);
        code.write(MOST);
        code.write(ILOAD_0 + 1);
        op(code, INVOKESTATIC, min);
        code.write(0xAC);
        ClassFile.Method steps = new ClassFile.Method();
        steps.access = ClassFile.ACC_PRIVATE | ClassFile.ACC_STATIC;
        steps.name = c.addUtf8(ADDED);
        steps.descriptor = c.addUtf8(DESCRIPTOR);
        steps.attributeNames.add(new int[] {c.addUtf8("Code")});
        steps.attributes.add(ClassFile.guardedCode(3, 2, code.toByteArray(), handler, throwable, map));
        c.methods.add(steps);
        found[most] = ILOAD;
        found[most + 1] = (byte) step;
        found[at + 1] = (byte) (added >> 8);
        found[at + 2] = (byte) added;
        return c.bytes();
    }

    /** Where the loop's call is when its {@code bipush 10} is at {@code i}, or -1. */
    private static int callOf(ClassFile c, byte[] code, int i, int end) {
        if (i + 7 >= end || u(code, i) != BIPUSH || code[i + 1] != MOST) {
            return -1;
        }
        List<Integer> min = c.findMethodRefs("java/lang/Math", "min", DESCRIPTOR);
        int load = u(code, i + 2);
        int call = load >= ILOAD_0 && load < ILOAD_0 + 4 ? i + 3 : load == ILOAD ? i + 4 : -1;
        return call > 0
                        && call + 3 < end
                        && u(code, call) == INVOKESTATIC
                        && min.contains(u(code, call + 1) << 8 | u(code, call + 2))
                        && u(code, call + 3) == IF_ICMPGE
                ? call
                : -1;
    }

    /** The variable that the instruction at {@code i} loads as a whole number, or -1. */
    private static int loaded(byte[] code, int i) {
        int load = u(code, i);
        if (load >= ILOAD_0 && load < ILOAD_0 + 4) {
            return load - ILOAD_0;
        }
        return load == ILOAD ? u(code, i + 1) : -1;
    }

    private static void op(ByteArrayOutputStream code, int opcode, int index) {
        code.write(opcode);
        code.write(index >> 8);
        code.write(index);
    }

    private static int u(byte[] b, int at) {
        return b[at] & 0xff;
    }

    /** What the game's loop asks before each step. */
    private static final class Steps implements IntBinaryOperator {
        /** The longest a frame's steps take before no further one starts; 0 for no limit. */
        private final long enough;

        private final boolean says;

        // The render thread alone runs the loop.
        private long before;
        private long inFrame;
        private long since;
        private int frames;
        private long due;
        private long done;
        private long spent;
        private long longest;

        Steps(int ms, boolean says) {
            this.enough = ms * 1_000_000L;
            this.says = says;
        }

        /**
         * The game's {@code Math.min(10, due)}. The loop asks before every step and once more
         * after the last, so the calls also tell a step's time; 0 ends the frame's steps. The
         * step's number tells a new frame, also after one whose loop something else ended.
         */
        @Override
        public int applyAsInt(int step, int waiting) {
            long time = System.nanoTime();
            if (step > 0) {
                long took = time - before;
                inFrame += took;
                spent += took;
                longest = Math.max(longest, took);
                done++;
            } else {
                if (since == 0) {
                    since = time;
                } else if (says && time - since >= EVERY) {
                    say(time - since);
                    since = time;
                }
                frames++;
                due += Math.max(waiting, 0);
                inFrame = 0;
            }
            before = time;
            return step > 0 && enough > 0 && inFrame >= enough ? 0 : Math.min(MOST, waiting);
        }

        private void say(long window) {
            System.out.println(
                    SAID + "limit " + enough / 1_000_000 + " ms, " + window / 1_000_000 + " ms, frames "
                            + frames + ", due " + due + ", done " + done + ", in steps "
                            + spent / 1_000_000 + " ms, longest " + longest / 1_000_000 + " ms");
            frames = 0;
            due = 0;
            done = 0;
            spent = 0;
            longest = 0;
        }
    }
}
