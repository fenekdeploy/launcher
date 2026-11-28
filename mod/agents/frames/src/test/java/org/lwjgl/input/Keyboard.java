package org.lwjgl.input;

/** Stands in for LWJGL 2's Keyboard: the one key held, or 0. */
public class Keyboard {
    public static int held;

    public static boolean isKeyDown(int key) {
        return key == held;
    }
}
