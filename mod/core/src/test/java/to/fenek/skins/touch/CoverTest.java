package to.fenek.skins.touch;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.ConcurrentModificationException;
import java.util.List;
import java.util.Optional;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class CoverTest {
    /** The game's two interfaces, with names of no release. */
    interface Listener {
        default boolean m1(double x, double y) {
            return false;
        }

        default void m2(double x, double y) {}

        default boolean m3(double x, double y, int button) {
            return true;
        }
    }

    interface Holder extends Listener {
        List<? extends Listener> m4();

        default Optional<Listener> m5(double x, double y) {
            for (Listener one : m4()) {
                if (one.m1(x, y)) {
                    return Optional.of(one);
                }
            }
            return Optional.empty();
        }
    }

    static Listener box(int left, int top, int width, int height) {
        return new Listener() {
            @Override
            public boolean m1(double x, double y) {
                return x >= left && y >= top && x < left + width && y < top + height;
            }
        };
    }

    static Holder menu(Listener... parts) {
        return () -> Arrays.asList(parts);
    }

    static List<Cover.Part> read(Object screen) {
        List<Cover.Part> parts = new ArrayList<>();
        Cover.read(screen, Listener.class, Holder.class, parts);
        return parts;
    }

    @Test
    void aMenusButtonsAreItsPoints() {
        String line = Cover.line(read(menu(box(0, 0, 16, 8), box(48, 16, 16, 8))), new int[] {64, 24}, false);
        assertEquals("64 24 8 c0 00 03", line);
        // A width that is no multiple of four points is filled up with nothing.
        assertEquals("48 16 8 c0 00", Cover.line(read(menu(box(0, 0, 16, 8))), new int[] {48, 16}, false));
    }

    @Test
    void aListCountsByItsRows() {
        Holder list = new Holder() {
            @Override
            public List<Listener> m4() {
                return Collections.singletonList(box(24, 8, 16, 8));
            }

            @Override
            public boolean m1(double x, double y) {
                return true;
            }
        };
        assertEquals("64 24 8 00 18 00", Cover.line(read(menu(list)), new int[] {64, 24}, false));
    }

    @Test
    void aModsMenuThatDrawsItselfIsUnknown() {
        Holder few = menu(box(0, 0, 8, 8), box(8, 0, 8, 8), new Listener() {});
        assertEquals("64 24 ?", Cover.line(read(few), new int[] {64, 24}, true));
        assertEquals("64 24 8 c0 00 00", Cover.line(read(few), new int[] {64, 24}, false));
        Holder enough = menu(box(0, 0, 8, 8), box(8, 0, 8, 8), box(8, 0, 16, 8));
        assertEquals("64 24 8 e0 00 00", Cover.line(read(enough), new int[] {64, 24}, true));
    }

    @Test
    void theLineStaysShortOnAWideScreen() {
        String line = Cover.line(read(menu(box(0, 0, 3840, 2160))), new int[] {3840, 2160}, false);
        assertTrue(line.startsWith("3840 2160 48 ffffffffffffffffffff "), line);
        assertTrue(line.length() < 2048);
        assertNull(Cover.line(read(menu()), new int[] {0, 10}, false));
        assertNull(Cover.line(read(menu()), null, false));
    }

    @Test
    void anotherShapeOfTheGamesPartsIsRefused() {
        assertThrows(LinkageError.class,
                () -> Cover.read(menu(), Listener.class, Listener.class, new ArrayList<>()));
    }

    @Test
    void theGamesOwnMenusAreKnownByTheirPackage() {
        assertTrue(Cover.foreign(menu()));
        assertFalse(Cover.foreign(new net.minecraft.OfTheGame()));
    }

    static class Player extends TouchTest.Player {
        Object screen;
        final AtomicInteger read = new AtomicInteger();

        @Override
        public Object screen() {
            return screen;
        }

        @Override
        public int[] gui() {
            return new int[] {64, 24};
        }

        @Override
        public void parts(Object of, List<Cover.Part> into) {
            read.incrementAndGet();
            Cover.read(of, Listener.class, Holder.class, into);
        }
    }

    @Test
    void theOpenMenuGoesToItsOwnFile(@TempDir Path dir) throws Exception {
        Player player = new Player();
        player.screen = menu(box(0, 0, 8, 8), box(8, 0, 8, 8), box(16, 0, 8, 8));
        Path touch = dir.resolve("touch");
        Touch.watch(new Touch.Reader(player), touch, 1, 1);
        assertEquals("64 24 8 e0 00 00\n", text(dir));
        player.screen = null;
        Touch.watch(new Touch.Reader(player), touch, 1, 1);
        assertEquals("\n", text(dir));
    }

    private static String text(Path dir) throws Exception {
        return new String(Files.readAllBytes(dir.resolve("menu")), StandardCharsets.US_ASCII);
    }

    @Test
    void anotherMenuIsReadAtOnceAndTheSameOneNowAndThen() {
        Player player = new Player();
        Touch.Reader reader = new Touch.Reader(player);
        assertEquals("", reader.menu());
        player.screen = menu(box(0, 0, 8, 8), box(8, 0, 8, 8), box(16, 0, 8, 8));
        assertEquals("64 24 8 e0 00 00", reader.menu());
        for (int i = 1; i < Touch.Reader.MENU_ROUNDS; i++) {
            reader.menu();
        }
        assertEquals(1, player.read.get());
        reader.menu();
        assertEquals(2, player.read.get());
        player.screen = menu();
        assertEquals("64 24 ?", reader.menu());
    }

    @Test
    void aMenuChangingWhileReadKeepsTheLastAnswer() {
        Player player = new Player() {
            @Override
            public void parts(Object of, List<Cover.Part> into) {
                if (read.get() == 1) {
                    read.incrementAndGet();
                    throw new ConcurrentModificationException();
                }
                super.parts(of, into);
            }
        };
        Touch.Reader reader = new Touch.Reader(player);
        player.screen = menu(box(0, 0, 8, 8), box(8, 0, 8, 8), box(16, 0, 8, 8));
        String first = reader.menu();
        player.screen = menu(box(0, 0, 8, 8), box(0, 8, 8, 8), box(0, 16, 8, 8));
        assertEquals(first, reader.menu());
        assertEquals("64 24 8 80 80 80", reader.menu());
    }
}
