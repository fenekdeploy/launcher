package to.fenek.skins.texts;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.Collections;
import java.util.HashMap;
import java.util.Locale;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;

/**
 * The mod's words in the game's language: the catalogs of {@code mod/core/texts}, one per
 * launcher language (shared/launcher-languages.json), built into every jar under
 * {@link #FOLDER}. The two originals are written by hand; the rest come from the
 * translation workflow. A word a language lacks, and a language with no catalog, take
 * the source language.
 */
public final class Words {
    static final String FOLDER = "/to/fenek/skins/texts/";
    /** A catalog is a few kilobytes; anything larger is not ours. */
    static final int MAX_BYTES = 256 * 1024;
    static final int MAX_WORD = 2048;

    private static final Map<String, Map<String, String>> LOADED = new ConcurrentHashMap<String, Map<String, String>>();

    private Words() {}

    /** The word {@code key} in the game's language ({@code xx_xx}, or {@code xx_XX} in old games). */
    public static String get(String gameLanguage, String key) {
        String word = catalog(tag(gameLanguage)).get(key);
        if (word == null) {
            word = catalog("en").get(key);
        }
        return word == null ? key : word;
    }

    /**
     * The launcher's language tag for a game language code: the game names them
     * {@code language_region} ({@code en_US} before 1.11), the launcher by BCP 47.
     */
    static String tag(String gameLanguage) {
        if (gameLanguage == null) {
            return "en";
        }
        String code = gameLanguage.trim().toLowerCase(Locale.ROOT).replace('-', '_');
        int cut = code.indexOf('_');
        String language = cut < 0 ? code : code.substring(0, cut);
        String region = cut < 0 ? "" : code.substring(cut + 1);
        if (!language.matches("[a-z]{2,3}")) {
            return "en";
        }
        switch (language) {
            case "pt":
                return "pt".equals(region) ? "pt-PT" : "pt-BR";
            case "zh":
                return "tw".equals(region) || "hk".equals(region) || "mo".equals(region) ? "zh-Hant" : "zh-Hans";
            case "sr":
                // The game's sr_cs is `sr` in Latin letters, sr_sp in its own.
                return "cs".equals(region) ? "sr-Latn" : "sr";
            case "no":
            case "nn":
                return "nb";
            case "tl":
                return "fil";
            case "iw":
                return "he";
            case "in":
                return "id";
            default:
                return language;
        }
    }

    private static Map<String, String> catalog(String tag) {
        Map<String, String> words = LOADED.get(tag);
        if (words == null) {
            words = load(tag);
            LOADED.put(tag, words);
        }
        return words;
    }

    private static Map<String, String> load(String tag) {
        if (!tag.matches("[a-z]{2,3}(-[A-Za-z]{2,4})?")) {
            return Collections.emptyMap();
        }
        InputStream in = Words.class.getResourceAsStream(FOLDER + tag + ".json");
        if (in == null) {
            return Collections.emptyMap();
        }
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
                if (out.size() > MAX_BYTES) {
                    return Collections.emptyMap();
                }
            }
            return parse(new String(out.toByteArray(), StandardCharsets.UTF_8));
        } catch (IOException | RuntimeException e) {
            return Collections.emptyMap();
        } finally {
            try {
                in.close();
            } catch (IOException ignored) {
                // Read already.
            }
        }
    }

    /**
     * A flat JSON object of strings ({@code {"key": "word", ...}}); anything else gives
     * an empty catalog, so the source text shows.
     */
    static Map<String, String> parse(String text) {
        Reader reader = new Reader(text);
        Map<String, String> words = new HashMap<String, String>();
        try {
            reader.skip();
            reader.expect('{');
            reader.skip();
            if (reader.peek() == '}') {
                reader.next();
            } else {
                while (true) {
                    reader.skip();
                    String key = reader.string();
                    reader.skip();
                    reader.expect(':');
                    reader.skip();
                    String word = reader.string();
                    if (key.length() > 200 || word.length() > MAX_WORD) {
                        return Collections.emptyMap();
                    }
                    words.put(key, word);
                    reader.skip();
                    char c = reader.next();
                    if (c == '}') {
                        break;
                    }
                    if (c != ',') {
                        return Collections.emptyMap();
                    }
                }
            }
            reader.skip();
            if (!reader.done()) {
                return Collections.emptyMap();
            }
        } catch (IllegalArgumentException | IndexOutOfBoundsException e) {
            return Collections.emptyMap();
        }
        return Collections.unmodifiableMap(words);
    }

    private static final class Reader {
        private final String text;
        private int at;

        Reader(String text) {
            this.text = text;
        }

        boolean done() {
            return at >= text.length();
        }

        char peek() {
            return text.charAt(at);
        }

        char next() {
            return text.charAt(at++);
        }

        void skip() {
            while (!done() && (peek() == ' ' || peek() == '\n' || peek() == '\r' || peek() == '\t')) {
                at++;
            }
        }

        void expect(char c) {
            if (next() != c) {
                throw new IllegalArgumentException("not a catalog");
            }
        }

        String string() {
            expect('"');
            StringBuilder out = new StringBuilder();
            while (true) {
                char c = next();
                if (c == '"') {
                    return out.toString();
                }
                if (c < 0x20) {
                    throw new IllegalArgumentException("a control character");
                }
                if (c != '\\') {
                    out.append(c);
                    continue;
                }
                char e = next();
                switch (e) {
                    case '"':
                    case '\\':
                    case '/':
                        out.append(e);
                        break;
                    case 'n':
                        out.append('\n');
                        break;
                    case 't':
                        out.append('\t');
                        break;
                    case 'r':
                        out.append('\r');
                        break;
                    case 'b':
                        out.append('\b');
                        break;
                    case 'f':
                        out.append('\f');
                        break;
                    case 'u':
                        out.append((char) Integer.parseInt(text.substring(at, at + 4), 16));
                        at += 4;
                        break;
                    default:
                        throw new IllegalArgumentException("a bad escape");
                }
            }
        }
    }
}
