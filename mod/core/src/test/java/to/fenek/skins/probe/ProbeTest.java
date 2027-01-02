package to.fenek.skins.probe;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class ProbeTest {
    private static final String RUN = "0b3c4f8e-2d1a-4c5b-9e7f-112233445566";

    // A pretend game: the screen on the client (before 26.x) or in its GUI (26.x).
    static class Screen {}

    static class Title extends Screen {}

    static class Other extends Screen {}

    static class Overlay {}

    static class Client {
        Screen screen;
        Overlay overlay;
        String name = "not a screen";
    }

    static class Gui {
        Screen screen;
        Overlay overlay;
    }

    static class NewClient {
        final Gui gui = new Gui();
        final Object window = new Object();
    }

    static class TwoScreens {
        Screen screen;
        Screen last;
    }

    @Test
    void onlyTheLaunchersOwnFileIsTaken(@TempDir Path dir) throws IOException {
        Path run = Files.createDirectories(dir.resolve("runs").resolve(RUN));
        Path good = run.resolve("probe");
        assertEquals(good, Probe.target(good.toString()));
        Files.write(good, new byte[] {1});
        assertEquals(good, Probe.target(good.toString()), "a plain file there is replaced");

        assertNull(Probe.target(null));
        assertNull(Probe.target(""));
        assertNull(Probe.target("probe"));
        assertNull(Probe.target("runs/" + RUN + "/probe"));
        assertNull(Probe.target(run.resolve("other").toString()));
        assertNull(Probe.target(run.resolve("..").resolve(RUN).resolve("probe").toString()));
        assertNull(Probe.target(dir.resolve("logs").resolve(RUN).resolve("probe").toString()));
        assertNull(Probe.target(dir.resolve("runs").resolve("not-a-run").resolve("probe").toString()));
        assertNull(Probe.target(dir.resolve("runs").resolve(RUN.toUpperCase()).resolve("probe").toString()));
        assertNull(Probe.target(dir.resolve("runs").resolve("0b3c4f8e-2d1a-4c5b-9e7f-112233445567").resolve("probe")
            .toString()), "a run folder that is not there");
        assertNull(Probe.target(good + "\0"));
        StringBuilder long_ = new StringBuilder(dir.toString());
        while (long_.length() <= 4096) {
            long_.append("/a");
        }
        assertNull(Probe.target(long_.toString()));

        Files.delete(good);
        Files.createDirectory(good);
        assertNull(Probe.target(good.toString()), "a folder in its place");
    }

    @Test
    void aLinkIsNotFollowed(@TempDir Path dir) throws IOException {
        Path runs = Files.createDirectories(dir.resolve("runs"));
        Path elsewhere = Files.createDirectories(dir.resolve("elsewhere"));
        try {
            Files.createSymbolicLink(runs.resolve(RUN), elsewhere);
        } catch (UnsupportedOperationException | IOException e) {
            return; // No links here (Windows without the right).
        }
        assertNull(Probe.target(runs.resolve(RUN).resolve("probe").toString()));
        Path real = Files.createDirectories(runs.resolve("1b3c4f8e-2d1a-4c5b-9e7f-112233445566"));
        Path target = dir.resolve("secret");
        Files.write(target, "keep".getBytes(StandardCharsets.US_ASCII));
        Files.createSymbolicLink(real.resolve("probe"), target);
        assertNull(Probe.target(real.resolve("probe").toString()));
    }

    @Test
    void theMenuIsFoundOnTheClientAndInItsGui() throws ReflectiveOperationException {
        Client old = new Client();
        Probe.Watch watch = new Probe.Watch(() -> old, Screen.class, Overlay.class, new Class<?>[] {Title.class});
        assertFalse(watch.onMenu());
        old.screen = new Other();
        assertFalse(watch.onMenu());
        old.screen = new Title();
        old.overlay = new Overlay();
        assertFalse(watch.onMenu(), "still loading over the menu");
        old.overlay = null;
        assertTrue(watch.onMenu());

        NewClient client = new NewClient();
        Probe.Watch inGui = new Probe.Watch(() -> client, Screen.class, Overlay.class, new Class<?>[] {Title.class});
        assertFalse(inGui.onMenu());
        client.gui.screen = new Title();
        assertTrue(inGui.onMenu());
        client.gui.overlay = new Overlay();
        assertFalse(inGui.onMenu());

        Client noOverlay = new Client();
        noOverlay.screen = new Title();
        noOverlay.overlay = new Overlay();
        Probe.Watch before114 = new Probe.Watch(() -> noOverlay, Screen.class, null, new Class<?>[] {Title.class});
        assertTrue(before114.onMenu(), "no overlay before 1.14");

        Probe.Watch none = new Probe.Watch(() -> null, Screen.class, null, new Class<?>[] {Title.class});
        assertFalse(none.onMenu(), "no client yet");
    }

    @Test
    void twoFieldsOfOneTypeGiveNoAnswer() {
        TwoScreens two = new TwoScreens();
        Probe.Watch watch = new Probe.Watch(() -> two, Screen.class, null, new Class<?>[] {Title.class});
        assertThrows(NoSuchFieldException.class, watch::onMenu);
        Probe.Watch missing = new Probe.Watch(() -> new Object(), Screen.class, null, new Class<?>[] {Title.class});
        assertThrows(NoSuchFieldException.class, missing::onMenu);
    }

    @Test
    void theMenuMustStayBeforeItIsWritten(@TempDir Path dir) throws IOException {
        Path file = Files.createDirectories(dir.resolve("runs").resolve(RUN)).resolve("probe");
        AtomicInteger looks = new AtomicInteger();
        AtomicInteger ended = new AtomicInteger();
        // Shown, gone (a crash screen, a reload), then shown for good.
        Probe.watch(() -> {
            int n = looks.incrementAndGet();
            return n == 1 || n >= 4;
        }, file, ended::incrementAndGet, 5, 40, 10_000);
        assertEquals(1, ended.get());
        assertEquals("menu", new String(Files.readAllBytes(file), StandardCharsets.US_ASCII));
        assertFalse(Files.exists(file.resolveSibling("probe.part")));
        assertTrue(looks.get() >= 6);
    }

    @Test
    void noMenuNoFileAndAnErrorEndsTheWatch(@TempDir Path dir) throws IOException {
        Path file = Files.createDirectories(dir.resolve("runs").resolve(RUN)).resolve("probe");
        AtomicInteger ended = new AtomicInteger();
        Probe.watch(() -> false, file, ended::incrementAndGet, 1, 10, 50);
        Probe.watch(() -> {
            throw new NoSuchFieldException("gone");
        }, file, ended::incrementAndGet, 1, 10, 10_000);
        Probe.watch(() -> {
            throw new IllegalStateException("odd");
        }, file, ended::incrementAndGet, 1, 10, 10_000);
        assertEquals(0, ended.get());
        assertFalse(Files.exists(file));
    }

    @Test
    void aFileThatCannotBeWrittenEndsNothing(@TempDir Path dir) throws IOException {
        Path run = Files.createDirectories(dir.resolve("runs").resolve(RUN));
        Path file = run.resolve("probe");
        Files.createDirectory(file);
        Files.write(file.resolve("inside"), new byte[] {1});
        AtomicInteger ended = new AtomicInteger();
        Probe.watch(() -> true, file, ended::incrementAndGet, 1, 5, 10_000);
        assertEquals(0, ended.get());
        assertFalse(Files.exists(run.resolve("probe.part")));
    }

    @Test
    void withoutThePropertyNothingStarts() {
        System.clearProperty(Probe.PROPERTY);
        Probe.start(() -> {
            throw new AssertionError("the client is never asked for");
        }, Screen.class, Overlay.class, Title.class);
    }

    @Test
    void theWorldsSecondsAreTakenOnlyInBounds() {
        assertEquals(120, Probe.worldSeconds("120"));
        assertEquals(Probe.WORLD_MIN, Probe.worldSeconds("10"));
        assertEquals(Probe.WORLD_MAX, Probe.worldSeconds("1800"));
        for (String bad : new String[] {null, "", "9", "1801", "-5", "+60", "60s", " 60", "0060x", "99999", "\u0660"}) {
            assertEquals(0, Probe.worldSeconds(bad), String.valueOf(bad));
        }
    }

    @Test
    void theWorldIsWrittenAfterItsTicks(@TempDir Path dir) throws IOException {
        Path file = Files.createDirectories(dir.resolve("runs").resolve(RUN)).resolve("probe");
        AtomicInteger looks = new AtomicInteger();
        AtomicInteger ended = new AtomicInteger();
        // No world, then a world, then a new server that starts over, then 100 ticks.
        long[] counts = {-1, -1, 500, 540, 3, 40, 80, 103, 104};
        Probe.played(() -> counts[Math.min(looks.getAndIncrement(), counts.length - 1)], file,
            ended::incrementAndGet, 100, 1, 10_000);
        assertEquals(1, ended.get());
        assertEquals(8, looks.get());
        assertEquals("world", new String(Files.readAllBytes(file), StandardCharsets.US_ASCII));
    }

    @Test
    void aPausedOrGoneWorldWritesNothing(@TempDir Path dir) throws IOException {
        Path file = Files.createDirectories(dir.resolve("runs").resolve(RUN)).resolve("probe");
        AtomicInteger ended = new AtomicInteger();
        Probe.played(() -> 7, file, ended::incrementAndGet, 100, 1, 50);
        Probe.played(() -> -1, file, ended::incrementAndGet, 100, 1, 50);
        Probe.played(() -> {
            throw new IllegalStateException("gone");
        }, file, ended::incrementAndGet, 100, 1, 10_000);
        assertEquals(0, ended.get());
        assertFalse(Files.exists(file));
    }

    @Test
    void theOpenScreenIsFoundWhereTheClientKeepsIt() {
        Client old = new Client();
        old.screen = new Title();
        assertSame(old.screen, Probe.held(old, Screen.class));
        NewClient now = new NewClient();
        assertNull(Probe.held(now, Screen.class));
        now.gui.screen = new Other();
        assertSame(now.gui.screen, Probe.held(now, Screen.class));
        assertNull(Probe.held(new TwoScreens(), Screen.class), "two fields of one type say nothing");
        assertNull(Probe.held(null, Screen.class));
        assertNull(Probe.held(old, null));
    }

    @Test
    void theWorldToOpenIsAPlainName() {
        assertEquals("launcher-culprit-search", Probe.folder("launcher-culprit-search"));
        for (String bad : new String[] {null, "", ".", "..", "a/b", "a\\b", "My World", "a\0", "A", "\u0430"}) {
            assertNull(Probe.folder(bad), String.valueOf(bad));
        }
        assertNull(Probe.folder(new String(new char[65]).replace('\0', 'a')));
    }

    public static class Settings {}

    /** 1.14 to 1.15.2. */
    public static class Named {
        String opened;

        public void select(String folder, String name, Settings settings) {
            assertNull(settings);
            opened = folder + "|" + name;
        }

        void chat(String text) {
            throw new AssertionError("not the way to open a world");
        }
    }

    /** 1.16 to 1.18.2, with a mod's own mixed-in method beside the game's. */
    public static class Plain {
        String opened;

        public void load(String folder) {
            opened = folder;
        }

        public void handler$mod(String text) {
            throw new AssertionError("a mod's method");
        }

        private void chat(String text) {
            throw new AssertionError("not the way to open a world");
        }

        public String title() {
            return "";
        }
    }

    /** 1.19 to 1.20.1. */
    public static class Flows {
        static String opened;

        public void load(Screen back, String folder) {
            assertNull(back);
            opened = folder;
        }

        public void backup(Screen back, String folder, boolean custom) {
            throw new AssertionError("not the way to open a world");
        }
    }

    public static class Making {
        public Flows flows() {
            return new Flows();
        }

        public Settings settings() {
            throw new AssertionError("asked for nothing");
        }
    }

    public static class Broken {
        public void load(String folder) {
            throw new IllegalStateException(folder);
        }
    }

    public static class TwoWays extends Plain {
        public void one(String text) {}

        public void two(String text) {}
    }

    @Test
    void aWorldIsOpenedByTheShapeOfTheCall() throws ReflectiveOperationException {
        Named named = new Named();
        WorldOpener.open(named, Screen.class, "copy");
        assertEquals("copy|copy", named.opened);
        Plain plain = new Plain();
        WorldOpener.open(plain, Screen.class, "copy");
        assertEquals("copy", plain.opened);
        WorldOpener.open(new Making(), Screen.class, "copy");
        assertEquals("copy", Flows.opened);
        assertThrows(NoSuchMethodException.class, () -> WorldOpener.open(new TwoWays(), Screen.class, "copy"));
        assertThrows(NoSuchMethodException.class, () -> WorldOpener.open(new Object(), Screen.class, "copy"));
        assertThrows(IllegalStateException.class, () -> WorldOpener.open(new Broken(), Screen.class, "copy"));
    }
}
