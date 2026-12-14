package hidden;

/** The bytes of a hidden class that reaches a method by name through java.beans. */
public class Bean {
    public static void run() throws Exception {
        new java.beans.Expression(System.class, "lineSeparator", new Object[0]).getValue();
        System.out.println("hidden bean ran");
    }
}
