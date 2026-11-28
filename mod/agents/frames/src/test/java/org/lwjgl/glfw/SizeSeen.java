package org.lwjgl.glfw;

/** A game's size callback in the tests: keeps the size it was given. */
public class SizeSeen implements GLFWFramebufferSizeCallbackI {
    public static int width;
    public static int height;

    @Override
    public void invoke(long window, int width, int height) {
        SizeSeen.width = width;
        SizeSeen.height = height;
    }
}
