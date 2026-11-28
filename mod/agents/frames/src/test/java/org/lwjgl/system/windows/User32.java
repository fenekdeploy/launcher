package org.lwjgl.system.windows;

/** Stands in for LWJGL's User32 in the tests: the thread's DPI awareness, as Windows keeps it. */
public class User32 {
    public static long context = -4L;
    /** Older than Windows 10 1607: the call is not there and LWJGL throws. */
    public static boolean missing;

    public static long SetThreadDpiAwarenessContext(long value) {
        if (missing) {
            throw new NullPointerException("A required function is missing: SetThreadDpiAwarenessContext");
        }
        long before = context;
        context = value;
        return before;
    }
}
