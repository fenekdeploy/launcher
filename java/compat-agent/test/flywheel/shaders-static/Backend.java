package com.jozufozu.flywheel.backend;

/** A stand-in of the class of early 2021, inside Create itself, whose methods are static. */
public class Backend {
    private static boolean instancedArrays = true;
    private static boolean openGl20 = true;

    public static boolean canUseInstancing() {
        return openGl20 && instancedArrays;
    }

    public static boolean canUseInstancing(Object world) {
        return canUseInstancing() && world != null;
    }

    public static boolean canUseVBOs() {
        return openGl20 && gl20();
    }

    public static boolean gl20() {
        return openGl20;
    }

    public static void main(String[] args) {
        System.out.println("gl20 " + gl20() + ", buffers " + canUseVBOs()
                + ", instancing " + canUseInstancing(""));
    }
}
