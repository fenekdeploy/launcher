package hidden;

import java.lang.invoke.MethodHandles;
import java.nio.file.Files;
import java.nio.file.Paths;

/**
 * Makes a hidden class from a file, as code that downloads classes could: no transform sees
 * a hidden class, so the guard checks its bytes before it is made.
 */
public class Maker {
    public static void run() {
        for (String key : new String[] {"test.hidden", "test.hiddenfinder", "test.hiddenbean",
                "test.hiddenhandler", "test.hiddenhandlernew", "test.hiddenmbean",
                "test.hiddendefiner", "test.hiddenfielder", "test.hiddenvarer",
                "test.hiddenheir", "test.hiddenheirjna", "test.hiddenupdater"}) {
            String file = System.getProperty(key);
            if (file == null) {
                continue;
            }
            try {
                byte[] bytes = Files.readAllBytes(Paths.get(file));
                Class<?> made = MethodHandles.lookup().defineHiddenClass(bytes, true).lookupClass();
                made.getMethod("run").invoke(null);
                System.out.println("hidden class made");
            } catch (Throwable e) {
                System.out.println("hidden class refused");
            }
        }
    }
}
