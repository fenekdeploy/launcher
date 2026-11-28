package org.lwjgl.sdl;

/** Stands in for LWJGL's SDL mouse calls: relative mode by window, the buttons held. */
public class SDLMouse {
    public static long relative;
    public static int buttons;

    public static boolean SDL_GetWindowRelativeMouseMode(long window) {
        return window != 0 && window == relative;
    }

    public static int nSDL_GetMouseState(long x, long y) {
        if (x != 0 || y != 0) {
            throw new IllegalArgumentException("only the buttons are asked for");
        }
        return buttons;
    }
}
