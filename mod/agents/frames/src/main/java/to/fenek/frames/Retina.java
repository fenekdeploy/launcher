package to.fenek.frames;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.lang.instrument.ClassFileTransformer;
import java.security.ProtectionDomain;

import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.Label;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

/**
 * "Fewer pixels on the screen": the game's window draws one pixel a point instead of
 * the screen's two or four, on a Mac's Retina screen or a Windows screen scaled past 100 %.
 * The launcher asks for it with {@link #PROPERTY}{@code =off}.
 *
 * <p>Windows (GLFW and SDL): the thread that makes the window stops being aware of the
 * screen's scale ({@code SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE)}, LWJGL's
 * own call) just before it, so the window is made at 96 DPI: GLFW and SDL see its size in
 * points, the game draws that many pixels, and Windows stretches them over the screen. A
 * Windows without the call (older than 10 1607) throws, which the added code catches.
 *
 * <p>LWJGL 3 (GLFW): before the call that makes the window, the
 * {@code GLFW_COCOA_RETINA_FRAMEBUFFER} hint is set to false. GLFW on a Mac still gives the
 * framebuffer's size at Retina's pixels then (its size and its size callback convert the
 * window to the backing store), so the game would draw four times the pixels the window
 * has and show only a corner of them: both size calls (the unchecked one, and the arrays'
 * one Minecraft uses) also end by asking the window's size, and the size callback's
 * arguments are the window's size before the game reads them. They all go together or not at all: GLFW is changed only when the callback has LWJGL 3.3's
 * shape (libffi, {@code callback(long, long)}).
 *
 * <p>SDL (26.x): {@code SDL_WINDOW_HIGH_PIXEL_DENSITY} is taken out of the window's flags;
 * SDL then gives sizes at one pixel a point itself.
 *
 * <p>The code it adds calls only LWJGL, with no branch but the catch around the Windows
 * call. LWJGL 2 (1.12.2 and older) draws a pixel a point already and is left alone.
 */
final class Retina implements ClassFileTransformer {
    static final String PROPERTY = "fenekskins.retina";
    /** GLFW 3.3's {@code GLFW_COCOA_RETINA_FRAMEBUFFER}. */
    static final int GLFW_COCOA_RETINA_FRAMEBUFFER = 0x00023001;
    /** SDL 3's {@code SDL_WINDOW_HIGH_PIXEL_DENSITY}. */
    static final long SDL_WINDOW_HIGH_PIXEL_DENSITY = 0x0000000000002000L;

    static final String GLFW = "org/lwjgl/glfw/GLFW";
    static final String SIZE_CALLBACK = "org/lwjgl/glfw/GLFWFramebufferSizeCallbackI";
    static final String SDL = "org/lwjgl/sdl/SDLVideo";
    static final String MEMORY = "org/lwjgl/system/MemoryUtil";
    static final String POINTER = "org/lwjgl/system/Pointer";
    /** LWJGL's unchecked calls, which every public overload goes through. */
    static final String GLFW_CREATE = "nglfwCreateWindow";
    static final String GLFW_CREATE_DESC = "(IIJJJ)J";
    static final String GLFW_HINT = "glfwWindowHint";
    static final String GLFW_HINT_DESC = "(II)V";
    static final String GLFW_FB_SIZE = "nglfwGetFramebufferSize";
    static final String GLFW_WINDOW_SIZE = "nglfwGetWindowSize";
    static final String SIZE_DESC = "(JJJ)V";
    /** The arrays' call, which goes to GLFW itself instead of the unchecked one; Minecraft's. */
    static final String GLFW_FB_SIZE_ARRAYS = "glfwGetFramebufferSize";
    static final String GLFW_WINDOW_SIZE_ARRAYS = "glfwGetWindowSize";
    static final String SIZE_ARRAYS_DESC = "(J[I[I)V";
    static final String CALLBACK = "callback";
    static final String CALLBACK_DESC = "(JJ)V";
    static final String SDL_CREATE = "nSDL_CreateWindow";
    static final String SDL_CREATE_DESC = "(JIIJ)J";
    /** {@code nSDL_CreateWindow(long title, int w, int h, long flags)}: flags' slot. */
    static final int SDL_FLAGS_SLOT = 4;
    /** {@code callback(long ret, long args)} of an instance: args' slot. */
    static final int CALLBACK_ARGS_SLOT = 3;
    static final String USER32 = "org/lwjgl/system/windows/User32";
    static final String SET_THREAD_DPI = "SetThreadDpiAwarenessContext";
    static final String SET_THREAD_DPI_DESC = "(J)J";
    /** Windows' {@code DPI_AWARENESS_CONTEXT_UNAWARE}. */
    static final long DPI_AWARENESS_CONTEXT_UNAWARE = -1L;

    /** Whether the game runs on Windows, which the window is made for there. */
    private final boolean windows;

    Retina() {
        this(onWindows());
    }

    Retina(boolean windows) {
        this.windows = windows;
    }

    static boolean onWindows() {
        try {
            String os = System.getProperty("os.name");
            return os != null && os.startsWith("Windows");
        } catch (Throwable ignored) {
            return false;
        }
    }

    /** Whether the launcher asked for Retina off. */
    static boolean asked() {
        try {
            return "off".equals(System.getProperty(PROPERTY));
        } catch (Throwable ignored) {
            return false;
        }
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String className,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (redefined != null || bytes == null) {
            return null;
        }
        try {
            if (GLFW.equals(className)) {
                if (windows) {
                    return glfwWindows(bytes);
                }
                return callbackShaped(loader) ? glfw(bytes) : null;
            }
            if (SIZE_CALLBACK.equals(className) && !windows) {
                return sizeCallback(bytes);
            }
            if (SDL.equals(className)) {
                return sdl(bytes, windows);
            }
        } catch (Throwable error) {
            // Never in the game's way: the window stays as the game makes it.
        }
        return null;
    }

    /** Whether the size callback beside GLFW is LWJGL 3.3's, which {@link #sizeCallback} changes. */
    static boolean callbackShaped(ClassLoader loader) {
        ClassLoader from = loader != null ? loader : ClassLoader.getSystemClassLoader();
        InputStream in = from.getResourceAsStream(SIZE_CALLBACK + ".class");
        if (in == null) {
            return false;
        }
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[4096];
            for (int n; (n = in.read(buffer)) > 0; ) {
                if (out.size() > MAX_CLASS) {
                    return false;
                }
                out.write(buffer, 0, n);
            }
            return has(new ClassReader(out.toByteArray()), CALLBACK, CALLBACK_DESC, false);
        } catch (Throwable error) {
            return false;
        } finally {
            try {
                in.close();
            } catch (Throwable ignored) {
                // Read already.
            }
        }
    }

    static final int MAX_CLASS = 1 << 20;

    /** Whether the class has the method with code: static, or an instance's (a default). */
    static boolean has(ClassReader reader, final String method, final String descriptor, final boolean isStatic) {
        final boolean[] found = {false};
        reader.accept(new ClassVisitor(Opcodes.ASM9) {
            @Override
            public MethodVisitor visitMethod(
                    int access, String name, String desc, String signature, String[] exceptions) {
                if (method.equals(name)
                        && descriptor.equals(desc)
                        && ((access & Opcodes.ACC_STATIC) != 0) == isStatic
                        && (access & (Opcodes.ACC_ABSTRACT | Opcodes.ACC_NATIVE)) == 0) {
                    found[0] = true;
                }
                return null;
            }
        }, ClassReader.SKIP_CODE | ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
        return found[0];
    }

    /** What goes into one method. */
    interface Change {
        /** At the start of the method. */
        void start(MethodVisitor mv, String owner);

        /** Before each return; nothing by default. */
        void end(MethodVisitor mv, String owner);
    }

    /** The class with the changes in, by method name and descriptor. */
    static byte[] change(ClassReader reader, final String[] methods, final Change[] changes) {
        ClassWriter writer = new ClassWriter(reader, ClassWriter.COMPUTE_MAXS);
        final String owner = reader.getClassName();
        reader.accept(new ClassVisitor(Opcodes.ASM9, writer) {
            @Override
            public MethodVisitor visitMethod(
                    int access, String name, String desc, String signature, String[] exceptions) {
                MethodVisitor next = super.visitMethod(access, name, desc, signature, exceptions);
                for (int i = 0; i < changes.length; i++) {
                    if (methods[2 * i].equals(name) && methods[2 * i + 1].equals(desc)) {
                        final Change change = changes[i];
                        return new MethodVisitor(Opcodes.ASM9, next) {
                            @Override
                            public void visitCode() {
                                super.visitCode();
                                change.start(this, owner);
                            }

                            @Override
                            public void visitInsn(int opcode) {
                                if (opcode == Opcodes.RETURN) {
                                    change.end(this, owner);
                                }
                                super.visitInsn(opcode);
                            }
                        };
                    }
                }
                return next;
            }
        }, 0);
        return writer.toByteArray();
    }

    /** GLFW without Retina: the hint before the window, and the size of the window. */
    static byte[] glfw(byte[] bytes) {
        ClassReader reader = new ClassReader(bytes);
        if ((reader.getAccess() & Opcodes.ACC_INTERFACE) != 0
                || !has(reader, GLFW_CREATE, GLFW_CREATE_DESC, true)
                || !has(reader, GLFW_HINT, GLFW_HINT_DESC, true)
                || !has(reader, GLFW_FB_SIZE, SIZE_DESC, true)
                || !has(reader, GLFW_WINDOW_SIZE, SIZE_DESC, true)
                || !has(reader, GLFW_FB_SIZE_ARRAYS, SIZE_ARRAYS_DESC, true)
                || !has(reader, GLFW_WINDOW_SIZE_ARRAYS, SIZE_ARRAYS_DESC, true)) {
            return null;
        }
        Change hint = new Change() {
            @Override
            public void start(MethodVisitor mv, String owner) {
                // glfwWindowHint(GLFW_COCOA_RETINA_FRAMEBUFFER, GLFW_FALSE);
                mv.visitLdcInsn(GLFW_COCOA_RETINA_FRAMEBUFFER);
                mv.visitInsn(Opcodes.ICONST_0);
                mv.visitMethodInsn(Opcodes.INVOKESTATIC, owner, GLFW_HINT, GLFW_HINT_DESC, false);
            }

            @Override
            public void end(MethodVisitor mv, String owner) {}
        };
        Change size = new Change() {
            @Override
            public void start(MethodVisitor mv, String owner) {}

            @Override
            public void end(MethodVisitor mv, String owner) {
                // nglfwGetWindowSize(window, width, height): the same addresses, in points.
                mv.visitVarInsn(Opcodes.LLOAD, 0);
                mv.visitVarInsn(Opcodes.LLOAD, 2);
                mv.visitVarInsn(Opcodes.LLOAD, 4);
                mv.visitMethodInsn(Opcodes.INVOKESTATIC, owner, GLFW_WINDOW_SIZE, SIZE_DESC, false);
            }
        };
        Change sizeArrays = new Change() {
            @Override
            public void start(MethodVisitor mv, String owner) {}

            @Override
            public void end(MethodVisitor mv, String owner) {
                // glfwGetWindowSize(window, width, height): the same arrays, in points.
                mv.visitVarInsn(Opcodes.LLOAD, 0);
                mv.visitVarInsn(Opcodes.ALOAD, 2);
                mv.visitVarInsn(Opcodes.ALOAD, 3);
                mv.visitMethodInsn(
                        Opcodes.INVOKESTATIC, owner, GLFW_WINDOW_SIZE_ARRAYS, SIZE_ARRAYS_DESC, false);
            }
        };
        return change(
                reader,
                new String[] {
                    GLFW_CREATE, GLFW_CREATE_DESC,
                    GLFW_FB_SIZE, SIZE_DESC,
                    GLFW_FB_SIZE_ARRAYS, SIZE_ARRAYS_DESC
                },
                new Change[] {hint, size, sizeArrays});
    }

    /**
     * {@code try { User32.SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_UNAWARE); }
     * catch (Throwable ignored) {}}: at a method's start, where its frame is the arguments'.
     */
    static void unaware(MethodVisitor mv) {
        Label from = new Label();
        Label to = new Label();
        Label caught = new Label();
        Label after = new Label();
        mv.visitTryCatchBlock(from, to, caught, "java/lang/Throwable");
        mv.visitLabel(from);
        mv.visitLdcInsn(DPI_AWARENESS_CONTEXT_UNAWARE);
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, USER32, SET_THREAD_DPI, SET_THREAD_DPI_DESC, false);
        mv.visitInsn(Opcodes.POP2);
        mv.visitLabel(to);
        mv.visitJumpInsn(Opcodes.GOTO, after);
        mv.visitLabel(caught);
        mv.visitFrame(Opcodes.F_SAME1, 0, null, 1, new Object[] {"java/lang/Throwable"});
        mv.visitInsn(Opcodes.POP);
        mv.visitLabel(after);
        mv.visitFrame(Opcodes.F_SAME, 0, null, 0, null);
        // The method's own first frame, if it has one there, comes one instruction on.
        mv.visitInsn(Opcodes.NOP);
    }

    /** GLFW on Windows: the window made at 96 DPI; its sizes are then the points already. */
    static byte[] glfwWindows(byte[] bytes) {
        ClassReader reader = new ClassReader(bytes);
        if ((reader.getAccess() & Opcodes.ACC_INTERFACE) != 0
                || !has(reader, GLFW_CREATE, GLFW_CREATE_DESC, true)) {
            return null;
        }
        Change made = new Change() {
            @Override
            public void start(MethodVisitor mv, String owner) {
                unaware(mv);
            }

            @Override
            public void end(MethodVisitor mv, String owner) {}
        };
        return change(reader, new String[] {GLFW_CREATE, GLFW_CREATE_DESC}, new Change[] {made});
    }

    /**
     * The size callback's arguments become the window's size, in points, before it reads
     * them: {@code nglfwGetWindowSize(*args[0], args[1], args[2])}.
     */
    static byte[] sizeCallback(byte[] bytes) {
        ClassReader reader = new ClassReader(bytes);
        if (!has(reader, CALLBACK, CALLBACK_DESC, false)) {
            return null;
        }
        Change points = new Change() {
            @Override
            public void start(MethodVisitor mv, String owner) {
                pointer(mv, 0);
                mv.visitMethodInsn(Opcodes.INVOKESTATIC, MEMORY, "memGetAddress", "(J)J", false);
                pointer(mv, 1);
                pointer(mv, 2);
                mv.visitMethodInsn(Opcodes.INVOKESTATIC, GLFW, GLFW_WINDOW_SIZE, SIZE_DESC, false);
            }

            @Override
            public void end(MethodVisitor mv, String owner) {}
        };
        return change(reader, new String[] {CALLBACK, CALLBACK_DESC}, new Change[] {points});
    }

    /** {@code memGetAddress(args + index * POINTER_SIZE)}: where argument {@code index} is. */
    static void pointer(MethodVisitor mv, int index) {
        mv.visitVarInsn(Opcodes.LLOAD, CALLBACK_ARGS_SLOT);
        mv.visitLdcInsn(index);
        mv.visitFieldInsn(Opcodes.GETSTATIC, POINTER, "POINTER_SIZE", "I");
        mv.visitInsn(Opcodes.IMUL);
        mv.visitInsn(Opcodes.I2L);
        mv.visitInsn(Opcodes.LADD);
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, MEMORY, "memGetAddress", "(J)J", false);
    }

    /** SDL without high pixel density, and on Windows made at 96 DPI. */
    static byte[] sdl(byte[] bytes, final boolean windows) {
        ClassReader reader = new ClassReader(bytes);
        if ((reader.getAccess() & Opcodes.ACC_INTERFACE) != 0
                || !has(reader, SDL_CREATE, SDL_CREATE_DESC, true)) {
            return null;
        }
        Change flags = new Change() {
            @Override
            public void start(MethodVisitor mv, String owner) {
                if (windows) {
                    unaware(mv);
                }
                // flags &= ~SDL_WINDOW_HIGH_PIXEL_DENSITY;
                mv.visitVarInsn(Opcodes.LLOAD, SDL_FLAGS_SLOT);
                mv.visitLdcInsn(~SDL_WINDOW_HIGH_PIXEL_DENSITY);
                mv.visitInsn(Opcodes.LAND);
                mv.visitVarInsn(Opcodes.LSTORE, SDL_FLAGS_SLOT);
            }

            @Override
            public void end(MethodVisitor mv, String owner) {}
        };
        return change(reader, new String[] {SDL_CREATE, SDL_CREATE_DESC}, new Change[] {flags});
    }
}
