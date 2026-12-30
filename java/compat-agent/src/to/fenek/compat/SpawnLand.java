package to.fenek.compat;

import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * The land a game before its rule {@code spawnChunkRadius} (1.4 to 1.20.4) prepares around
 * the world's spawn, made smaller by {@link SpawnChunks}: its size is fixed in the code of
 * the game's server class.
 *
 * <p>Two shapes are known, the same in every release that has them and under every loader:
 *
 * <ul>
 *   <li>1.14 to 1.20.4: a ticket of radius 11 at the spawn ({@code bipush 11; getstatic;
 *       invokevirtual (…, int, Object)void}) and a wait until exactly 441 chunks tick
 *       ({@code sipush 441; if_icmpeq}). The world's class sets the same ticket when its
 *       spawn moves, once to take the old one away and once to add the new one.
 *   <li>1.4 to 1.13.2: two loops from -192 to 192 blocks, of 625 chunks. Never fewer than
 *       {@link #LOOPS_LEAST}, whatever the option says.
 * </ul>
 *
 * <p>Instructions keep their length, so nothing else in the class moves. The wait ends at
 * the new count or past it: a mod that keeps other chunks ticking cannot hold it for ever.
 * A class in which any part is not there exactly as expected is left whole.
 */
final class SpawnLand {
    /** Its name is the same under every loader and in the game's own, renamed classes. */
    static final String SERVER = "net/minecraft/server/MinecraftServer";

    /**
     * Whether a class can be the game's own: in its package, or in none, as the game's
     * renamed classes are. A mod's or a library's class is never read as the world's.
     */
    static boolean ofTheGame(String name) {
        return name != null && (name.startsWith("net/minecraft/") || name.indexOf('/') < 0);
    }

    private static final int BIPUSH = 0x10;
    private static final int SIPUSH = 0x11;
    private static final int ISTORE = 0x36;
    private static final int ISTORE_0 = 0x3b;
    private static final int ISTORE_3 = 0x3e;
    private static final int IDIV = 0x6c;
    private static final int IF_ICMPEQ = 0x9f;
    private static final int IF_ICMPGE = 0xa2;
    private static final int IF_ICMPGT = 0xa3;
    private static final int GETSTATIC = 0xb2;
    private static final int INVOKEVIRTUAL = 0xb6;
    private static final int INVOKEINTERFACE = 0xb9;

    private static final int TICKET = 11;
    private static final int TICKING = 441;
    private static final int BLOCKS = 192;
    private static final int CHUNKS = 625;

    /**
     * These games put trees, lakes and the like into a chunk once its neighbours to the
     * south and east are made too, and a player's place is found without waiting for them.
     * With one chunk made, the player stood on bare land and the trees and lakes came
     * after: into the player, who suffocated, or in place of the ground. A player comes in
     * up to 10 blocks from a spawn that is anywhere in its chunk, which the features of the
     * chunks -2 to 1 around it reach: with 2 around it made, all of that land is finished.
     */
    static final int LOOPS_LEAST = 2;

    /** The server class with less land: its bytes, and whether the world's class follows. */
    static final class Server {
        final byte[] bytes;
        final boolean ticket;
        /** The chunks around the spawn it now makes. */
        final int radius;

        Server(byte[] bytes, boolean ticket, int radius) {
            this.bytes = bytes;
            this.ticket = ticket;
            this.radius = radius;
        }
    }

    private SpawnLand() {}

    /** The server class for {@code radius} chunks around the spawn, or {@code null}. */
    static Server server(byte[] bytes, int radius) throws IOException {
        ClassFile file = new ClassFile(bytes);
        for (ClassFile.Method method : file.methods) {
            Code code = Code.of(file, method);
            if (code == null) {
                continue;
            }
            if (waitsLess(file, code, radius)) {
                progress(file, radius);
                return new Server(file.bytes(), true, radius);
            }
            int loops = Math.max(radius, LOOPS_LEAST);
            if (loopsLess(code, loops)) {
                return new Server(file.bytes(), false, loops);
            }
        }
        return null;
    }

    /**
     * The world's class with its two spawn tickets as small as the server's, or
     * {@code null} for any other class.
     */
    static byte[] world(byte[] bytes, int radius) throws IOException {
        if (!mayHoldTicket(bytes)) {
            return null;
        }
        ClassFile file = new ClassFile(bytes);
        for (ClassFile.Method method : file.methods) {
            Code code = Code.of(file, method);
            if (code == null) {
                continue;
            }
            List<Integer> tickets = tickets(file, code);
            if (tickets.size() == 2) {
                for (int at : tickets) {
                    code.push(at, radius + 1);
                }
                return file.bytes();
            }
        }
        return null;
    }

    /** Chunks that tick, or that the loops make, within {@code radius} of the spawn. */
    private static int chunks(int radius) {
        return (2 * radius + 1) * (2 * radius + 1);
    }

    private static boolean waitsLess(ClassFile file, Code code, int radius) {
        List<Integer> waits = new ArrayList<>();
        for (int i = 0; i + 1 < code.size(); i++) {
            if (code.pushes(i, TICKING) && code.op(i + 1) == IF_ICMPEQ) {
                waits.add(i);
            }
        }
        List<Integer> tickets = tickets(file, code);
        if (waits.size() != 1 || tickets.size() != 1) {
            return false;
        }
        code.push(tickets.get(0), radius + 1);
        code.push(waits.get(0), chunks(radius));
        code.op(waits.get(0) + 1, IF_ICMPGE);
        return true;
    }

    /** The loading screen counts the same land, so its percents still reach 100. */
    private static void progress(ClassFile file, int radius) throws IOException {
        Code found = null;
        int at = -1;
        for (ClassFile.Method method : file.methods) {
            Code code = Code.of(file, method);
            for (int i = 0; code != null && i + 1 < code.size(); i++) {
                if (code.pushes(i, TICKET)
                        && code.op(i + 1) == INVOKEINTERFACE
                        && code.descriptor(file, i + 1).startsWith("(I)L")) {
                    if (found != null) {
                        return;
                    }
                    found = code;
                    at = i;
                }
            }
        }
        if (found != null) {
            found.push(at, radius + 1);
        }
    }

    private static boolean loopsLess(Code code, int radius) {
        List<Integer> from = new ArrayList<>();
        List<Integer> to = new ArrayList<>();
        List<Integer> all = new ArrayList<>();
        for (int i = 0; i + 1 < code.size(); i++) {
            if (code.pushes(i, -BLOCKS) && stores(code.op(i + 1))) {
                from.add(i);
            } else if (code.pushes(i, BLOCKS) && code.op(i + 1) == IF_ICMPGT) {
                to.add(i);
            } else if (code.pushes(i, CHUNKS) && code.op(i + 1) == IDIV) {
                all.add(i);
            }
        }
        if (from.size() != 2 || to.size() != 2) {
            return false;
        }
        for (int i = 0; i < 2; i++) {
            code.push(from.get(i), -16 * radius);
            code.push(to.get(i), 16 * radius);
        }
        for (int at : all) {
            code.push(at, chunks(radius));
        }
        return true;
    }

    private static boolean stores(int op) {
        return op == ISTORE || op >= ISTORE_0 && op <= ISTORE_3;
    }

    private static List<Integer> tickets(ClassFile file, Code code) {
        List<Integer> found = new ArrayList<>();
        for (int i = 0; i + 2 < code.size(); i++) {
            if (code.pushes(i, TICKET)
                    && code.op(i + 1) == GETSTATIC
                    && code.op(i + 2) == INVOKEVIRTUAL
                    && code.descriptor(file, i + 2).endsWith(";ILjava/lang/Object;)V")) {
                found.add(i);
            }
        }
        return found;
    }

    /** Whether the bytes of a ticket's first two instructions are there at all. */
    private static boolean mayHoldTicket(byte[] bytes) {
        for (int i = 0; i + 2 < bytes.length; i++) {
            if (bytes[i] == BIPUSH && bytes[i + 1] == TICKET && (bytes[i + 2] & 0xff) == GETSTATIC) {
                return true;
            }
        }
        return false;
    }

    /** A method's instructions, changed where they are. */
    private static final class Code {
        private final byte[] bytes;
        private final List<Integer> starts = new ArrayList<>();

        private Code(byte[] attribute) throws IOException {
            bytes = attribute;
            int length = (at(4) << 24) | (at(5) << 16) | (at(6) << 8) | at(7);
            int pc = 0;
            while (pc < length) {
                starts.add(8 + pc);
                pc += ClassFile.instructionLength(attribute, 8, pc);
            }
        }

        static Code of(ClassFile file, ClassFile.Method method) throws IOException {
            int code = file.codeOf(method);
            return code < 0 ? null : new Code(method.attributes.get(code));
        }

        int size() {
            return starts.size();
        }

        int op(int i) {
            return at(starts.get(i));
        }

        void op(int i, int op) {
            bytes[starts.get(i)] = (byte) op;
        }

        /** Whether instruction {@code i} pushes {@code value}, written in one or two bytes. */
        boolean pushes(int i, int value) {
            int start = starts.get(i);
            return op(i) == BIPUSH && bytes[start + 1] == value
                    || op(i) == SIPUSH && (short) ((at(start + 1) << 8) | at(start + 2)) == value;
        }

        /** Another value for a push, small enough for the form it has. */
        void push(int i, int value) {
            int start = starts.get(i);
            if (op(i) == BIPUSH) {
                bytes[start + 1] = (byte) value;
            } else {
                bytes[start + 1] = (byte) (value >> 8);
                bytes[start + 2] = (byte) value;
            }
        }

        /** The descriptor of the method that instruction {@code i} calls. */
        String descriptor(ClassFile file, int i) {
            int start = starts.get(i);
            int reference = (at(start + 1) << 8) | at(start + 2);
            String text = file.utf8(file.refs(file.refs(reference)[1])[1]);
            return text == null ? "" : text;
        }

        private int at(int index) {
            return bytes[index] & 0xff;
        }
    }
}
