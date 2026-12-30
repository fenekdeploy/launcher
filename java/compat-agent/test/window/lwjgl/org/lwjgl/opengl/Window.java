package org.lwjgl.opengl;

import java.nio.ByteBuffer;

/** What the game's thread does with its window. */
public final class Window {
    public static void main(String[] args) throws Exception {
        Thread.currentThread().setName("game");
        ByteBuffer peer = ByteBuffer.wrap(new byte[] {1});
        ByteBuffer context = ByteBuffer.wrap(new byte[] {2});
        MacOSXContextImplementation calls = new MacOSXContextImplementation();
        calls.makeCurrent(peer, context);
        calls.update(context);
        // Frames of an unchanged window, then one of a new size.
        for (byte frame = 3; frame < 6; frame++) {
            calls.update(ByteBuffer.wrap(new byte[] {frame}));
        }
        Display.width = 900;
        calls.update(ByteBuffer.wrap(new byte[] {6}));
        try {
            calls.releaseDrawable(context);
        } catch (Exception e) {
            System.out.println("thrown: " + e.getMessage());
        }
        new MacOSXDisplay().setResizable(true, peer);
        calls.destroy(context);
    }
}
