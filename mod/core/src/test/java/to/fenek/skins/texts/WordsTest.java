package to.fenek.skins.texts;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Map;

import org.junit.jupiter.api.Test;

class WordsTest {
    @Test
    void theGamesLanguageNamesTheCatalog() {
        assertEquals("en", Words.tag(null));
        assertEquals("en", Words.tag("en_us"));
        assertEquals("ru", Words.tag("ru_RU"));
        assertEquals("ru", Words.tag("ru"));
        assertEquals("pt-BR", Words.tag("pt_br"));
        assertEquals("pt-PT", Words.tag("pt_pt"));
        assertEquals("zh-Hans", Words.tag("zh_cn"));
        assertEquals("zh-Hant", Words.tag("zh_tw"));
        assertEquals("zh-Hant", Words.tag("zh_hk"));
        assertEquals("sr-Latn", Words.tag("sr_cs"));
        assertEquals("sr", Words.tag("sr_sp"));
        assertEquals("nb", Words.tag("no_no"));
        assertEquals("fil", Words.tag("fil_ph"));
        assertEquals("en", Words.tag("../etc"));
    }

    @Test
    void wordsComeInTheGamesLanguageAndEnglishOtherwise() {
        assertEquals("\u0421\u043a\u043e\u043f\u0438\u0440\u043e\u0432\u0430\u043d\u043e", Words.get("ru_ru", "shot.copied"));
        assertEquals("Copied", Words.get("en_us", "shot.copied"));
        // A language without a catalog, a junk code: the source language.
        assertEquals("Copied", Words.get("qq_qq", "shot.copied"));
        assertEquals("Copied", Words.get("x/../../en", "shot.copied"));
        // A key nobody wrote stays a key, never null.
        assertEquals("no.such.key", Words.get("ru_ru", "no.such.key"));
    }

    @Test
    void onlyAFlatObjectOfStringsIsACatalog() {
        Map<String, String> words = Words.parse("{ \"a\": \"x\\\"y\\u00e9\\n\", \"b\" : \"\" }");
        assertEquals("x\"y\u00e9\n", words.get("a"));
        assertEquals("", words.get("b"));
        assertTrue(Words.parse("{}").isEmpty());
        for (String junk : new String[] {"", "[]", "{\"a\": 1}", "{\"a\": \"x\"", "{\"a\": \"x\"} tail",
                "{\"a\": \"\\q\"}", "{\"a\": \"\\u12\"}", "{\"a\": {\"b\": \"c\"}}", "{\"a\" \"b\"}",
                "{\"a\": \"line\nbreak\"}"}) {
            assertTrue(Words.parse(junk).isEmpty(), junk);
        }
    }

    /** Every catalog in the folder reads, has only the source's keys and keeps its arguments. */
    @Test
    void everyCatalogReads() throws IOException {
        Path folder = Paths.get(System.getProperty("user.dir")).resolve("texts");
        Map<String, String> en = Words.parse(new String(Files.readAllBytes(folder.resolve("en.json")), StandardCharsets.UTF_8));
        assertTrue(en.size() > 10);
        try (DirectoryStream<Path> files = Files.newDirectoryStream(folder, "*.json")) {
            for (Path file : files) {
                Map<String, String> words = Words.parse(new String(Files.readAllBytes(file), StandardCharsets.UTF_8));
                assertTrue(!words.isEmpty(), file.toString());
                for (Map.Entry<String, String> word : words.entrySet()) {
                    assertTrue(en.containsKey(word.getKey()), file + ": " + word.getKey());
                    boolean argument = en.get(word.getKey()).contains("{time}");
                    assertEquals(argument, word.getValue().contains("{time}"), file + ": " + word.getKey());
                }
            }
        }
    }
}
