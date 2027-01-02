package com.jozufozu.flywheel.backend;

/** A stand-in of Flywheel 0.2.5's class: what it answers about the game's OpenGL. */
public class Backend {
    private boolean instancedArrays = true;
    private boolean openGl20 = true;

    public boolean canUseInstancing() {
        return openGl20 && instancedArrays;
    }

    public boolean canUseInstancing(Object world) {
        return canUseInstancing() && world != null;
    }

    public boolean canUseVBOs() {
        return openGl20 && gl20();
    }

    public boolean gl20() {
        return openGl20;
    }

    public static void main(String[] args) {
        Backend b = new Backend();
        System.out.println("gl20 " + b.gl20() + ", buffers " + b.canUseVBOs()
                + ", instancing " + b.canUseInstancing(b));
    }
}
