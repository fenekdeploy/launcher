package to.fenek.skins.invite;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.charset.StandardCharsets;
import java.util.Arrays;
import java.util.Random;
import org.junit.jupiter.api.Test;

class RequestTest {
    static String json(String seq, String folder, String save, String hold, String open, String nicks, String key) {
        StringBuilder text = new StringBuilder("{\"v\":1");
        add(text, "seq", seq);
        add(text, "folder", folder);
        add(text, "save", save);
        add(text, "hold", hold);
        add(text, "open", open);
        add(text, "nicks", nicks);
        add(text, "key", key);
        return text.append('}').toString();
    }

    private static void add(StringBuilder text, String name, String value) {
        if (value != null) {
            text.append(",\"").append(name).append("\":").append(value);
        }
    }

    static String open(String nicks) {
        return json("7", "\"New World\"", "false", "false", "true", nicks, "\"" + Marks.KEY_HEX + "\"");
    }

    private static Request parse(String text) {
        return Request.parse(text.getBytes(StandardCharsets.UTF_8));
    }

    @Test
    void aGoodRequestIsRead() {
        Request request = parse(open("[\"Friend\",\"Other_2\"]"));
        assertNotNull(request);
        assertEquals(7, request.seq);
        assertTrue(request.open);
        assertEquals("New World", request.folder);
        assertArrayEquals(Marks.KEY, request.key);
        assertEquals(Arrays.asList("Friend", "Other_2"), Arrays.asList(request.nicks.toArray()));
        assertFalse(request.save);
        assertFalse(request.hold);
        // Saving and holding before the first guest needs no key.
        Request hold = parse(json("1", "\"New World\"", "true", "true", "false", "[]", null));
        assertNotNull(hold);
        assertFalse(hold.open);
        assertNull(hold.key);
        assertTrue(hold.save);
        assertTrue(hold.hold);
        // Whitespace, a world name with any letters, and fields the mod does not know.
        assertNotNull(parse(" {\n \"v\" : 1 , \"seq\":1,\"folder\":\"Мир «1»\",\"save\":false,\"hold\":false,"
                + "\"open\":true,\"nicks\":[],\"key\":\"" + Marks.KEY_HEX + "\",\"later\":{\"x\":[1,2]}}\n"));
    }

    @Test
    void anyFieldWrongRefusesTheWhole() {
        String key = "\"" + Marks.KEY_HEX + "\"";
        String[] bad = {
            json(null, "\"W\"", "false", "false", "true", "[]", key),
            json("7", null, "false", "false", "true", "[]", key),
            json("7", "\"W\"", null, "false", "true", "[]", key),
            json("7", "\"W\"", "false", null, "true", "[]", key),
            json("7", "\"W\"", "false", "false", null, "[]", key),
            json("7", "\"W\"", "false", "false", "true", null, key),
            json("7", "\"W\"", "false", "false", "true", "[]", null),
            json("-1", "\"W\"", "false", "false", "true", "[]", key),
            json("7.0", "\"W\"", "false", "false", "true", "[]", key),
            json("1e3", "\"W\"", "false", "false", "true", "[]", key),
            json("9007199254740992", "\"W\"", "false", "false", "true", "[]", key),
            json("\"7\"", "\"W\"", "false", "false", "true", "[]", key),
            json("7", "\"W\"", "false", "false", "1", "[]", key),
            json("7", "\"W\"", "\"false\"", "false", "true", "[]", key),
            json("7", "\"\"", "false", "false", "true", "[]", key),
            json("7", "\"a\\nb\"", "false", "false", "true", "[]", key),
            json("7", "\"a/b\"", "false", "false", "true", "[]", key),
            json("7", "\"a\\\\b\"", "false", "false", "true", "[]", key),
            json("7", "\"..\"", "false", "false", "true", "[]", key),
            json("7", "5", "false", "false", "true", "[]", key),
            json("7", "\"W\"", "false", "false", "true", "[]", "\"" + Marks.KEY_HEX.toUpperCase() + "\""),
            json("7", "\"W\"", "false", "false", "true", "[]", "\"" + Marks.KEY_HEX.substring(2) + "\""),
            json("7", "\"W\"", "false", "false", "false", "[]", "\"zz\""),
            json("7", "\"W\"", "false", "false", "true", "[\"Ho st\"]", key),
            json("7", "\"W\"", "false", "false", "true", "[\"ab\"]", key),
            json("7", "\"W\"", "false", "false", "true", "[\"Friend\",\"Friend\"]", key),
            json("7", "\"W\"", "false", "false", "true", "[\"ThisNickIsTooLong\"]", key),
            json("7", "\"W\"", "false", "false", "true", "[\"Fri;end\"]", key),
            json("7", "\"W\"", "false", "false", "true", "[\"Friend\",5]", key),
            json("7", "\"W\"", "false", "false", "true", "[[\"Friend\"]]", key),
            json("7", "\"W\"", "false", "false", "true", "\"Friend\"", key),
            open("[]").replace("\"v\":1", "\"v\":2"),
            open("[]").replace("\"v\":1,", ""),
            open("[]").replace("}", ",\"seq\":8}"),
            open("[]") + "{}",
            open("[]") + "x",
            open("[]").replace("{", "{/*c*/"),
            open("[]").replace("}", ",}"),
            open("[]").replace("\"seq\"", "seq"),
            "[" + open("[]") + "]",
            "",
            "null",
            "{}",
        };
        for (String text : bad) {
            assertNull(parse(text), text);
        }
    }

    @Test
    void tooManyNicksOrTooManyBytes() {
        StringBuilder nicks = new StringBuilder("[");
        for (int i = 0; i < Request.MAX_NICKS; i++) {
            nicks.append(i == 0 ? "" : ",").append("\"G_").append(i).append('"');
        }
        assertNotNull(parse(open(nicks + "]")));
        assertNull(parse(open(nicks + ",\"Gmore\"]")));
        StringBuilder padded = new StringBuilder(open("[]"));
        padded.insert(1, spaces(Request.MAX_BYTES));
        assertNull(parse(padded.toString()));
        assertNull(Request.parse(null));
    }

    @Test
    void bytesThatAreNotUtf8AreRefused() {
        byte[] bytes = open("[]").replace("New World", "NewÿWorld").getBytes(StandardCharsets.ISO_8859_1);
        assertNull(Request.parse(bytes));
    }

    @Test
    void junkNeverThrows() {
        Random random = new Random(2);
        byte[] good = open("[\"Friend\"]").getBytes(StandardCharsets.UTF_8);
        for (int round = 0; round < 20_000; round++) {
            byte[] bytes = good.clone();
            for (int flips = 1 + random.nextInt(4); flips > 0; flips--) {
                bytes[random.nextInt(bytes.length)] = (byte) random.nextInt(256);
            }
            Request.parse(bytes);
            byte[] junk = new byte[random.nextInt(200)];
            random.nextBytes(junk);
            Request.parse(junk);
        }
        StringBuilder deep = new StringBuilder("{\"x\":");
        for (int i = 0; i < 1500; i++) {
            deep.append('[');
        }
        assertNull(parse(deep.toString()));
    }

    @Test
    void nicksAndFoldersAreTheContracts() {
        assertTrue(Request.nick("abc"));
        assertTrue(Request.nick("Abc_123_Defg_456"));
        assertFalse(Request.nick("ab"));
        assertFalse(Request.nick("Abc_123_Defg_4567"));
        assertFalse(Request.nick(null));
        assertFalse(Request.nick("éab"));
        assertFalse(Request.nick("a b"));
        assertFalse(Request.nick("*"));
        assertTrue(Request.folder("New World (2)"));
        assertTrue(Request.folder("Мир"));
        assertTrue(Request.folder("..."));
        assertFalse(Request.folder(spaces(129)));
        assertTrue(Request.folder(spaces(128)));
        assertFalse(Request.folder(null));
        assertFalse(Request.folder("."));
        assertFalse(Request.folder("a\u0000b"));
    }

    private static String spaces(int count) {
        char[] chars = new char[count];
        Arrays.fill(chars, ' ');
        return new String(chars);
    }
}
