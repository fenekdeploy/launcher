package net.minecraft.launchwrapper;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;

/** Stand-in of the old game's class loader: gives a class's bytes, and makes the class. */
public class LaunchClassLoader extends ClassLoader {
    public LaunchClassLoader(ClassLoader parent) {
        super(parent);
    }

    public byte[] getClassBytes(String name) throws IOException {
        try (InputStream in = getResourceAsStream(name.replace('.', '/') + ".class")) {
            if (in == null) {
                return null;
            }
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] part = new byte[4096];
            for (int n = in.read(part); n > 0; n = in.read(part)) {
                out.write(part, 0, n);
            }
            return out.toByteArray();
        }
    }

    public Class<?> made(byte[] bytes) {
        return defineClass(null, bytes, 0, bytes.length);
    }
}
