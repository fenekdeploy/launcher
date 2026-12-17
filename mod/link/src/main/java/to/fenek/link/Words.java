package to.fenek.link;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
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
 * The mod's words in a player's language: the skins mod's catalogs (`mod/core/texts`),
 * built into this jar under {@link #FOLDER}. Its own copy, not the skins mod's class: two
 * mods may not share a package on NeoForge, and a server may hold both. A word a language
 * lacks, and a language with no catalog, take the source language.
 */
final class Words {
    static final String FOLDER = "/to/fenek/link/texts/";
    private static final int MAX_BYTES = 256 * 1024;
    private static final int MAX_WORD = 2048;
    private static final Map<String, Map<String, String>> LOADED = new ConcurrentHashMap<>();

    private Words() {}

    static String get(String gameLanguage, String key) {
        String word = catalog(tag(gameLanguage)).get(key);
        if (word == null) word = catalog("en").get(key);
        return word == null ? key : word;
    }

    /** As the skins mod's `Words.tag`: the game's `language_region` to the launcher's tag. */
    static String tag(String gameLanguage) {
        if (gameLanguage == null) return "en";
        String code = gameLanguage.trim().toLowerCase(Locale.ROOT).replace('-', '_');
        int cut = code.indexOf('_');
        String language = cut < 0 ? code : code.substring(0, cut);
        String region = cut < 0 ? "" : code.substring(cut + 1);
        if (!language.matches("[a-z]{2,3}")) return "en";
        switch (language) {
            case "pt":
                return "pt".equals(region) ? "pt-PT" : "pt-BR";
            case "zh":
                return "tw".equals(region) || "hk".equals(region) || "mo".equals(region) ? "zh-Hant" : "zh-Hans";
            case "sr":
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
        if (!tag.matches("[a-z]{2,3}(-[A-Za-z]{2,4})?")) return Collections.emptyMap();
        try (InputStream in = Words.class.getResourceAsStream(FOLDER + tag + ".json")) {
            if (in == null) return Collections.emptyMap();
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
                if (out.size() > MAX_BYTES) return Collections.emptyMap();
            }
            JsonElement parsed = new JsonParser().parse(new String(out.toByteArray(), StandardCharsets.UTF_8));
            if (!parsed.isJsonObject()) return Collections.emptyMap();
            Map<String, String> words = new HashMap<>();
            for (Map.Entry<String, JsonElement> e : ((JsonObject) parsed).entrySet()) {
                JsonElement v = e.getValue();
                if (!e.getKey().startsWith("link.")) continue;
                if (v.isJsonPrimitive() && v.getAsJsonPrimitive().isString() && v.getAsString().length() <= MAX_WORD) {
                    words.put(e.getKey(), v.getAsString());
                }
            }
            return Collections.unmodifiableMap(words);
        } catch (IOException | RuntimeException e) {
            return Collections.emptyMap();
        }
    }
}
