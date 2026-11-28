package org.lwjgl.vulkan;

/** Stands in for LWJGL's VkQueue in the tests. */
public class VkQueue {
    public final long address;

    public VkQueue(long address) {
        this.address = address;
    }
}
