package to.fenek.skins.invite;

import java.io.ByteArrayOutputStream;
import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.LinkedHashSet;
import java.util.Random;

/** Marks, handshakes and Login Starts as the launcher's tunnel and a guest's game send them. */
final class Marks {
    static final byte[] KEY = new byte[32];
    static final String KEY_HEX;
    private static final Random RANDOM = new Random(96);

    static {
        for (int i = 0; i < KEY.length; i++) {
            KEY[i] = (byte) (i * 7 + 1);
        }
        KEY_HEX = Entry.hex(KEY);
    }

    private Marks() {}

    static Entry.Terms terms(String... guests) {
        return new Entry.Terms(KEY, new LinkedHashSet<>(Arrays.asList(guests)), "Host");
    }

    static String nonce() {
        byte[] bytes = new byte[16];
        RANDOM.nextBytes(bytes);
        return Entry.hex(bytes);
    }

    static String line(String nick, long expires, String nonce, byte[] key) {
        String signed = "lnch1 " + nick + " " + expires + " " + nonce;
        return signed + " " + Entry.hex(Entry.mac(key, signed.getBytes(StandardCharsets.US_ASCII))) + "\n";
    }

    static String line(String nick, long now) {
        return line(nick, now + 30_000, nonce(), KEY);
    }

    static byte[] handshake(int protocol, String address, int port, int next) {
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        varint(body, 0);
        varint(body, protocol);
        byte[] text = address.getBytes(StandardCharsets.UTF_8);
        varint(body, text.length);
        body.write(text, 0, text.length);
        body.write(port >> 8);
        body.write(port & 0xff);
        varint(body, next);
        return packet(body.toByteArray());
    }

    /** A Login Start with what later releases add after the name (a UUID here). */
    static byte[] login(String name, int extra) {
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        varint(body, 0);
        byte[] text = name.getBytes(StandardCharsets.UTF_8);
        varint(body, text.length);
        body.write(text, 0, text.length);
        for (int i = 0; i < extra; i++) {
            body.write(i);
        }
        return packet(body.toByteArray());
    }

    static byte[] packet(byte[] body) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        varint(out, body.length);
        out.write(body, 0, body.length);
        return out.toByteArray();
    }

    static void varint(ByteArrayOutputStream out, int value) {
        while ((value & ~0x7f) != 0) {
            out.write((value & 0x7f) | 0x80);
            value >>>= 7;
        }
        out.write(value);
    }

    static byte[] join(byte[]... parts) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        for (byte[] part : parts) {
            out.write(part, 0, part.length);
        }
        return out.toByteArray();
    }

    static byte[] ascii(String text) {
        return text.getBytes(StandardCharsets.US_ASCII);
    }

    /** A guest's whole entry: mark, handshake for login, Login Start. */
    static byte[] entry(String nick, String name, long now) {
        return join(ascii(line(nick, now)), handshake(774, "127.0.0.1\0FML3\0", 25565, 2), login(name, 16));
    }
}
