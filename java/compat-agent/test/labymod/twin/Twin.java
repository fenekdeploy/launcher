package twin;

import java.util.function.Consumer;

/**
 * Loads a native library twice: through a method reference ({@code System::load}, a method
 * handle with no call of its own), and with a call the test moves to a second copy of the
 * same method reference.
 */
public class Twin {
    public static void run() {
        Consumer<String> load = System::load;
        try {
            load.accept(System.getProperty("test.native"));
            System.out.println("referenced native loaded");
        } catch (Throwable e) {
            System.out.println(guarded(e) ? "referenced native refused" : "referenced native failed");
        }
        try {
            System.load(System.getProperty("test.native"));
            System.out.println("twin native loaded");
        } catch (Throwable e) {
            System.out.println(guarded(e) ? "twin native refused" : "twin native failed");
        }
    }

    /** Whether the guard refused it, not the system (the file is no library at all). */
    private static boolean guarded(Throwable e) {
        for (Throwable t = e; t != null; t = t.getCause()) {
            if (String.valueOf(t.getMessage()).contains("not pinned by the launcher")) {
                return true;
            }
        }
        return false;
    }
}
