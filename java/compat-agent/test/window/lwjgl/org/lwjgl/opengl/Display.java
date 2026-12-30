package org.lwjgl.opengl;

/** A stand-in of LWJGL 2's: the window's size. */
public final class Display {
    static int width = 854;

    public static int getWidth() {
        return width;
    }

    public static int getHeight() {
        return 480;
    }
}
