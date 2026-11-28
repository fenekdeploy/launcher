package org.lwjgl.vulkan;

/**
 * Stands in for LWJGL 3.4's KHRSwapchain in the tests: the public call goes through the
 * unchecked one, as in LWJGL, and the body has branches and a result.
 */
public class KHRSwapchain {
    public static final int VK_SUCCESS = 0;
    public static final int VK_SUBOPTIMAL_KHR = 1000001003;
    public static int shown;
    static final boolean CHECKS;

    static {
        CHECKS = Boolean.parseBoolean("true");
    }

    public static int nvkQueuePresentKHR(VkQueue queue, long pPresentInfo) {
        if (CHECKS && pPresentInfo == 0) {
            throw new NullPointerException("no present info");
        }
        shown += 1;
        return pPresentInfo % 2 == 0 ? VK_SUCCESS : VK_SUBOPTIMAL_KHR;
    }

    public static int vkQueuePresentKHR(VkQueue queue, long pPresentInfo) {
        return nvkQueuePresentKHR(queue, pPresentInfo);
    }
}
