package com.sun.jna;

/** A stand-in for JNA's NativeLibrary: the guard bridges calls to it before they run. */
public class NativeLibrary {
    public static void addSearchPath(String libraryName, String path) {
        System.out.println("search path added");
    }

    public static NativeLibrary getInstance(String libraryName) {
        // JNA's last way: a library it unpacks from the class path, and opens itself.
        java.io.File unpacked = Native.extractFromResourcePath(libraryName, null);
        System.out.println(unpacked == null ? "library opened" : "unpacked library opened");
        return new NativeLibrary();
    }
}
