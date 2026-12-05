package old;

/**
 * A class the test rewrites to an old class file version (Java 1.4), which has no class
 * constants: its native load must go through the guard too.
 */
public class Old {
    public static void run() {
        try {
            System.load(System.getProperty("test.oldnative"));
            System.out.println("old native loaded");
        } catch (Throwable e) {
            System.out.println("old native not loaded");
        }
    }
}
