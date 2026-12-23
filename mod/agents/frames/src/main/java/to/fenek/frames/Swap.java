package to.fenek.frames;

import java.lang.instrument.ClassFileTransformer;
import java.security.ProtectionDomain;

import org.objectweb.asm.ClassReader;
import org.objectweb.asm.ClassVisitor;
import org.objectweb.asm.ClassWriter;
import org.objectweb.asm.FieldVisitor;
import org.objectweb.asm.MethodVisitor;
import org.objectweb.asm.Opcodes;

/**
 * Puts a frame count into the call that shows a frame. The code it adds uses only
 * java.lang and fields of the class itself, so it links in any class loader and module;
 * it has no branch, so the method's stack map frames stay as they are. A frame counts
 * {@link #PLAYING} times: 1 while the player plays, 0 in a menu or while away
 * ({@link Play} sets it). Each frame then runs {@link #LOOK}, a {@link Runnable} that
 * does nothing until the agent puts its {@link Look} there.
 */
final class Swap implements ClassFileTransformer {
    /** Frame times in steps of {@link #STEP_NANOS}; the last bin holds the longer ones. */
    static final String BINS = "launcherFrames";
    /** When the last frame was shown ({@link System#nanoTime()}). */
    static final String LAST = "launcherFrameAt";
    /** How much a frame counts now: 1 while the player plays, else 0; 1 from the start. */
    static final String PLAYING = "launcherPlaying";
    /** The window the last frame was shown in, where the call names one, else 0. */
    static final String WINDOW = "launcherWindow";
    /** What runs at each frame, on the thread that shows it: an unstarted thread (nothing) or {@link Look}. */
    static final String LOOK = "launcherLook";
    /** Up to a second: a weak computer's slowest frames take hundreds of milliseconds. */
    static final int SIZE = 10_000;
    /** 0.1 ms. */
    static final long STEP_NANOS = 100_000L;

    /**
     * Class, method and descriptor: LWJGL 3, LWJGL 2, SDL (26.x), Vulkan present (26.2+
     * with {@code --graphicsBackend vulkan}) and the game's own DXGI present on Windows
     * (26.4+ "preferDXGIPresent": Vulkan draws, a D3D12 swap chain shows the frame and
     * Vulkan presents nothing). LWJGL's public {@code vkQueuePresentKHR} calls the
     * unchecked {@code nvkQueuePresentKHR}, so counting that one counts both.
     */
    static final String[][] TARGETS = {
        {"org/lwjgl/glfw/GLFW", "glfwSwapBuffers", "(J)V"},
        {"org/lwjgl/opengl/Display", "update", "(Z)V"},
        {"org/lwjgl/sdl/SDLVideo", "SDL_GL_SwapWindow", "(J)Z"},
        {"org/lwjgl/vulkan/KHRSwapchain", "nvkQueuePresentKHR", "(Lorg/lwjgl/vulkan/VkQueue;J)I"},
        {"com/mojang/renderpearl/util/dx/dxgi/DXGISwapchain3", "present", "(II)I"},
    };

    static String[] target(String className) {
        for (String[] target : TARGETS) {
            if (target[0].equals(className)) {
                return target;
            }
        }
        return null;
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String className,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (redefined != null || className == null || bytes == null) {
            return null;
        }
        String[] target = target(className);
        if (target == null) {
            return null;
        }
        try {
            return rewrite(bytes, target[1], target[2]);
        } catch (Throwable error) {
            // Never in the game's way: the class stays as it was.
            return null;
        }
    }

    /** The class with the count in, or null when it has no such method or has one already. */
    static byte[] rewrite(byte[] bytes, final String method, final String descriptor) {
        ClassReader reader = new ClassReader(bytes);
        final Scan scan = new Scan(method, descriptor);
        reader.accept(scan, ClassReader.SKIP_CODE | ClassReader.SKIP_DEBUG | ClassReader.SKIP_FRAMES);
        if (!scan.found || scan.taken || scan.isInterface) {
            return null;
        }
        final String owner = reader.getClassName();
        ClassWriter writer = new ClassWriter(reader, ClassWriter.COMPUTE_MAXS);
        reader.accept(new ClassVisitor(Opcodes.ASM9, writer) {
            private boolean clinit;

            @Override
            public MethodVisitor visitMethod(
                    int access, String name, String desc, String signature, String[] exceptions) {
                MethodVisitor next = super.visitMethod(access, name, desc, signature, exceptions);
                if ("<clinit>".equals(name)) {
                    clinit = true;
                    return new MethodVisitor(Opcodes.ASM9, next) {
                        @Override
                        public void visitCode() {
                            super.visitCode();
                            emitInit(this, owner);
                        }
                    };
                }
                if (method.equals(name) && descriptor.equals(desc)) {
                    return new MethodVisitor(Opcodes.ASM9, next) {
                        @Override
                        public void visitCode() {
                            super.visitCode();
                            emitCount(this, owner);
                            if (descriptor.startsWith("(J")) {
                                emitWindow(this, owner);
                            }
                            emitLook(this, owner);
                        }
                    };
                }
                return next;
            }

            @Override
            public void visitEnd() {
                int access = Opcodes.ACC_PUBLIC | Opcodes.ACC_STATIC;
                FieldVisitor bins = super.visitField(access, BINS, "[J", null, null);
                bins.visitEnd();
                FieldVisitor last = super.visitField(access, LAST, "J", null, null);
                last.visitEnd();
                FieldVisitor playing = super.visitField(access | Opcodes.ACC_VOLATILE, PLAYING, "J", null, null);
                playing.visitEnd();
                FieldVisitor window = super.visitField(access | Opcodes.ACC_VOLATILE, WINDOW, "J", null, null);
                window.visitEnd();
                FieldVisitor look = super.visitField(access | Opcodes.ACC_VOLATILE, LOOK, "Ljava/lang/Runnable;", null, null);
                look.visitEnd();
                if (!clinit) {
                    MethodVisitor init = super.visitMethod(Opcodes.ACC_STATIC, "<clinit>", "()V", null, null);
                    init.visitCode();
                    emitInit(init, owner);
                    init.visitInsn(Opcodes.RETURN);
                    init.visitMaxs(0, 0);
                    init.visitEnd();
                }
                super.visitEnd();
            }
        }, 0);
        return writer.toByteArray();
    }

    /**
     * {@code BINS = new long[SIZE]; PLAYING = 1; LOOK = new Thread();}: a thread never
     * started, whose {@code run()} does nothing, so the frame's call needs no null check.
     */
    static void emitInit(MethodVisitor mv, String owner) {
        mv.visitIntInsn(Opcodes.SIPUSH, SIZE);
        mv.visitIntInsn(Opcodes.NEWARRAY, Opcodes.T_LONG);
        mv.visitFieldInsn(Opcodes.PUTSTATIC, owner, BINS, "[J");
        mv.visitInsn(Opcodes.LCONST_1);
        mv.visitFieldInsn(Opcodes.PUTSTATIC, owner, PLAYING, "J");
        mv.visitTypeInsn(Opcodes.NEW, "java/lang/Thread");
        mv.visitInsn(Opcodes.DUP);
        mv.visitMethodInsn(Opcodes.INVOKESPECIAL, "java/lang/Thread", "<init>", "()V", false);
        mv.visitFieldInsn(Opcodes.PUTSTATIC, owner, LOOK, "Ljava/lang/Runnable;");
    }

    /** {@code LOOK.run();} */
    static void emitLook(MethodVisitor mv, String owner) {
        mv.visitFieldInsn(Opcodes.GETSTATIC, owner, LOOK, "Ljava/lang/Runnable;");
        mv.visitMethodInsn(Opcodes.INVOKEINTERFACE, "java/lang/Runnable", "run", "()V", true);
    }

    /** {@code WINDOW = window;}, the call's first argument. */
    static void emitWindow(MethodVisitor mv, String owner) {
        mv.visitVarInsn(Opcodes.LLOAD, 0);
        mv.visitFieldInsn(Opcodes.PUTSTATIC, owner, WINDOW, "J");
    }

    /**
     * {@code long now = System.nanoTime();
     * BINS[(int) min(max((now - LAST) / STEP, 0), SIZE - 1)] += PLAYING; LAST = now;}
     * on the stack only, with no branch.
     */
    static void emitCount(MethodVisitor mv, String owner) {
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/System", "nanoTime", "()J", false);
        mv.visitInsn(Opcodes.DUP2);
        mv.visitFieldInsn(Opcodes.GETSTATIC, owner, LAST, "J");
        mv.visitInsn(Opcodes.LSUB);
        mv.visitLdcInsn(STEP_NANOS);
        mv.visitInsn(Opcodes.LDIV);
        mv.visitInsn(Opcodes.LCONST_0);
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "max", "(JJ)J", false);
        mv.visitLdcInsn((long) (SIZE - 1));
        mv.visitMethodInsn(Opcodes.INVOKESTATIC, "java/lang/Math", "min", "(JJ)J", false);
        mv.visitInsn(Opcodes.L2I);
        mv.visitFieldInsn(Opcodes.GETSTATIC, owner, BINS, "[J");
        mv.visitInsn(Opcodes.SWAP);
        mv.visitInsn(Opcodes.DUP2);
        mv.visitInsn(Opcodes.LALOAD);
        mv.visitFieldInsn(Opcodes.GETSTATIC, owner, PLAYING, "J");
        mv.visitInsn(Opcodes.LADD);
        mv.visitInsn(Opcodes.LASTORE);
        mv.visitFieldInsn(Opcodes.PUTSTATIC, owner, LAST, "J");
    }

    /** Whether the class has the method (static), and has not been counted already. */
    private static final class Scan extends ClassVisitor {
        private final String method;
        private final String descriptor;
        boolean found;
        boolean taken;
        boolean isInterface;

        Scan(String method, String descriptor) {
            super(Opcodes.ASM9);
            this.method = method;
            this.descriptor = descriptor;
        }

        @Override
        public void visit(
                int version, int access, String name, String signature, String superName, String[] interfaces) {
            isInterface = (access & Opcodes.ACC_INTERFACE) != 0;
        }

        @Override
        public FieldVisitor visitField(int access, String name, String desc, String signature, Object value) {
            if (BINS.equals(name) || LAST.equals(name) || PLAYING.equals(name) || WINDOW.equals(name)
                    || LOOK.equals(name)) {
                taken = true;
            }
            return null;
        }

        @Override
        public MethodVisitor visitMethod(
                int access, String name, String desc, String signature, String[] exceptions) {
            // An instance method (the DXGI swap chain's) only where no window is read from
            // the first argument: its first local is the object.
            boolean statics = (access & Opcodes.ACC_STATIC) != 0 || !descriptor.startsWith("(J");
            if (method.equals(name)
                    && descriptor.equals(desc)
                    && statics
                    && (access & (Opcodes.ACC_ABSTRACT | Opcodes.ACC_NATIVE)) == 0) {
                found = true;
            }
            return null;
        }
    }
}
