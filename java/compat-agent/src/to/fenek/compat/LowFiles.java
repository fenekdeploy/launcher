package to.fenek.compat;

import java.io.ByteArrayOutputStream;
import java.io.FileInputStream;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;
import java.util.ArrayList;
import java.util.List;

/**
 * Low file numbers for the game's window on Linux.
 *
 * <p>GLFW up to LWJGL 3.3.1 (Minecraft 1.13 to 1.20.1) waits for the X server with
 * {@code select}, which only takes file numbers under 1024. Java holds every mod's jar open,
 * so with a large pack the connection to the X server gets a higher number, {@code select}
 * writes past its set on the stack, and the game dies as it opens its window: SIGSEGV in
 * libglfw or "stack smashing detected".
 *
 * <p>The system gives the lowest free number, so the agent holds a few from the start and
 * lets them go as {@code glfwInit} begins, which opens the connection and GLFW's other
 * files. GLFW's class gets its {@code glfwInit} renamed and a new one in its place that runs
 * this class first; anything else in it stays. A newer GLFW loses nothing by it. It prints
 * fixed words only.
 */
public final class LowFiles implements ClassFileTransformer, Runnable {
    static final String OPTION = "low-files";
    static final String KEPT = "[launcher-compat] low files: kept for the window";

    static final String FAILED = "[launcher-compat] low files not kept: ";

    static final String CLASS = "org/lwjgl/glfw/GLFW";
    static final String INIT = "glfwInit";
    static final String INIT_DESCRIPTOR = "()Z";
    static final String RENAMED = "launcher$glfwInit";
    /** The connection, a pipe, the gamepads' watch and room for what a driver opens. */
    static final int COUNT = 32;

    private static final List<FileInputStream> HELD = new ArrayList<>();

    /** The new {@code glfwInit} makes one, through the system class loader. */
    public LowFiles() {}

    static void install(Instrumentation inst) {
        synchronized (HELD) {
            try {
                while (HELD.size() < COUNT) {
                    HELD.add(new FileInputStream("/dev/null"));
                }
            } catch (IOException e) {
                System.out.println(FAILED + "no file");
                letGo();
                return;
            }
        }
        inst.addTransformer(new LowFiles());
    }

    /** From the new {@code glfwInit}, before the game's own. */
    @Override
    public void run() {
        letGo();
    }

    private static void letGo() {
        synchronized (HELD) {
            for (FileInputStream file : HELD) {
                try {
                    file.close();
                } catch (IOException e) {
                    // Its number stays taken; the others are enough.
                }
            }
            HELD.clear();
        }
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (redefined != null || bytes == null || !CLASS.equals(name)) {
            return null;
        }
        try {
            byte[] out = rewrite(bytes);
            System.out.println(out == null ? FAILED + "another GLFW" : KEPT);
            if (out == null) {
                letGo();
            }
            return out;
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread GLFW");
            letGo();
            return null;
        }
    }

    /**
     * GLFW's class with {@code glfwInit} renamed and a new one in its place: {@code ((Runnable)
     * Class.forName(<this class>, true, ClassLoader.getSystemClassLoader()).newInstance())
     * .run(); return launcher$glfwInit();}. It has no branch, so it needs no stack map.
     */
    static byte[] rewrite(byte[] bytes) throws IOException {
        ClassFile c = new ClassFile(bytes);
        ClassFile.Method init = c.method(INIT, INIT_DESCRIPTOR);
        if (init == null || c.method(RENAMED, INIT_DESCRIPTOR) != null || c.codeOf(init) < 0) {
            return null;
        }
        init.name = c.addUtf8(RENAMED);
        int type = c.addClass("java/lang/Class");
        int loader = c.addClass("java/lang/ClassLoader");
        int runnable = c.addClass("java/lang/Runnable");
        int system = c.addMethodRef(loader, "getSystemClassLoader", "()Ljava/lang/ClassLoader;", false);
        int forName = c.addMethodRef(type, "forName",
                "(Ljava/lang/String;ZLjava/lang/ClassLoader;)Ljava/lang/Class;", false);
        int make = c.addMethodRef(type, "newInstance", "()Ljava/lang/Object;", false);
        int run = c.addMethodRef(runnable, "run", "()V", true);
        int renamed = c.addMethodRef(c.thisClass, RENAMED, INIT_DESCRIPTOR, false);
        ByteArrayOutputStream code = new ByteArrayOutputStream();
        op(code, 0x13, c.addString("to.fenek.compat.LowFiles"));
        code.write(0x04); // iconst_1
        op(code, 0xB8, system);
        op(code, 0xB8, forName);
        op(code, 0xB6, make);
        op(code, 0xC0, runnable);
        op(code, 0xB9, run);
        code.write(1);
        code.write(0);
        op(code, 0xB8, renamed);
        code.write(0xAC); // ireturn
        ClassFile.Method first = new ClassFile.Method();
        first.access = init.access;
        first.name = c.addUtf8(INIT);
        first.descriptor = c.addUtf8(INIT_DESCRIPTOR);
        first.attributeNames.add(new int[] {c.addUtf8("Code")});
        first.attributes.add(ClassFile.codeAttribute(3, 0, code.toByteArray()));
        c.methods.add(first);
        return c.bytes();
    }

    private static void op(ByteArrayOutputStream code, int opcode, int index) {
        code.write(opcode);
        code.write(index >> 8);
        code.write(index);
    }
}
