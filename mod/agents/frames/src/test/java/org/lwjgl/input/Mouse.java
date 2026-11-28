package org.lwjgl.input;

/** Stands in for LWJGL 2's Mouse: whether the game caught it, and where it is. */
public class Mouse {
    public static boolean grabbed;
    public static int x;

    public static boolean isGrabbed() {
        return grabbed;
    }

    public static boolean isButtonDown(int button) {
        return false;
    }

    public static int getX() {
        return x;
    }

    public static int getY() {
        return 0;
    }
}
