package hidden;

/** The bytes of a hidden class that reaches a method by name. */
public class Finder {
    public static void run() throws Exception {
        Class.forName("java.lang.System").getMethod("lineSeparator").invoke(null);
        System.out.println("hidden reflection ran");
    }
}
