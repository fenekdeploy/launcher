package com.mojang.renderpearl.util.dx.dxgi;

/** A stand-in for the game's DXGI swap chain (26.4+): an instance call that shows a frame. */
public class DXGISwapchain3 {
    public int shown;

    public int present(int sync, int flags) {
        shown++;
        // DXGI_STATUS_OCCLUDED for a window that cannot be seen, else S_OK.
        return (flags & 0x200) != 0 ? 0x087A0001 : 0;
    }
}
