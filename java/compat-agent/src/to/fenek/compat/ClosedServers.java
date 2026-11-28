package to.fenek.compat;

import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.File;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/**
 * The game's list of closed servers: the launcher's list in place of Mojang's.
 *
 * <p>From 1.7.2 the game checks every server it connects to against a list of SHA-1s it
 * reads once from {@code https://sessionserver.mojang.com/blockedservers}. The address is
 * a constant in one of two classes of Mojang's libraries, the same in every release:
 * {@code com.mojang.patchy.BlockedServers} (its netty 1.8.8 and patchy 1.3.9, 1.7.2 to
 * 1.16.5) and {@code com.mojang.patchy.MojangBlockListSupplier} (patchy 2.x, 1.17 on). Both
 * open it with {@code new URL(..).openConnection().getInputStream()} and read one hash a
 * line. This transformer changes that one constant into the {@code file:} address of the
 * run's list the launcher wrote, so the game reads ours and asks Mojang for nothing.
 *
 * <p>Only those two classes are touched, and only when the constant is there exactly
 * once; anything else is left as it was. It prints fixed words only, never a path.
 */
final class ClosedServers implements ClassFileTransformer {
    static final String OPTION = "servers=";
    /** What the launcher and Game test read in the game's output. */
    static final String TAKEN = "[launcher-compat] closed servers: ours";

    static final String FAILED = "[launcher-compat] closed servers not taken: ";

    static final String MOJANG = "https://sessionserver.mojang.com/blockedservers";

    private static final String[] CLASSES = {
        "com/mojang/patchy/BlockedServers", "com/mojang/patchy/MojangBlockListSupplier"
    };

    private final String address;

    private ClosedServers(String address) {
        this.address = address;
    }

    static void install(String path, Instrumentation inst) {
        File file = new File(path);
        if (path.isEmpty() || !file.isAbsolute() || !file.isFile() || file.length() > 4L << 20) {
            System.out.println(FAILED + "no list");
            return;
        }
        inst.addTransformer(new ClosedServers(file.toURI().toASCIIString()));
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (name == null || redefined != null || !wanted(name)) {
            return null;
        }
        try {
            // From 1.17 BlockedServers holds no address: only the class that does says so.
            byte[] out = replace(bytes, MOJANG, address);
            if (out != null) {
                System.out.println(TAKEN);
            }
            return out;
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread class");
            return null;
        }
    }

    private static boolean wanted(String name) {
        for (String c : CLASSES) {
            if (c.equals(name)) {
                return true;
            }
        }
        return false;
    }

    /**
     * The class with the one UTF-8 constant {@code from} changed to {@code to}, or
     * {@code null} when it is not there exactly once. Only the constant pool is read; the
     * rest is copied as it is, since nothing else points into the pool by offset.
     */
    static byte[] replace(byte[] bytes, String from, String to) throws IOException {
        DataInputStream in = new DataInputStream(new java.io.ByteArrayInputStream(bytes));
        ByteArrayOutputStream buffer = new ByteArrayOutputStream(bytes.length + to.length());
        DataOutputStream out = new DataOutputStream(buffer);
        if (in.readInt() != 0xCAFEBABE) {
            return null;
        }
        out.writeInt(0xCAFEBABE);
        out.writeShort(in.readUnsignedShort());
        out.writeShort(in.readUnsignedShort());
        int count = in.readUnsignedShort();
        out.writeShort(count);
        int found = 0;
        for (int i = 1; i < count; i++) {
            int tag = in.readUnsignedByte();
            out.writeByte(tag);
            switch (tag) {
                case 1: {
                    String text = in.readUTF();
                    if (text.equals(from)) {
                        found++;
                        text = to;
                    }
                    out.writeUTF(text);
                    break;
                }
                case 7: case 8: case 16: case 19: case 20:
                    out.writeShort(in.readUnsignedShort());
                    break;
                case 15:
                    out.writeByte(in.readUnsignedByte());
                    out.writeShort(in.readUnsignedShort());
                    break;
                case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18:
                    out.writeInt(in.readInt());
                    break;
                case 5: case 6:
                    out.writeLong(in.readLong());
                    i++;
                    break;
                default:
                    return null;
            }
        }
        if (found != 1) {
            return null;
        }
        byte[] rest = new byte[in.available()];
        in.readFully(rest);
        out.write(rest);
        out.flush();
        return buffer.toByteArray();
    }
}
