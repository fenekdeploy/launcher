package made;

import java.nio.file.Files;
import java.nio.file.Paths;

/** A pinned addon's own loader that makes a class at run time, with no source to check. */
public final class Maker extends ClassLoader {
    private Maker() {
        super(Maker.class.getClassLoader());
    }

    public static void run() throws Exception {
        byte[] bytes = Files.readAllBytes(Paths.get(System.getProperty("test.made")));
        // Named, and with the null name defineClass takes for an ordinary class.
        for (String name : new String[] {"made.Starter", null}) {
            new Maker().defineClass(name, bytes, 0, bytes.length).getMethod("run").invoke(null);
        }
    }
}
