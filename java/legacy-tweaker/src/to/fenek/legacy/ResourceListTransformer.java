package to.fenek.legacy;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;

import net.minecraft.launchwrapper.IClassTransformer;

/**
 * Points the old resource addresses of the games before 1.6 at the files on disk
 * ({@link ResourceList}): a string constant that is exactly one of them is
 * replaced in the class's constant pool, and nothing else in the class changes.
 * Launchwrapper makes it from its class name, in its own class loader, so the addresses
 * come as system properties.
 */
public final class ResourceListTransformer implements IClassTransformer {
    /** Classic to Alpha 1.1.2: a list of {@code name,size,date} lines. */
    static final String OLD_LIST = "http://www.minecraft.net/resources/";
    /** Alpha 1.1.2_01 to 1.5.2: Amazon S3's listing. */
    static final String S3_LIST = "http://s3.amazonaws.com/MinecraftResources/";
    private static final byte[] OLD_BYTES = OLD_LIST.getBytes(StandardCharsets.US_ASCII);
    private static final byte[] S3_BYTES = S3_LIST.getBytes(StandardCharsets.US_ASCII);

    private final String list = System.getProperty(ResourceList.LIST_PROPERTY);
    private final String missing = System.getProperty(ResourceList.MISSING_PROPERTY);

    @Override
    public byte[] transform(String name, String transformedName, byte[] basicClass) {
        if (basicClass == null || list == null || missing == null) {
            return basicClass;
        }
        boolean old = contains(basicClass, OLD_BYTES);
        boolean s3 = contains(basicClass, S3_BYTES);
        if (!old && !s3) {
            return basicClass;
        }
        try {
            byte[] changed = replace(basicClass, list, missing);
            if (changed != basicClass) {
                System.out.println("Launcher: the game takes its sounds from the game folder");
            }
            return changed;
        } catch (IOException | RuntimeException e) {
            System.out.println("Launcher: resource address left: " + e.getClass().getName());
            return basicClass;
        }
    }

    /**
     * The class with each UTF-8 constant equal to {@link #OLD_LIST} set to {@code list}
     * and each equal to {@link #S3_LIST} set to {@code missing}; the same array when it
     * has none. A class file it cannot read throws.
     */
    static byte[] replace(byte[] bytes, String list, String missing) throws IOException {
        Reader in = new Reader(bytes);
        if (in.u4() != 0xCAFEBABEL) {
            throw new IOException("not a class");
        }
        in.skip(4);
        int count = in.u2();
        ByteArrayOutputStream buffer = new ByteArrayOutputStream(bytes.length + 256);
        DataOutputStream out = new DataOutputStream(buffer);
        out.write(bytes, 0, 10);
        boolean changed = false;
        for (int index = 1; index < count; index++) {
            int start = in.at;
            int tag = in.u1();
            switch (tag) {
                case 1: {
                    int length = in.u2();
                    String value = new String(bytes, in.at, length, StandardCharsets.ISO_8859_1);
                    in.skip(length);
                    String now = OLD_LIST.equals(value) ? list : S3_LIST.equals(value) ? missing : null;
                    if (now != null) {
                        out.writeByte(1);
                        out.writeUTF(now);
                        changed = true;
                        continue;
                    }
                    break;
                }
                case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18:
                    in.skip(4);
                    break;
                case 5: case 6:
                    in.skip(8);
                    index++;
                    break;
                case 7: case 8: case 16: case 19: case 20:
                    in.skip(2);
                    break;
                case 15:
                    in.skip(3);
                    break;
                default:
                    throw new IOException("unknown constant " + tag);
            }
            out.write(bytes, start, in.at - start);
        }
        if (!changed) {
            return bytes;
        }
        out.write(bytes, in.at, bytes.length - in.at);
        out.flush();
        return buffer.toByteArray();
    }

    static boolean contains(byte[] bytes, byte[] part) {
        outer:
        for (int i = 0; i + part.length <= bytes.length; i++) {
            for (int j = 0; j < part.length; j++) {
                if (bytes[i + j] != part[j]) {
                    continue outer;
                }
            }
            return true;
        }
        return false;
    }

    /** Reads a class file's big-endian numbers; past its end throws. */
    private static final class Reader {
        private final byte[] bytes;
        int at;

        Reader(byte[] bytes) {
            this.bytes = bytes;
        }

        int u1() throws IOException {
            if (at >= bytes.length) {
                throw new IOException("short class");
            }
            return bytes[at++] & 0xff;
        }

        int u2() throws IOException {
            return (u1() << 8) | u1();
        }

        long u4() throws IOException {
            return ((long) u2() << 16) | u2();
        }

        void skip(int n) throws IOException {
            if (n < 0 || at + n > bytes.length) {
                throw new IOException("short class");
            }
            at += n;
        }
    }
}
