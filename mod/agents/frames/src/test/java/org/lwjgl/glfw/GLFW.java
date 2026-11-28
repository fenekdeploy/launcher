package org.lwjgl.glfw;

/** Stands in for LWJGL 3's GLFW in the tests: a static initializer and a branchy body. */
public class GLFW {
    public static int shown;
    static final boolean CHECKS;

    static {
        CHECKS = Boolean.parseBoolean("true");
    }

    public static void glfwSwapBuffers(long window) {
        if (CHECKS && window == 0) {
            throw new IllegalArgumentException("no window");
        }
        switch ((int) (window % 3)) {
            case 0:
                shown += 1;
                break;
            case 1:
                shown += 1;
                break;
            default:
                for (int i = 0; i < 1; i++) {
                    shown += 1;
                }
        }
    }

    public static void glfwPollEvents() {}

    /** The last value each hint was given, as GLFW keeps them until the next window. */
    public static final java.util.Map<Integer, Integer> hints = new java.util.HashMap<>();

    public static void glfwWindowHint(int hint, int value) {
        hints.put(hint, value);
    }

    public static long glfwCreateWindow(int width, int height, CharSequence title, long monitor, long share) {
        return nglfwCreateWindow(width, height, title.length(), monitor, share);
    }

    public static long nglfwCreateWindow(int width, int height, long title, long monitor, long share) {
        if (CHECKS && width <= 0) {
            return 0L;
        }
        return width * 10_000L + height;
    }

    /** A window's size in points is in its handle: width * 10 000 + height. */
    public static void nglfwGetWindowSize(long window, long width, long height) {
        if (width != 0) {
            org.lwjgl.system.MemoryUtil.memPutInt(width, (int) (window / 10_000L));
        }
        if (height != 0) {
            org.lwjgl.system.MemoryUtil.memPutInt(height, (int) (window % 10_000L));
        }
    }

    /** As GLFW 3.4 on a Mac: the backing store's size, twice the points, even without Retina. */
    public static void nglfwGetFramebufferSize(long window, long width, long height) {
        if (width != 0) {
            org.lwjgl.system.MemoryUtil.memPutInt(width, (int) (window / 10_000L) * 2);
        }
        if (height == 0) {
            return;
        }
        org.lwjgl.system.MemoryUtil.memPutInt(height, (int) (window % 10_000L) * 2);
    }

    public static void glfwGetWindowSize(long window, int[] width, int[] height) {
        if (width != null) {
            width[0] = (int) (window / 10_000L);
        }
        if (height != null) {
            height[0] = (int) (window % 10_000L);
        }
    }

    /** The arrays' call goes to GLFW itself, not through the unchecked one. */
    public static void glfwGetFramebufferSize(long window, int[] width, int[] height) {
        if (width != null) {
            width[0] = (int) (window / 10_000L) * 2;
        }
        if (height != null) {
            height[0] = (int) (window % 10_000L) * 2;
        }
    }

    /** The input the tests set: the cursor's mode, the keys and buttons held, the cursor. */
    public static int cursorMode = 0x00034001;
    public static final java.util.Set<Integer> keys = new java.util.HashSet<>();
    public static final java.util.Set<Integer> buttons = new java.util.HashSet<>();
    public static double cursorX;

    /** The thread that last asked GLFW anything about input. */
    public static volatile Thread askedOn;

    public static int glfwGetInputMode(long window, int mode) {
        askedOn = Thread.currentThread();
        return mode == 0x00033001 ? cursorMode : 0;
    }

    public static int glfwGetKey(long window, int key) {
        return keys.contains(key) ? 1 : 0;
    }

    public static int glfwGetMouseButton(long window, int button) {
        return buttons.contains(button) ? 1 : 0;
    }

    public static void glfwGetCursorPos(long window, double[] x, double[] y) {
        x[0] = cursorX;
        y[0] = 0;
    }
}
