package to.fenek.skins.touch;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import to.fenek.skins.probe.Probe;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class TouchTest {
    private static final String RUN = "0b3c4f8e-2d1a-4c5b-9e7f-112233445566";

    /** A pretend player whose answers the test sets. */
    static class Player implements Touch.Look {
        boolean water;
        boolean flying;
        boolean riding;
        boolean mob;
        final AtomicInteger flyingAsked = new AtomicInteger();

        @Override
        public boolean water() {
            return water;
        }

        @Override
        public boolean flying() {
            flyingAsked.incrementAndGet();
            return flying;
        }

        @Override
        public boolean riding() {
            return riding;
        }

        @Override
        public boolean mob() {
            return mob;
        }
    }

    @Test
    void onlyTheLaunchersOwnFileIsTaken(@TempDir Path dir) throws IOException {
        Path run = Files.createDirectories(dir.resolve("runs").resolve(RUN));
        Path good = run.resolve("touch");
        assertEquals(good, Probe.runFile(good.toString(), Touch.FILE));
        assertNull(Probe.runFile(run.resolve("probe").toString(), Touch.FILE));
        assertNull(Probe.runFile(dir.resolve("runs").resolve("not-a-run").resolve("touch").toString(), Touch.FILE));
        assertNull(Probe.runFile(run.resolve("..").resolve(RUN).resolve("touch").toString(), Touch.FILE));
        assertNull(Probe.runFile("touch", Touch.FILE));
        assertNull(Probe.runFile(null, Touch.FILE));
        Files.createDirectory(good);
        assertNull(Probe.runFile(good.toString(), Touch.FILE), "a folder there is not a file");
    }

    @Test
    void theWordsComeInTheirOwnOrder() {
        Player player = new Player();
        Touch.Reader reader = new Touch.Reader(player);
        assertEquals("", reader.line());
        player.mob = true;
        player.water = true;
        assertEquals("water mob", reader.line());
        player.flying = true;
        player.riding = true;
        assertEquals("water fly ride mob", reader.line());
    }

    @Test
    void aLookThatFailsIsAskedNoMore() {
        Player player = new Player() {
            @Override
            public boolean flying() {
                flyingAsked.incrementAndGet();
                throw new NoSuchMethodError("getAbilities");
            }
        };
        player.water = true;
        Touch.Reader reader = new Touch.Reader(player);
        assertEquals("water", reader.line());
        assertEquals("water", reader.line());
        assertEquals(1, player.flyingAsked.get());
    }

    @Test
    void theLineIsWrittenWhenItChanges(@TempDir Path dir) throws IOException {
        Path run = Files.createDirectories(dir.resolve("runs").resolve(RUN));
        Path file = run.resolve("touch");
        Player player = new Player();
        player.riding = true;
        Touch.watch(new Touch.Reader(player), file, 1, 3);
        assertEquals("ride\n", new String(Files.readAllBytes(file), StandardCharsets.US_ASCII));
        assertFalse(Files.exists(run.resolve("touch.part")));
        assertTrue(Touch.write(file, ""));
        assertEquals("\n", new String(Files.readAllBytes(file), StandardCharsets.US_ASCII));
    }

    @Test
    void theOpenContainersSlotsGoToTheirOwnFile(@TempDir Path dir) throws IOException {
        Path run = Files.createDirectories(dir.resolve("runs").resolve(RUN));
        Path file = run.resolve("touch");
        final SlotsTest.Screen chest = new SlotsTest.Screen(427, 240, false);
        Player player = new Player() {
            @Override
            public Object container() {
                return chest;
            }

            @Override
            public Class<?> containerClass() {
                return SlotsTest.Screen.class;
            }

            @Override
            public int[] gui() {
                return new int[] {427, 240};
            }

            @Override
            public int[] slots(Object container) {
                return new int[] {8, 18};
            }
        };
        Touch.watch(new Touch.Reader(player), file, 1, 2);
        assertEquals("427 240 133 55\n", new String(Files.readAllBytes(run.resolve("slots")), StandardCharsets.US_ASCII));
        assertFalse(Files.exists(run.resolve("slots.part")));
        // No container, or a look without one: an empty line.
        Touch.watch(new Touch.Reader(new Player()), file, 1, 1);
        assertEquals("\n", new String(Files.readAllBytes(run.resolve("slots")), StandardCharsets.US_ASCII));
    }

    @Test
    void aContainerLookThatFailsIsAskedNoMore() {
        final AtomicInteger asked = new AtomicInteger();
        Player player = new Player() {
            @Override
            public Object container() {
                asked.incrementAndGet();
                throw new NoSuchFieldError("menu");
            }
        };
        Touch.Reader reader = new Touch.Reader(player);
        assertEquals("", reader.slots());
        assertEquals("", reader.slots());
        assertEquals(1, asked.get());
    }

    @Test
    void aContainerChangingWhileReadIsAskedAgain() {
        final AtomicInteger asked = new AtomicInteger();
        final SlotsTest.Screen chest = new SlotsTest.Screen(427, 240, false);
        Player player = new Player() {
            @Override
            public Object container() {
                // The creative screen rebuilding its slots on a tab change, twice.
                int n = asked.incrementAndGet();
                if (n == 2 || n == 3) {
                    throw new java.util.ConcurrentModificationException();
                }
                return chest;
            }

            @Override
            public Class<?> containerClass() {
                return SlotsTest.Screen.class;
            }

            @Override
            public int[] gui() {
                return new int[] {427, 240};
            }

            @Override
            public int[] slots(Object container) {
                return new int[] {8, 18};
            }
        };
        Touch.Reader reader = new Touch.Reader(player);
        assertEquals("427 240 133 55", reader.slots());
        // While it changes, the last answer stays; then the slots come back.
        assertEquals("427 240 133 55", reader.slots());
        assertEquals("427 240 133 55", reader.slots());
        assertEquals("427 240 133 55", reader.slots());
        assertEquals(4, asked.get());
    }

    @Test
    void aContainerLookThatKeepsFailingIsGivenUp() {
        final AtomicInteger asked = new AtomicInteger();
        Player player = new Player() {
            @Override
            public Object container() {
                asked.incrementAndGet();
                throw new IllegalStateException("broken");
            }
        };
        Touch.Reader reader = new Touch.Reader(player);
        for (int i = 0; i < Touch.Reader.SLOTS_TRIES + 5; i++) {
            assertEquals("", reader.slots());
        }
        assertEquals(Touch.Reader.SLOTS_TRIES, asked.get());
    }
}
