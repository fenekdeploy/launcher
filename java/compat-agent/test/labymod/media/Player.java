package media;

import com.sun.jna.NativeLibrary;

/**
 * A pinned addon in the shape of LabyMod's media player: it adds the folder it downloaded
 * LibVLC to as JNA's search path, then opens the library by its plain name. A refusal
 * comes out of the bridge wrapped, as from any check of the guard.
 */
public class Player {
    public static void run() {
        try {
            NativeLibrary.addSearchPath("vlc", System.getProperty("test.folder"));
        } catch (Throwable e) {
            System.out.println("search path refused");
        }
        try {
            // A plain folder name is a folder under the working one.
            NativeLibrary.addSearchPath("vlc", "vlc");
        } catch (Throwable e) {
            System.out.println("relative search path refused");
        }
        try {
            NativeLibrary.getInstance(System.getProperty("test.jna", "vlc"));
        } catch (Throwable e) {
            System.out.println("library refused");
        }
        try {
            NativeLibrary.getInstance("unpacked");
        } catch (Throwable e) {
            System.out.println("unpacked " + e.getClass().getSimpleName());
        }
    }
}
