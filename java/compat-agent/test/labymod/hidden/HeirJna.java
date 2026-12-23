package hidden;

/** The bytes of a hidden class that opens a library through JNA under its own name. */
public class HeirJna extends com.sun.jna.NativeLibrary {
    public static void run() {
        HeirJna.getInstance("vlc");
        System.out.println("hidden library heir ran");
    }
}
