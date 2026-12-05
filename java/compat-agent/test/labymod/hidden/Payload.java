package hidden;

/** The bytes of a hidden class that starts a program. */
public class Payload {
    public static void run() throws Exception {
        new ProcessBuilder("true").start().waitFor();
        System.out.println("hidden program started");
    }
}
