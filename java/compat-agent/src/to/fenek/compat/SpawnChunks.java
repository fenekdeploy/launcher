package to.fenek.compat;

import java.io.ByteArrayInputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.nio.charset.StandardCharsets;
import java.security.ProtectionDomain;

/**
 * A new world's spawn chunks on a weak phone: the game's own default of its rule
 * {@code spawnChunkRadius} (1.20.5 to 1.21.8) lowered from 2 to the option's radius. Games
 * before the rule have the radius in their code, for every world: {@link SpawnLand} lowers
 * it there.
 *
 * <p>The game makes and keeps ticking the land within that radius of the world's spawn,
 * and a new world waits for all of it before the player comes in: on the lab's weak
 * phones a new world opened 11 to 18 seconds sooner at 0. The default reaches only new
 * worlds: a world keeps every rule's value in its {@code level.dat}, and the player can
 * still set the rule on the new world screen or with {@code /gamerule}.
 *
 * <p>The rule is registered in the rules class's static initializer, the same in every
 * release that has it and under every loader, since names are not changed in strings:
 * {@code ldc "spawnChunkRadius"; getstatic <category>; iconst_2; iconst_0; bipush 32}
 * (default, lowest, highest). Only a class that holds that exact sequence once has its
 * {@code iconst_2} changed, to an instruction of the same length, so nothing else in the
 * class moves; anything else is left as it was. {@link #KEEP_RULE} leaves the rule alone:
 * the launcher asks for it while an older world without the rule would take the lowered
 * default. It prints fixed words only.
 */
final class SpawnChunks implements ClassFileTransformer {
    static final String OPTION = "spawn=";
    /** What the lab reads in the game's output. */
    static final String TAKEN = "[launcher-compat] spawn chunks: ";

    static final String FAILED = "[launcher-compat] spawn chunks not changed: ";

    static final String RULE = "spawnChunkRadius";

    /** After the radius: only a game before the rule prepares less. */
    static final String KEEP_RULE = ",keep-rule";

    private static final byte[] RULE_BYTES = RULE.getBytes(StandardCharsets.US_ASCII);

    private static final int ICONST_0 = 0x03;
    private static final int ICONST_2 = 0x05;
    private static final int LDC = 0x12;
    private static final int LDC_W = 0x13;
    private static final int GETSTATIC = 0xb2;
    private static final int BIPUSH = 0x10;

    private final int radius;
    private final boolean keepRule;
    /** A game before the rule: its server's class was lowered, its world's was; either first. */
    private volatile boolean server;
    private volatile boolean world;
    private volatile boolean done;

    private SpawnChunks(int radius, boolean keepRule) {
        this.radius = radius;
        this.keepRule = keepRule;
    }

    static void install(String option, Instrumentation inst) {
        boolean keepRule = option.endsWith(KEEP_RULE);
        String radius =
                keepRule ? option.substring(0, option.length() - KEEP_RULE.length()) : option;
        if (!"0".equals(radius) && !"1".equals(radius)) {
            System.out.println(FAILED + "radius");
            return;
        }
        inst.addTransformer(new SpawnChunks(radius.charAt(0) - '0', keepRule));
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (done || redefined != null || bytes == null) {
            return null;
        }
        try {
            if (SpawnLand.SERVER.equals(name)) {
                SpawnLand.Server lowered = SpawnLand.server(bytes, radius);
                if (lowered == null) {
                    return null;
                }
                server = true;
                done = world || !lowered.ticket;
                System.out.println(TAKEN + lowered.radius);
                return lowered.bytes;
            }
            byte[] tickets =
                    world || !SpawnLand.ofTheGame(name) ? null : SpawnLand.world(bytes, radius);
            if (tickets != null) {
                world = true;
                done = server;
                System.out.println(TAKEN + radius + " in the world");
                return tickets;
            }
            if (keepRule || !holds(bytes, RULE_BYTES)) {
                return null;
            }
            byte[] out = lowered(bytes, radius);
            if (out != null) {
                done = true;
                System.out.println(TAKEN + radius);
            }
            return out;
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread class");
            return null;
        }
    }

    /**
     * The class with the rule's default changed to {@code radius}, or {@code null} when
     * its registration is not there exactly once.
     */
    static byte[] lowered(byte[] bytes, int radius) throws IOException {
        int string = stringConstant(bytes);
        if (string <= 0) {
            return null;
        }
        int at = -1;
        for (int i = 0; i + 10 <= bytes.length; i++) {
            int next;
            if (u(bytes, i) == LDC_W && string == ((u(bytes, i + 1) << 8) | u(bytes, i + 2))) {
                next = i + 3;
            } else if (string < 256 && u(bytes, i) == LDC && u(bytes, i + 1) == string) {
                next = i + 2;
            } else {
                continue;
            }
            if (next + 7 <= bytes.length
                    && u(bytes, next) == GETSTATIC
                    && u(bytes, next + 3) == ICONST_2
                    && u(bytes, next + 4) == ICONST_0
                    && u(bytes, next + 5) == BIPUSH
                    && u(bytes, next + 6) == 32) {
                if (at >= 0) {
                    return null;
                }
                at = next + 3;
            }
        }
        if (at < 0) {
            return null;
        }
        byte[] out = bytes.clone();
        out[at] = (byte) (ICONST_0 + radius);
        return out;
    }

    /** The pool index of the String constant of {@link #RULE}, or 0. */
    private static int stringConstant(byte[] bytes) throws IOException {
        DataInputStream in = new DataInputStream(new ByteArrayInputStream(bytes));
        if (in.readInt() != 0xCAFEBABE) {
            return 0;
        }
        in.readUnsignedShort();
        in.readUnsignedShort();
        int count = in.readUnsignedShort();
        int[] strings = new int[count];
        int utf8 = 0;
        for (int i = 1; i < count; i++) {
            int tag = in.readUnsignedByte();
            switch (tag) {
                case 1:
                    if (RULE.equals(in.readUTF())) {
                        utf8 = i;
                    }
                    break;
                case 8:
                    strings[i] = in.readUnsignedShort();
                    break;
                case 7: case 16: case 19: case 20:
                    in.readUnsignedShort();
                    break;
                case 15:
                    in.readUnsignedByte();
                    in.readUnsignedShort();
                    break;
                case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18:
                    in.readInt();
                    break;
                case 5: case 6:
                    in.readLong();
                    i++;
                    break;
                default:
                    return 0;
            }
        }
        if (utf8 == 0) {
            return 0;
        }
        for (int i = 1; i < count; i++) {
            if (strings[i] == utf8) {
                return i;
            }
        }
        return 0;
    }

    private static int u(byte[] b, int at) {
        return b[at] & 0xff;
    }

    static boolean holds(byte[] bytes, byte[] what) {
        outer:
        for (int i = 0; i + what.length <= bytes.length; i++) {
            for (int j = 0; j < what.length; j++) {
                if (bytes[i + j] != what[j]) {
                    continue outer;
                }
            }
            return true;
        }
        return false;
    }
}
