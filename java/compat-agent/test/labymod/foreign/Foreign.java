package org.lwjgl.system.ffm;

import java.lang.foreign.Arena;
import java.lang.foreign.Linker;
import java.lang.foreign.SymbolLookup;

/**
 * Reaches native functions by address, as LWJGL does from Java 25 on: its own jar may, an
 * addon with a class of the same name may not.
 */
public class Foreign {
    public static void run() {
        try {
            Linker.nativeLinker();
            System.out.println("linker made");
        } catch (UnsupportedOperationException e) {
            System.out.println("linker refused");
        }
        try {
            SymbolLookup.libraryLookup("no-such-library", Arena.global());
            System.out.println("lookup made");
        } catch (IllegalArgumentException e) {
            System.out.println("lookup tried");
        } catch (UnsupportedOperationException e) {
            System.out.println("lookup refused");
        }
    }
}
