package to.fenek.skins.shot;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import to.fenek.skins.invite.Invite;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.FileTime;
import java.util.List;
import java.util.concurrent.CopyOnWriteArrayList;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class ShotsTest {
    @TempDir
    Path dir;
    Path share;
    Path shot;

    @BeforeEach
    void setUp() throws Exception {
        share = Files.createDirectory(dir.resolve("share"));
        Path screenshots = Files.createDirectory(dir.resolve("screenshots"));
        shot = Files.write(screenshots.resolve("2026-11-08_06.40.12.png"), new byte[] {1, 2, 3});
        System.setProperty(Invite.PROPERTY, share.toString());
        Shots.hooked();
        Shots.reset();
    }

    @AfterEach
    void tearDown() {
        System.clearProperty(Invite.PROPERTY);
        System.clearProperty(Shots.HOOKED);
        Shots.reset();
    }

    private Shots.Word[] words() {
        return Shots.words(shot.getFileName().toString(), shot.toString(), "ru_ru");
    }

    private static String page(Shots.Word[] words, int word) {
        return Integer.toString(words[word].page);
    }

    @Test
    void theLineGetsTwoWordsInTheGamesLanguage() {
        Shots.Word[] words = words();
        assertNotNull(words);
        assertEquals(2, words.length);
        assertEquals("[\u041a\u043e\u043f\u0438\u0440\u043e\u0432\u0430\u0442\u044c]", words[0].text);
        assertEquals("[\u0414\u0440\u0443\u0433\u0443]", words[1].text);
        assertTrue(words[0].hint.contains("Discord"));
        assertTrue(words[0].page >= 1 << 30 && words[1].page >= 1 << 30 && words[0].page != words[1].page);
        Shots.Word[] english = Shots.words(shot.getFileName().toString(), shot.toString(), "en_us");
        assertEquals("[Copy]", english[0].text);
        assertEquals("[To a friend]", english[1].text);
    }

    @Test
    void nothingWithoutTheLauncherOrTheClickHook() {
        System.clearProperty(Shots.HOOKED);
        assertNull(words());
        Shots.hooked();
        System.clearProperty(Invite.PROPERTY);
        assertNull(words());
        System.setProperty(Invite.PROPERTY, dir.resolve("missing").toString());
        assertNull(words());
    }

    @Test
    void onlyAShotTheGameJustWrote() throws Exception {
        String name = shot.getFileName().toString();
        assertNull(Shots.words(name, "relative/screenshots/" + name, "ru_ru"));
        assertNull(Shots.words(name, dir.resolve(name).toString(), "ru_ru"));
        assertNull(Shots.words("other.png", shot.toString(), "ru_ru"));
        assertNull(Shots.words(name, shot.resolveSibling("missing.png").toString(), "ru_ru"));
        assertNull(Shots.words("../" + name, shot.toString(), "ru_ru"));
        assertNull(Shots.words(name + "\0", shot.toString(), "ru_ru"));
        assertNull(Shots.words(null, null, "ru_ru"));
        Path folder = Files.createDirectory(shot.resolveSibling("2026-11-08_06.40.13.png"));
        assertNull(Shots.words(folder.getFileName().toString(), folder.toString(), "ru_ru"));
        Files.setLastModifiedTime(shot, FileTime.fromMillis(System.currentTimeMillis() - Shots.FRESH_MS - 5_000));
        assertNull(words());
    }

    @Test
    void aClickIsWrittenAndTheAnswerComesAsAGreyLine() throws Exception {
        Shots.Word[] words = words();
        List<String> said = new CopyOnWriteArrayList<>();
        assertTrue(Shots.click(page(words, 0), said::add));
        JsonObject written = new JsonParser()
                .parse(new String(Files.readAllBytes(share.resolve(Shots.SHOT)), StandardCharsets.UTF_8))
                .getAsJsonObject();
        assertEquals(1, written.get("seq").getAsLong());
        assertEquals("copy", written.get("act").getAsString());
        assertEquals("2026-11-08_06.40.12.png", written.get("file").getAsString());
        assertTrue(written.get("at").getAsLong() > 0);
        assertEquals(4, written.entrySet().size());
        Files.write(share.resolve(Shots.DONE), "{\"seq\":1,\"ok\":true}".getBytes(StandardCharsets.UTF_8));
        long end = System.currentTimeMillis() + 5_000;
        while (said.isEmpty() && System.currentTimeMillis() < end) {
            Thread.sleep(20);
        }
        assertEquals(1, said.size());
        assertEquals("\u0421\u043a\u043e\u043f\u0438\u0440\u043e\u0432\u0430\u043d\u043e", said.get(0));

        assertTrue(Shots.click(page(words, 1), said::add));
        written = new JsonParser()
                .parse(new String(Files.readAllBytes(share.resolve(Shots.SHOT)), StandardCharsets.UTF_8))
                .getAsJsonObject();
        assertEquals(2, written.get("seq").getAsLong());
        assertEquals("friend", written.get("act").getAsString());
    }

    @Test
    void seqGoesOnFromTheFilesThere() throws Exception {
        Files.write(share.resolve(Shots.SHOT), "{\"seq\":41,\"act\":\"copy\"}".getBytes(StandardCharsets.UTF_8));
        Files.write(share.resolve(Shots.DONE), "{\"seq\":40,\"ok\":true}".getBytes(StandardCharsets.UTF_8));
        assertTrue(Shots.click(page(words(), 0), line -> {}));
        String written = new String(Files.readAllBytes(share.resolve(Shots.SHOT)), StandardCharsets.UTF_8);
        assertEquals(42, new JsonParser().parse(written).getAsJsonObject().get("seq").getAsLong());
        assertFalse(Files.exists(share.resolve(Shots.SHOT + ".tmp")));
    }

    @Test
    void anyOtherPageIsNotOurs() {
        words();
        assertFalse(Shots.click(null, line -> {}));
        assertFalse(Shots.click("", line -> {}));
        assertFalse(Shots.click("3", line -> {}));
        assertFalse(Shots.click("1073741824", line -> {}));
        assertFalse(Shots.click("-5", line -> {}));
        assertFalse(Shots.click("12345678901234567890", line -> {}));
        assertFalse(Shots.click("abc", line -> {}));
        assertFalse(Files.exists(share.resolve(Shots.SHOT)));
    }

    @Test
    void onlyTheRecentLinesWordsStillWork() {
        Shots.Word[] first = words();
        for (int i = 0; i < Shots.KEPT; i++) {
            words();
        }
        assertFalse(Shots.click(page(first, 0), line -> {}));
    }

    @Test
    void theAnswerIsReadStrictly() {
        assertEquals(Boolean.TRUE, Shots.done(bytes("{\"seq\":3,\"ok\":true}"), 3));
        assertEquals(Boolean.FALSE, Shots.done(bytes("{\"seq\":3,\"ok\":false}"), 3));
        assertNull(Shots.done(bytes("{\"seq\":2,\"ok\":true}"), 3));
        assertNull(Shots.done(bytes("{\"seq\":\"3\",\"ok\":true}"), 3));
        assertNull(Shots.done(bytes("{\"seq\":3,\"ok\":\"true\"}"), 3));
        assertNull(Shots.done(bytes("{\"seq\":3}"), 3));
        assertNull(Shots.done(bytes("[1,2]"), 3));
        assertNull(Shots.done(bytes("{{{"), 3));
        assertNull(Shots.done(null, 3));
        assertEquals(0, Shots.seqOf(bytes("{\"seq\":-4}")));
        assertEquals(0, Shots.seqOf(bytes("{\"seq\":9223372036854775807}")));
    }

    @Test
    void noAnswerInTimeIsSilence() {
        assertEquals(Shots.Answer.SILENT, Shots.answer(share, 7, 100, 20));
    }

    @Test
    void aPassedClickIsToldApartFromSilence() throws Exception {
        long first = Shots.write(share, new Shots.Ask("invite", null, "en_us"), System.currentTimeMillis());
        Shots.write(share, new Shots.Ask("invite", null, "en_us"), System.currentTimeMillis());
        assertEquals(Shots.Answer.PASSED, Shots.answer(share, first, 100, 20));
    }

    @Test
    void aSecondPressTakesTheFirstOnesPlace() throws Exception {
        List<String> said = new CopyOnWriteArrayList<>();
        long first = Shots.write(share, new Shots.Ask("invite", null, "en_us"), System.currentTimeMillis());
        Shots.follow(share, first, new Shots.Ask("invite", null, "en_us"), said::add, 600, 20);
        assertFalse(Shots.passed(share, first));
        long second = Shots.write(share, new Shots.Ask("invite", null, "en_us"), System.currentTimeMillis());
        assertTrue(Shots.passed(share, first));
        assertFalse(Shots.passed(share, second));
        // The launcher saw the second only and answered it: nothing is said of the first.
        Files.write(share.resolve(Shots.DONE), bytes("{\"seq\":" + second + ",\"ok\":true}"));
        Thread.sleep(1000);
        assertEquals(java.util.Collections.emptyList(), said);
        // No launcher at all: the newest press says so, once.
        long third = Shots.write(share, new Shots.Ask("invite", null, "en_us"), System.currentTimeMillis());
        Shots.follow(share, third, new Shots.Ask("invite", null, "en_us"), said::add, 200, 20);
        for (int i = 0; i < 100 && said.isEmpty(); i++) {
            Thread.sleep(50);
        }
        assertEquals(java.util.Collections.singletonList(Shots.Text.of("en_us").silent), said);
    }

    @Test
    void aBigOrLinkedAnswerIsNotRead() throws Exception {
        byte[] big = new byte[Shots.MAX_FILE + 10];
        java.util.Arrays.fill(big, (byte) ' ');
        Files.write(share.resolve(Shots.DONE), big);
        assertNull(Shots.read(share.resolve(Shots.DONE)));
        Files.delete(share.resolve(Shots.DONE));
        Path elsewhere = Files.write(dir.resolve("elsewhere.json"), bytes("{\"seq\":1,\"ok\":true}"));
        try {
            Files.createSymbolicLink(share.resolve(Shots.DONE), elsewhere);
        } catch (UnsupportedOperationException | java.io.IOException e) {
            return;
        }
        assertNull(Shots.read(share.resolve(Shots.DONE)));
    }

    @Test
    void theGamesLanguagePicksTheWords() {
        assertEquals("\u0421\u043a\u043e\u043f\u0438\u0440\u043e\u0432\u0430\u043d\u043e", Shots.Text.of("ru_RU").copied);
        assertEquals("Copied", Shots.Text.of("qq_qq").copied);
        assertEquals("Copied", Shots.Text.of(null).copied);
    }

    private static byte[] bytes(String text) {
        return text.getBytes(StandardCharsets.UTF_8);
    }

    @Test
    void anInviteAsksAboutNoFile() throws Exception {
        List<String> said = new CopyOnWriteArrayList<>();
        Shots.invite("en_us", said::add);
        JsonObject ask = new JsonParser().parse(new String(Files.readAllBytes(share.resolve(Shots.SHOT)),
                StandardCharsets.UTF_8)).getAsJsonObject();
        assertEquals("invite", ask.get("act").getAsString());
        assertFalse(ask.has("file"));
        assertEquals(1, ask.get("seq").getAsLong());
        Files.write(share.resolve(Shots.DONE), "{\"seq\":1,\"ok\":false}".getBytes(StandardCharsets.UTF_8));
        for (int i = 0; i < 100 && said.isEmpty(); i++) {
            Thread.sleep(50);
        }
        assertEquals(1, said.size());
        // A launcher that is not there at all: said at once.
        System.clearProperty(Invite.PROPERTY);
        Shots.invite("en_us", said::add);
        assertEquals(2, said.size());
    }
}
