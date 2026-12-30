package org.lwjgl.opengl;

import java.nio.ByteBuffer;

/** A stand-in of LWJGL 2's window. */
final class MacOSXDisplay {
    private final String name = "window";

    void setResizable(boolean resizable, ByteBuffer window) {
        nSetResizable(window, resizable);
    }

    private void nSetResizable(ByteBuffer window, boolean resizable) {
        System.out.println(name + " " + window.get(0) + " resizable " + resizable + ": "
                + Thread.currentThread().getName());
    }
}
