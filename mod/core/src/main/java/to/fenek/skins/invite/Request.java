package to.fenek.skins.invite;

import com.google.gson.stream.JsonReader;
import com.google.gson.stream.JsonToken;
import java.io.IOException;
import java.io.StringReader;
import java.nio.ByteBuffer;
import java.nio.charset.CharacterCodingException;
import java.nio.charset.CodingErrorAction;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.LinkedHashSet;
import java.util.Set;

/**
 * The launcher's request, {@code share/request.json} (the contract is "Worlds with
 * friends"'s, worlds/single-player-invite/contract.md). A known field of the wrong type or
 * size, a repeated one, or anything after the object makes the whole file no request, which
 * the mod ignores; fields it does not know are passed over.
 *
 * <pre>{"v":1,"seq":3,"folder":"New World","save":true,"hold":false,"open":true,
 *  "nicks":["Friend"],"key":"&lt;64 hex&gt;"}</pre>
 */
final class Request {
    static final int MAX_BYTES = 4 * 1024;
    static final int MAX_NICKS = 32;
    static final int MAX_FOLDER = 128;
    static final long MAX_SEQ = 9_007_199_254_740_991L;

    final long seq;
    /** The world it is for: the loaded world's folder in {@code saves}. */
    final String folder;
    final boolean save;
    final boolean hold;
    final boolean open;
    final Set<String> nicks;
    /** The marks' key; null only when not open. */
    final byte[] key;

    private Request(long seq, String folder, boolean save, boolean hold, boolean open, Set<String> nicks,
            byte[] key) {
        this.seq = seq;
        this.folder = folder;
        this.save = save;
        this.hold = hold;
        this.open = open;
        this.nicks = nicks;
        this.key = key;
    }

    /** A guest's nick as the contract takes them: 3 to 16 of {@code A-Z a-z 0-9 _}. */
    static boolean nick(String text) {
        if (text == null || text.length() < 3 || text.length() > 16) {
            return false;
        }
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (!(c >= 'a' && c <= 'z' || c >= 'A' && c <= 'Z' || c >= '0' && c <= '9' || c == '_')) {
                return false;
            }
        }
        return true;
    }

    /** A save's folder name: one path segment of at most 128 characters, no control characters. */
    static boolean folder(String text) {
        if (text == null || text.isEmpty() || text.length() > MAX_FOLDER || text.equals(".")
                || text.equals("..")) {
            return false;
        }
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (Character.isISOControl(c) || c == '/' || c == '\\') {
                return false;
            }
        }
        return true;
    }

    /** The request in these bytes, or null if they are not one. */
    static Request parse(byte[] bytes) {
        if (bytes == null || bytes.length > MAX_BYTES) {
            return null;
        }
        String text;
        try {
            text = StandardCharsets.UTF_8.newDecoder()
                    .onMalformedInput(CodingErrorAction.REPORT)
                    .onUnmappableCharacter(CodingErrorAction.REPORT)
                    .decode(ByteBuffer.wrap(bytes)).toString();
        } catch (CharacterCodingException e) {
            return null;
        }
        try (JsonReader json = new JsonReader(new StringReader(text))) {
            json.setLenient(false);
            Long version = null;
            Long seq = null;
            String folder = null;
            Boolean save = null;
            Boolean hold = null;
            Boolean open = null;
            Set<String> nicks = null;
            String key = null;
            Set<String> names = new LinkedHashSet<>();
            json.beginObject();
            while (json.hasNext()) {
                String name = json.nextName();
                if (!names.add(name)) {
                    return null;
                }
                switch (name) {
                    case "v":
                        version = number(json);
                        break;
                    case "seq":
                        seq = number(json);
                        break;
                    case "folder":
                        folder = string(json);
                        break;
                    case "save":
                        save = bool(json);
                        break;
                    case "hold":
                        hold = bool(json);
                        break;
                    case "open":
                        open = bool(json);
                        break;
                    case "nicks":
                        nicks = nicks(json);
                        if (nicks == null) {
                            return null;
                        }
                        break;
                    case "key":
                        key = string(json);
                        break;
                    default:
                        json.skipValue();
                        break;
                }
            }
            json.endObject();
            if (json.peek() != JsonToken.END_DOCUMENT) {
                return null;
            }
            if (version == null || version != 1 || seq == null || !folder(folder) || save == null
                    || hold == null || open == null || nicks == null) {
                return null;
            }
            if (open ? key == null || !Entry.hex(key, 64) : key != null && !Entry.hex(key, 64)) {
                return null;
            }
            return new Request(seq, folder, save, hold, open, Collections.unmodifiableSet(nicks), open
                    ? Entry.unhex(key) : null);
        } catch (IOException | IllegalStateException | NumberFormatException e) {
            return null;
        }
    }

    private static Long number(JsonReader json) throws IOException {
        if (json.peek() != JsonToken.NUMBER) {
            return null;
        }
        String text = json.nextString();
        if (!Entry.digits(text, 16)) {
            return null;
        }
        long value = Long.parseLong(text);
        return value <= MAX_SEQ ? value : null;
    }

    private static Boolean bool(JsonReader json) throws IOException {
        return json.peek() == JsonToken.BOOLEAN ? json.nextBoolean() : null;
    }

    private static String string(JsonReader json) throws IOException {
        return json.peek() == JsonToken.STRING ? json.nextString() : null;
    }

    private static Set<String> nicks(JsonReader json) throws IOException {
        if (json.peek() != JsonToken.BEGIN_ARRAY) {
            return null;
        }
        Set<String> nicks = new LinkedHashSet<>();
        json.beginArray();
        while (json.hasNext()) {
            String nick = string(json);
            if (!nick(nick) || nicks.size() == MAX_NICKS || !nicks.add(nick)) {
                return null;
            }
        }
        json.endArray();
        return nicks;
    }
}
