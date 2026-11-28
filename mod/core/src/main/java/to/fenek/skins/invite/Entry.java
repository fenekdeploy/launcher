package to.fenek.skins.invite;

import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.util.Collections;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * The first bytes of a connection to the door, read before the game sees any. The
 * launcher's tunnel writes one line, {@code lnch1 <nick> <expires_ms> <nonce> <mac>\n}, then
 * the guest's own handshake and Login Start. The line's mac is HMAC-SHA256 of its first four
 * words under the key of the launcher's request, it expires within 60 seconds and its nonce is
 * taken once. A nick of {@code *} is the launcher's own status ping; any other must be a guest
 * of the request's, not the host, and the very name the game's Login Start then carries.
 */
final class Entry {
    static final String WORD = "lnch1";
    static final int MAX_LINE = 160;
    /** Everything read before the game is given the bytes: the line, handshake and Login Start. */
    static final int MAX_BYTES = 16 * 1024;
    static final long MAX_AHEAD_MS = 60_000;
    static final String STATUS = "*";
    private static final int MAX_HANDSHAKE = 1100;
    private static final int MAX_LOGIN = 8192;
    private static final int MAX_ADDRESS = 255 * 3;

    /** Whom the launcher lets in: the key of its marks, its guests and the host. */
    static final class Terms {
        /** Null when the request opens nothing: then no mark passes. */
        final byte[] key;
        final Set<String> guests;
        final String host;

        Terms(byte[] key, Set<String> guests, String host) {
            this.key = key == null ? null : key.clone();
            this.guests = Collections.unmodifiableSet(guests);
            this.host = host;
        }
    }

    /** Nonces already taken, until their mark expires; a full table refuses, never forgets early. */
    static final class Nonces {
        static final int MAX = 1024;
        private final Map<String, Long> seen = new HashMap<>();

        synchronized boolean take(String nonce, long expires, long now) {
            for (Iterator<Long> it = seen.values().iterator(); it.hasNext();) {
                if (it.next() <= now) {
                    it.remove();
                }
            }
            if (seen.containsKey(nonce) || seen.size() >= MAX) {
                return false;
            }
            seen.put(nonce, expires);
            return true;
        }
    }

    /** -1: the bytes so far are not enough; -2: refused. */
    static final int MORE = -1;
    static final int REFUSED = -2;

    private Entry() {}

    /**
     * The mark line at the start of {@code bytes}: its nick, and in {@code end[0]} the length
     * of the line with its newline; null with {@code end[0]} {@link #MORE} or {@link #REFUSED}.
     * A nick is checked against the terms here, and the nonce is taken only for a line that
     * passes everything else.
     */
    static String line(byte[] bytes, int length, Terms terms, Nonces nonces, long now, int[] end) {
        // Anything that does not start as a mark is refused at once, not when the time is up.
        byte[] start = (WORD + " ").getBytes(StandardCharsets.US_ASCII);
        for (int i = 0; i < Math.min(length, start.length); i++) {
            if (bytes[i] != start[i]) {
                end[0] = REFUSED;
                return null;
            }
        }
        int newline = -1;
        for (int i = 0; i < Math.min(length, MAX_LINE); i++) {
            if (bytes[i] == '\n') {
                newline = i;
                break;
            }
        }
        if (newline < 0) {
            end[0] = length >= MAX_LINE ? REFUSED : MORE;
            return null;
        }
        end[0] = REFUSED;
        if (terms.key == null) {
            return null;
        }
        for (int i = 0; i < newline; i++) {
            if (bytes[i] < 0x20 || bytes[i] > 0x7e) {
                return null;
            }
        }
        String text = new String(bytes, 0, newline, StandardCharsets.US_ASCII);
        String[] words = text.split(" ", -1);
        if (words.length != 5 || !WORD.equals(words[0])) {
            return null;
        }
        String nick = words[1];
        if (!STATUS.equals(nick) && !(terms.host != null && Request.nick(nick) && terms.guests.contains(nick)
                && !nick.equalsIgnoreCase(terms.host))) {
            return null;
        }
        if (!digits(words[2], 15) || !hex(words[3], 32) || !hex(words[4], 64)) {
            return null;
        }
        long expires = Long.parseLong(words[2]);
        if (expires <= now || expires > now + MAX_AHEAD_MS) {
            return null;
        }
        byte[] signed = (WORD + " " + nick + " " + words[2] + " " + words[3]).getBytes(StandardCharsets.US_ASCII);
        if (!MessageDigest.isEqual(mac(terms.key, signed), unhex(words[4]))) {
            return null;
        }
        if (!nonces.take(words[3], expires, now)) {
            return null;
        }
        end[0] = newline + 1;
        return nick;
    }

    /**
     * After the line (at {@code from}), the game's own first packets for {@code nick}: a
     * handshake for status ({@code *}) or for login, and for login a Login Start of exactly
     * that name. Returns {@link #MORE}, {@link #REFUSED} or 0 when the connection may go on.
     * Nothing is read past the name: what follows it differs between releases.
     */
    static int game(byte[] bytes, int from, int length, String nick) {
        int[] at = {from};
        int end = frame(bytes, at, length, MAX_HANDSHAKE);
        if (end < 0) {
            return end;
        }
        if (varint(bytes, at, end) != 0 || varint(bytes, at, end) == Integer.MIN_VALUE) {
            return REFUSED;
        }
        int address = varint(bytes, at, end);
        if (address < 0 || address > MAX_ADDRESS || at[0] + address + 2 > end) {
            return REFUSED;
        }
        at[0] += address + 2;
        int next = varint(bytes, at, end);
        if (at[0] != end) {
            return REFUSED;
        }
        if (next == 1) {
            return STATUS.equals(nick) ? 0 : REFUSED;
        }
        if (next != 2 || STATUS.equals(nick)) {
            return REFUSED;
        }
        end = frame(bytes, at, length, MAX_LOGIN);
        if (end < 0) {
            return end;
        }
        if (varint(bytes, at, end) != 0) {
            return REFUSED;
        }
        int name = varint(bytes, at, end);
        if (name != nick.length() || at[0] + name > end) {
            return REFUSED;
        }
        for (int i = 0; i < name; i++) {
            if (bytes[at[0] + i] != (byte) nick.charAt(i)) {
                return REFUSED;
            }
        }
        return 0;
    }

    /**
     * A length-prefixed packet at {@code at[0]}: moves past the length and returns where the
     * packet ends, or {@link #MORE} / {@link #REFUSED}.
     */
    private static int frame(byte[] bytes, int[] at, int length, int max) {
        int size = 0;
        for (int i = 0; ; i++) {
            if (i == 3) {
                return REFUSED;
            }
            if (at[0] + i >= length) {
                return MORE;
            }
            int b = bytes[at[0] + i] & 0xff;
            size |= (b & 0x7f) << (7 * i);
            if ((b & 0x80) == 0) {
                at[0] += i + 1;
                break;
            }
        }
        if (size < 1 || size > max) {
            return REFUSED;
        }
        return at[0] + size <= length ? at[0] + size : MORE;
    }

    /** A VarInt within {@code [at[0], end)}, or {@link Integer#MIN_VALUE} if it does not fit. */
    private static int varint(byte[] bytes, int[] at, int end) {
        int value = 0;
        for (int i = 0; i < 5; i++) {
            if (at[0] >= end) {
                at[0] = end + 1;
                return Integer.MIN_VALUE;
            }
            int b = bytes[at[0]++] & 0xff;
            value |= (b & 0x7f) << (7 * i);
            if ((b & 0x80) == 0) {
                return value;
            }
        }
        at[0] = end + 1;
        return Integer.MIN_VALUE;
    }

    static byte[] mac(byte[] key, byte[] text) {
        try {
            Mac mac = Mac.getInstance("HmacSHA256");
            mac.init(new SecretKeySpec(key, "HmacSHA256"));
            return mac.doFinal(text);
        } catch (GeneralSecurityException e) {
            throw new IllegalStateException("HmacSHA256", e);
        }
    }

    static boolean digits(String text, int max) {
        if (text.isEmpty() || text.length() > max) {
            return false;
        }
        for (int i = 0; i < text.length(); i++) {
            if (text.charAt(i) < '0' || text.charAt(i) > '9') {
                return false;
            }
        }
        return true;
    }

    /** Exactly {@code length} lowercase hex digits. */
    static boolean hex(String text, int length) {
        if (text.length() != length) {
            return false;
        }
        for (int i = 0; i < length; i++) {
            char c = text.charAt(i);
            if (!(c >= '0' && c <= '9' || c >= 'a' && c <= 'f')) {
                return false;
            }
        }
        return true;
    }

    static byte[] unhex(String text) {
        byte[] bytes = new byte[text.length() / 2];
        for (int i = 0; i < bytes.length; i++) {
            bytes[i] = (byte) Integer.parseInt(text.substring(2 * i, 2 * i + 2), 16);
        }
        return bytes;
    }

    static String hex(byte[] bytes) {
        StringBuilder text = new StringBuilder(bytes.length * 2);
        for (byte b : bytes) {
            text.append(String.format(Locale.ROOT, "%02x", b & 0xff));
        }
        return text.toString();
    }
}
