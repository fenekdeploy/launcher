package launcher.entry;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.List;

/**
 * Starts the game with the main class and arguments the launcher writes to standard input,
 * so the access token never shows in the process's command line (other users of the computer
 * can read that). The input is UTF-8: the main class, then each argument, each one ended by a
 * NUL byte. The launcher puts this class on the boot class path, so it stays out of
 * {@code java.class.path}, which mod loaders read.
 *
 * <p>Compiled for Java 8 by {@code scripts/build-launch-entry.sh}; the launcher carries the
 * class file it makes.
 */
public final class Main {
    /** More than any real launch needs. */
    private static final int MAX_BYTES = 4 * 1024 * 1024;

    private Main() {}

    public static void main(String[] ignored) throws Throwable {
        List<String> parts = read(System.in);
        if (parts.isEmpty()) {
            throw new IllegalStateException("The launcher gave no main class.");
        }
        String[] args = parts.subList(1, parts.size()).toArray(new String[0]);
        Class<?> target = Class.forName(parts.get(0), false, ClassLoader.getSystemClassLoader());
        Method main = target.getMethod("main", String[].class);
        try {
            main.invoke(null, (Object) args);
        } catch (InvocationTargetException e) {
            throw e.getCause();
        }
    }

    static List<String> read(InputStream in) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        byte[] chunk = new byte[8192];
        for (int n; (n = in.read(chunk)) != -1; ) {
            bytes.write(chunk, 0, n);
            if (bytes.size() > MAX_BYTES) {
                throw new IllegalStateException("The launch input is too large.");
            }
        }
        String all = new String(bytes.toByteArray(), StandardCharsets.UTF_8);
        List<String> parts = new ArrayList<String>();
        int start = 0;
        for (int i = 0; i < all.length(); i++) {
            if (all.charAt(i) == '\0') {
                parts.add(all.substring(start, i));
                start = i + 1;
            }
        }
        if (start != all.length()) {
            throw new IllegalStateException("The launch input was cut short.");
        }
        return parts;
    }
}
