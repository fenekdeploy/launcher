package org.lwjgl.glfw;

import java.io.File;
import java.io.FileInputStream;
import java.util.ArrayList;
import java.util.List;

/** A stand-in of GLFW's class: its {@code glfwInit} opens a file and says its number. */
public final class GLFW {
    public static boolean glfwInit() throws Exception {
        try (FileInputStream file = new FileInputStream("/dev/zero")) {
            int number = -1;
            String[] names = new File("/proc/self/fd").list();
            for (String n : names == null ? new String[0] : names) {
                if ("/dev/zero".equals(new File("/proc/self/fd/" + n).getCanonicalPath())) {
                    number = Integer.parseInt(n);
                }
            }
            System.out.println(number < 0 ? "number unknown" : number < 100 ? "number low" : "number high");
            return true;
        }
    }

    /** Opens as many files as a large pack, then the window. */
    public static void main(String[] args) throws Exception {
        List<FileInputStream> mods = new ArrayList<>();
        for (int i = 0; i < 300; i++) {
            mods.add(new FileInputStream("/dev/null"));
        }
        System.out.println("init " + glfwInit() + ", again " + glfwInit() + ", mods " + mods.size());
    }
}
