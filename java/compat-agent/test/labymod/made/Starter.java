package made;

/** Starts a program from a class made at run time. */
public final class Starter {
    public static void run() throws Exception {
        try {
            new ProcessBuilder("true").start().waitFor();
            System.out.println("made program started");
        } catch (java.io.IOException e) {
            System.out.println("made program not started");
        }
    }
}
