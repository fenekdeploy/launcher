package addon;

/** An addon under LabyMod's folder: it loads a native library and starts a program. */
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
    }
}
