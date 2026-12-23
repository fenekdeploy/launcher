package media;

/** Opens a library through JNA under its own name: the JVM finds the inherited method. */
public class Heir extends com.sun.jna.NativeLibrary {
    public static void run() {
        Heir.getInstance("vlc");
        System.out.println("library heir ran");
    }
}
