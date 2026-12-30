package to.fenek.compat;

import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.security.ProtectionDomain;
import java.util.concurrent.Executor;

/**
 * An old game's window on a Mac (LWJGL 2, Minecraft before 1.13). LWJGL 2 makes the window on
 * macOS's main thread, but ties the OpenGL context to it, updates it on every frame and
 * lets it go on the game's own thread, while the main thread draws the window for the
 * first time. AppKit allows that work on the main thread alone, and now and then ends the
 * game for it as the window opens ("The window has been marked as needing another Display
 * Window pass, but it has already had 3"). Letting the player resize the window or not,
 * which the game asks again as it leaves full screen, has the same fault.
 *
 * <p>This sends those calls to the main thread and waits for them, as LWJGL 2 itself does to make the window. Making the context current
 * and showing a frame stay on the game's thread. The way there is Apple's own
 * {@code Dispatch}, which only Java 8 for macOS has: without it, or when LWJGL's class
 * reads otherwise, nothing changes. It prints fixed words only.
 */
public final class MainThread implements ClassFileTransformer {
    static final String OPTION = "main-thread";
    static final String ON = "[launcher-compat] window calls on the main thread";
    static final String FAILED = "[launcher-compat] window calls not on the main thread: ";

    static final String CONTEXT = "org/lwjgl/opengl/MacOSXContextImplementation";
    static final String DISPLAY = "org/lwjgl/opengl/MacOSXDisplay";
    private static final String SELF = "to/fenek/compat/MainThread";
    private static final String ONE = "(Ljava/nio/ByteBuffer;)V";
    private static final String TWO = "(Ljava/nio/ByteBuffer;Ljava/nio/ByteBuffer;)V";
    private static final String[][] CONTEXT_CALLS = {
        {"setView", TWO, TWO}, {"nUpdate", ONE, ONE}, {"clearDrawable", ONE, ONE},
        {"nDestroy", ONE, ONE},
    };
    // The window itself becomes the first of what the static method takes.
    private static final String[][] DISPLAY_CALLS = {
        {"nSetResizable", "(Ljava/nio/ByteBuffer;Z)V", "(Ljava/lang/Object;Ljava/nio/ByteBuffer;Z)V"},
    };

    private static final long UPDATE_EVERY = 250_000_000L;

    private static volatile Executor main;
    private static volatile long updated;
    private static volatile long updatedSize;

    private MainThread() {}

    static void install(Instrumentation inst) {
        inst.addTransformer(new MainThread());
    }

    @Override
    public byte[] transform(ClassLoader loader, String name, Class<?> redefined,
            ProtectionDomain domain, byte[] bytes) {
        String[][] calls = CONTEXT.equals(name) ? CONTEXT_CALLS : DISPLAY_CALLS;
        if ((!CONTEXT.equals(name) && !DISPLAY.equals(name)) || redefined != null) {
            return null;
        }
        String failed;
        try {
            // The changed class calls this one, so its loader must know it.
            if (loader == null || Class.forName(MainThread.class.getName(), false, loader)
                    != MainThread.class) {
                failed = "loader";
            } else {
                byte[] out = patched(bytes, name, calls);
                if (out != null && main == null) {
                    main = mainThread();
                }
                failed = out == null ? "no method" : main == null ? "no way there" : null;
                if (failed == null) {
                    if (CONTEXT.equals(name)) {
                        System.out.println(ON);
                    }
                    return out;
                }
            }
        } catch (Throwable e) {
            failed = "unread class";
        }
        System.out.println(FAILED + failed);
        return null;
    }

    /** Every one of {@code calls} sent here, or {@code null} when one is not there. */
    static byte[] patched(byte[] bytes, String name, String[][] calls) throws IOException {
        ClassFile c = new ClassFile(bytes);
        for (String[] call : calls) {
            int from = c.findMethodRef(name, call[0], call[1]);
            ClassFile.Method made = c.method(call[0], call[1]);
            boolean ofClass = call[1].equals(call[2]);
            if (from < 0
                    || made == null
                    || (made.access & ClassFile.ACC_PRIVATE) == 0
                    || ((made.access & ClassFile.ACC_STATIC) != 0) != ofClass) {
                return null;
            }
            int to = c.addMethodRef(c.addClass(SELF), call[0], call[2], false);
            int changed = 0;
            for (ClassFile.Method method : c.methods) {
                int code = c.codeOf(method);
                if (code >= 0) {
                    changed += ClassFile.retarget(method.attributes.get(code), from, to, true);
                }
            }
            if (changed == 0) {
                return null;
            }
        }
        return c.bytes();
    }

    /** Apple's queue of the main thread, which waits for what it is given. */
    private static Executor mainThread() {
        try {
            Class<?> dispatch = Class.forName("com.apple.concurrent.Dispatch");
            Object queues = dispatch.getMethod("getInstance").invoke(null);
            return (Executor) dispatch.getMethod("getBlockingMainQueueExecutor").invoke(queues);
        } catch (ReflectiveOperationException | RuntimeException e) {
            return null;
        }
    }

    /** Called by LWJGL's class, as are the four below. */
    public static void setView(ByteBuffer peer, ByteBuffer context) throws Exception {
        run(Calls.SET_VIEW, null, peer, context);
        updated = 0;
    }

    /**
     * LWJGL 2 asks for this on every frame, though it is needed only once the window changed;
     * waiting for the main thread each time costs frames. So: at a new size, and else a few
     * times a second for what the size does not tell (another screen).
     */
    public static void nUpdate(ByteBuffer context) throws Exception {
        long size = (long) (Integer) Size.WIDTH.invoke(null) << 32 | (Integer) Size.HEIGHT.invoke(null);
        long now = System.nanoTime();
        if (updated != 0 && size == updatedSize && now - updated < UPDATE_EVERY) {
            return;
        }
        run(Calls.UPDATE, null, context);
        updatedSize = size;
        updated = now;
    }

    public static void clearDrawable(ByteBuffer context) throws Exception {
        run(Calls.CLEAR, null, context);
    }

    public static void nDestroy(ByteBuffer context) throws Exception {
        run(Calls.DESTROY, null, context);
    }

    public static void nSetResizable(Object display, ByteBuffer window, boolean resizable)
            throws Exception {
        run(Resizable.CALL, display, window, resizable);
    }

    private static void run(final Method call, final Object on, final Object... with) throws Exception {
        final Throwable[] thrown = new Throwable[1];
        main.execute(new Runnable() {
            @Override
            public void run() {
                try {
                    call.invoke(on, with);
                } catch (InvocationTargetException e) {
                    thrown[0] = e.getCause();
                } catch (Throwable e) {
                    thrown[0] = e;
                }
            }
        });
        if (thrown[0] instanceof Error) {
            throw (Error) thrown[0];
        }
        if (thrown[0] != null) {
            throw (Exception) thrown[0];
        }
    }

    /** LWJGL's own methods, found once its class is there. */
    private static final class Calls {
        static final Method SET_VIEW = find(CONTEXT, "setView", ByteBuffer.class, ByteBuffer.class);
        static final Method UPDATE = find(CONTEXT, "nUpdate", ByteBuffer.class);
        static final Method CLEAR = find(CONTEXT, "clearDrawable", ByteBuffer.class);
        static final Method DESTROY = find(CONTEXT, "nDestroy", ByteBuffer.class);
    }

    private static final class Size {
        static final Method WIDTH = find("org/lwjgl/opengl/Display", "getWidth");
        static final Method HEIGHT = find("org/lwjgl/opengl/Display", "getHeight");
    }

    private static final class Resizable {
        static final Method CALL = find(DISPLAY, "nSetResizable", ByteBuffer.class, boolean.class);
    }

    private static Method find(String owner, String name, Class<?>... takes) {
        try {
            Method method = Class.forName(owner.replace('/', '.'), false,
                    MainThread.class.getClassLoader()).getDeclaredMethod(name, takes);
            method.setAccessible(true);
            return method;
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(e);
        }
    }
}
