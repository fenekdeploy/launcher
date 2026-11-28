package org.lwjgl.opengl;

/** Stands in for LWJGL 2's Display: no static initializer, update() calls update(true). */
public class Display {
    public static int shown;

    public static void update() {
        update(true);
    }

    public static void update(boolean processMessages) {
        synchronized (Display.class) {
            if (processMessages) {
                shown++;
            }
        }
    }

    public static boolean active = true;

    public static boolean isActive() {
        return active;
    }
}
