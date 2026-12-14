package hidden;

/** The bytes of a hidden class that reaches a method by name through java.beans.EventHandler. */
public class Handler {
    public static void run() throws Exception {
        Runnable r = java.beans.EventHandler.create(Runnable.class, new StringBuilder(), "reverse");
        r.run();
        System.out.println("hidden handler ran");
    }
}
