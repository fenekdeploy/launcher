package hidden;

/** The bytes of a hidden class that reads a field by name. */
public class Fielder {
    public static void run() throws Exception {
        System.class.getField("out").get(null);
        System.out.println("hidden field ran");
    }
}
