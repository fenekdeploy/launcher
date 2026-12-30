package org.lwjgl.opengl;

import java.nio.ByteBuffer;

/** A stand-in of LWJGL 2's class: the same calls, which say the thread they run on. */
final class MacOSXContextImplementation {
    void update(ByteBuffer context) {
        nUpdate(context);
    }

    void releaseDrawable(ByteBuffer context) throws Exception {
        clearDrawable(context);
    }

    void makeCurrent(ByteBuffer peer, ByteBuffer context) throws Exception {
        setView(peer, context);
        nMakeCurrent(context);
    }

    void destroy(ByteBuffer context) throws Exception {
        nDestroy(context);
    }

    private static void nUpdate(ByteBuffer context) {
        said("update", context);
    }

    private static void clearDrawable(ByteBuffer context) throws Exception {
        said("clear", context);
        throw new Exception("refused by the driver");
    }

    private static void setView(ByteBuffer peer, ByteBuffer context) throws Exception {
        said("view " + peer.get(0), context);
    }

    private static void nMakeCurrent(ByteBuffer context) {
        said("current", context);
    }

    private static void nDestroy(ByteBuffer context) {
        said("destroy", context);
    }

    private static void said(String call, ByteBuffer context) {
        System.out.println(call + " " + context.get(0) + ": " + Thread.currentThread().getName());
    }
}
