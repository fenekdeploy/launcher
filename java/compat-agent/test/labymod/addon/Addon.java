package addon;

/**
 * An addon under LabyMod's folder: it loads a native library, starts a program and opens
 * a library through JNA as LabyMod's media player does, then does the same from an old
 * class file and from a hidden class.
 */
public class Addon {
    public static void run() throws Exception {
        System.out.println("addon ran");
        String library = System.getProperty("test.native");
        try {
            System.load(library);
            System.out.println("native loaded");
        } catch (Throwable e) {
            System.out.println("native not loaded");
        }
        try {
            new ProcessBuilder("true").start().waitFor();
            System.out.println("program started");
        } catch (java.io.IOException e) {
            System.out.println("program not started");
        }
        String name = System.getProperty("test.libname");
        if (name != null) {
            // The JVM searches the library path it started with, whatever the property says now.
            System.setProperty("java.library.path", System.getProperty("test.libpath"));
            try {
                System.loadLibrary(name);
                System.out.println("library by name loaded");
            } catch (Throwable e) {
                System.out.println("library by name not loaded");
            }
        }
        // Code can change who the user is and where home is; the checks keep the start's.
        String user = System.getProperty("test.username");
        if (user != null) {
            System.setProperty("user.name", user);
            System.setProperty("user.home", "");
        }
        media.Player.run();
        old.Old.run();
        hidden.Maker.run();
        twin.Twin.run();
    }
}
