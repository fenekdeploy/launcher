package to.fenek.legacy;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.lang.reflect.Method;
import java.net.URL;
import java.security.CodeSigner;
import java.security.CodeSource;
import java.security.ProtectionDomain;

import net.minecraft.launchwrapper.LaunchClassLoader;

/**
 * Gives Risugami's ModLoader the jar it came from as its code source.
 *
 * <p>ModLoader finds its own jar, and the mods inside it, with
 * {@code new File(ModLoader.class.getProtectionDomain().getCodeSource().getLocation().toURI())}.
 * Launchwrapper defines each class with the address of the class itself
 * ({@code jar:file:/...!/ModLoader.class}), which is no file, so every ModLoader
 * before 1.6 stops there ("URI is not hierarchical") and the game never opens. This
 * defines ModLoader's class in launchwrapper's loader, from the same bytes, with the
 * jar's own address, before the game asks for it. Without ModLoader, or with anything
 * unexpected, launchwrapper's behaviour stays.
 */
final class ModLoaderSource {
    private static final String NAME = "ModLoader";
    /** ModLoader's class is under 64 KiB; anything far larger is not it. */
    private static final int MAX_BYTES = 1 << 20;

    private ModLoaderSource() {
    }

    static void define(LaunchClassLoader classLoader) {
        URL found = classLoader.findResource(NAME + ".class");
        if (found == null || !"jar".equals(found.getProtocol())) {
            return;
        }
        try {
            String spec = found.getFile();
            int end = spec.indexOf("!/");
            if (end < 0) {
                return;
            }
            URL jar = new URL(spec.substring(0, end));
            if (!"file".equals(jar.getProtocol())) {
                return;
            }
            byte[] bytes = read(found);
            if (bytes == null) {
                return;
            }
            Method define = ClassLoader.class.getDeclaredMethod("defineClass", String.class, byte[].class,
                    int.class, int.class, ProtectionDomain.class);
            define.setAccessible(true);
            ProtectionDomain domain = new ProtectionDomain(new CodeSource(jar, (CodeSigner[]) null), null,
                    classLoader, null);
            define.invoke(classLoader, NAME, bytes, 0, bytes.length, domain);
            System.out.println("Launcher: ModLoader given its jar");
        } catch (Exception | LinkageError e) {
            System.out.println("Launcher: ModLoader not given its jar: " + e.getClass().getName());
        }
    }

    private static byte[] read(URL url) throws java.io.IOException {
        InputStream in = url.openStream();
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
                if (out.size() > MAX_BYTES) {
                    return null;
                }
            }
            return out.toByteArray();
        } finally {
            in.close();
        }
    }
}
