package com.jozufozu.flywheel.backend;

/** A stand-in of a version that asks only one of the two questions. */
public class Backend {
    public static boolean gl20() {
        return Runtime.getRuntime().availableProcessors() > 0;
    }

    public static void main(String[] args) {
        System.out.println("gl20 " + gl20());
    }
}
