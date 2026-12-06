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
        media.Player.run();
        old.Old.run();
        hidden.Maker.run();
        twin.Twin.run();
    }
}
