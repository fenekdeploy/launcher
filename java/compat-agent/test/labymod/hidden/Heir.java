package hidden;

/**
 * The bytes of a hidden class that names itself in a call it inherits: the JVM finds
 * {@code Beans.instantiate} for it.
 */
public class Heir extends java.beans.Beans {
    public static void run() throws Exception {
        Heir.instantiate(null, "java.util.ArrayList");
        System.out.println("hidden heir ran");
    }
}
