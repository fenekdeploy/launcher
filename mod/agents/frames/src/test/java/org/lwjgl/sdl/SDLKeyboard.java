package org.lwjgl.sdl;

import java.nio.ByteBuffer;

/** Stands in for LWJGL's SDL keyboard calls: the focused window and the keys held. */
public class SDLKeyboard {
    public static long focus;
    public static final ByteBuffer keys = ByteBuffer.allocate(512);

    public static long SDL_GetKeyboardFocus() {
        return focus;
    }

    public static ByteBuffer SDL_GetKeyboardState() {
        return keys;
    }
}
