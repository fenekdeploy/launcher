package com.sun.jna;

import java.io.File;

/** A stand-in for JNA's Native: it finds the library of the test on the class path. */
public final class Native {
    private Native() {}

    public static File extractFromResourcePath(String name, ClassLoader loader) {
        return "unpacked".equals(name) ? new File(System.getProperty("test.native")) : null;
    }
}
