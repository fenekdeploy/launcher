package com.sun.jna;

/** A stand-in for JNA's NativeLibrary: the guard bridges calls to it before they run. */
public class NativeLibrary {
    public static void addSearchPath(String libraryName, String path) {
        System.out.println("search path added");
    }

    public static NativeLibrary getInstance(String libraryName) {
        System.out.println("library opened");
        return new NativeLibrary();
    }
}
