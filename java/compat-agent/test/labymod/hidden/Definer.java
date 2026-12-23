package hidden;

import java.lang.invoke.MethodHandles;
import java.nio.file.Files;
import java.nio.file.Paths;

/**
 * The bytes of a hidden class that makes a named class from bytes: that class would pass
 * for code of the jar its lookup belongs to, so the hidden class is refused.
 */
public class Definer {
    public static void run() throws Exception {
        byte[] bytes = Files.readAllBytes(Paths.get(System.getProperty("test.hiddenfinder")));
        MethodHandles.lookup().defineClass(bytes);
        System.out.println("hidden definer ran");
    }
}
