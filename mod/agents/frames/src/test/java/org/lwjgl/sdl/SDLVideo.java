package org.lwjgl.sdl;

/** Stands in for LWJGL's SDL video calls: the flags a window was made with. */
public class SDLVideo {
    public static long flags = -1L;

    public static long SDL_CreateWindow(CharSequence title, int w, int h, long flags) {
        return nSDL_CreateWindow(title.length(), w, h, flags);
    }

    public static long nSDL_CreateWindow(long title, int w, int h, long flags) {
        SDLVideo.flags = flags;
        return w > 0 && h > 0 ? 1L : 0L;
    }

    public static boolean SDL_GL_SwapWindow(long window) {
        return window != 0;
    }
}
