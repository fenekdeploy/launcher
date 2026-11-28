package org.lwjgl.glfw;

import static org.lwjgl.system.MemoryUtil.memGetAddress;
import static org.lwjgl.system.MemoryUtil.memGetInt;

import org.lwjgl.system.Pointer;

/** Stands in for LWJGL 3.3's size callback: libffi hands it an array of argument addresses. */
public interface GLFWFramebufferSizeCallbackI {
    default void callback(long ret, long args) {
        invoke(
                memGetAddress(memGetAddress(args)),
                memGetInt(memGetAddress(args + Pointer.POINTER_SIZE)),
                memGetInt(memGetAddress(args + 2L * Pointer.POINTER_SIZE)));
    }

    void invoke(long window, int width, int height);
}
