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
            System.out.println("native error " + e.getClass().getSimpleName());
        }
        // A library of Java's own, as JNA asks for jawt.
        try {
            System.loadLibrary("prefs");
            System.out.println("java library loaded");
        } catch (Throwable e) {
            System.out.println("java library not loaded: " + e);
        }
        try {
            System.loadLibrary("nothing_of_java");
        } catch (Throwable e) {
            System.out.println("unknown library " + e.getClass().getSimpleName());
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
        try {
            media.Heir.run();
        } catch (Throwable e) {
            System.out.println("library heir refused");
        }
        String foreign = System.getProperty("test.foreign");
        if (foreign != null) {
            new java.net.URLClassLoader(new java.net.URL[] {new java.io.File(foreign).toURI().toURL()}, null)
                    .loadClass("org.lwjgl.system.ffm.Foreign").getMethod("run").invoke(null);
        }
        old.Old.run();
        hidden.Maker.run();
        twin.Twin.run();
        made.Maker.run();
        made.Caller.run();
    }
}
