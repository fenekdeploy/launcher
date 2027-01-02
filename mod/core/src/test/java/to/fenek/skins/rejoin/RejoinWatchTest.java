package to.fenek.skins.rejoin;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import to.fenek.skins.invite.Invite;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class RejoinWatchTest {
    private static final String LOST = "TranslatableComponent{key='disconnect.endOfStream', args=[]}";
    private static final String KICKED = "TranslatableComponent{key='multiplayer.disconnect.kicked', args=[]}";

    /** A pretend game: a screen is a word; ours are {@code say N}. */
    private static final class Pretend implements RejoinWatch.Game {
        Object screen;
        boolean world;
        String reason = LOST;
        final List<String> said = new ArrayList<>();
        final List<String> joins = new ArrayList<>();

        @Override
        public void later(Runnable task) {
            task.run();
        }

        @Override
        public Object screen() {
            return screen;
        }

        @Override
        public RejoinWatch.Kind kind(Object it) {
            return "menu".equals(it) ? RejoinWatch.Kind.MENU
                : String.valueOf(it).startsWith("lost") ? RejoinWatch.Kind.LOST : RejoinWatch.Kind.OTHER;
        }

        @Override
        public boolean inWorld() {
            return world;
        }

        @Override
        public String address() {
            return "127.0.0.1:41234";
        }

        @Override
        public String reason(Object lost) {
            return reason;
        }

        @Override
        public String lang() {
            return "en_us";
        }

        @Override
        public void show(Object next) {
            screen = next;
        }

        @Override
        public Object say(String title, String body, String button) {
            said.add(title + "|" + body);
            screen = "say " + said.size();
            return screen;
        }

        @Override
        public void join(String address) {
            joins.add(address);
            screen = "connecting";
        }
    }

    @TempDir
    Path dir;
    private String before;

    @BeforeEach
    void share() {
        before = System.getProperty(Invite.PROPERTY);
        System.setProperty(Invite.PROPERTY, dir.toString());
        Rejoin.Wait.over();
    }

    @AfterEach
    void unshare() {
        if (before == null) {
            System.clearProperty(Invite.PROPERTY);
        } else {
            System.setProperty(Invite.PROPERTY, before);
        }
        Rejoin.Wait.over();
    }

    private void word(String state) throws IOException {
        Files.write(dir.resolve(Rejoin.FILE), ("127.0.0.1:41234\n" + state + "\n").getBytes(StandardCharsets.US_ASCII));
    }

    private static void look(RejoinWatch watch, int times) {
        for (int i = 0; i < times; i++) {
            watch.look();
        }
    }

    @Test
    void aLostRoomIsWaitedForAndJoinedAgain() throws IOException {
        Pretend game = new Pretend();
        RejoinWatch watch = new RejoinWatch(game);
        word("open");
        game.world = true;
        watch.look();
        word("restarting");
        game.world = false;
        game.screen = "lost";
        look(watch, 61);
        assertTrue(game.said.size() >= 3, "told anew each second");
        assertTrue(game.said.get(0).startsWith("\u00a7f"));
        assertTrue(game.said.get(2).contains("0:0"), game.said.get(2));
        assertTrue(game.joins.isEmpty());
        word("open");
        look(watch, 20);
        assertEquals(1, game.joins.size());
        assertEquals("127.0.0.1:41234", game.joins.get(0));
        game.world = true;
        game.screen = null;
        watch.look();
        assertTrue(Files.exists(dir.resolve(Rejoin.REJOINED)));
    }

    @Test
    void aKickTheMenuAndAnotherServerAreLeftAlone() throws IOException {
        Pretend game = new Pretend();
        RejoinWatch watch = new RejoinWatch(game);
        word("away");
        game.screen = "lost before any world";
        watch.look();
        assertTrue(game.said.isEmpty());
        game.world = true;
        watch.look();
        game.world = false;
        game.reason = KICKED;
        game.screen = "lost";
        watch.look();
        assertTrue(game.said.isEmpty());
        game.reason = LOST;
        game.screen = "menu";
        watch.look();
        game.screen = "lost";
        watch.look();
        assertTrue(game.said.isEmpty(), "the player had left the room");
    }

    @Test
    void theGamesOwnScreenComesBackAndStays() throws IOException {
        Pretend game = new Pretend();
        RejoinWatch watch = new RejoinWatch(game);
        word("away");
        game.world = true;
        watch.look();
        game.world = false;
        Object lost = "lost";
        game.screen = lost;
        watch.look();
        Files.delete(dir.resolve(Rejoin.FILE));
        look(watch, Rejoin.Wait.SILENT_TICKS + 40);
        assertSame(lost, game.screen);
        word("away");
        look(watch, 5);
        assertSame(lost, game.screen);
    }

    @Test
    void onlyATranslationsOwnKeyIsRead() {
        assertEquals("disconnect.endOfStream", RejoinWatch.key(LOST));
        assertEquals("disconnect.timeout", RejoinWatch.key("translation{key='disconnect.timeout', args=[]}[style={}]"));
        assertNull(RejoinWatch.key("TextComponent{text='key='disconnect.timeout'', siblings=[]}"));
        assertNull(RejoinWatch.key("TextComponent{text='{key='disconnect.timeout''"));
        assertEquals("disconnect.lost", RejoinWatch.key("TextComponent{text='Disconnected from server', siblings=[]}"));
        assertNull(RejoinWatch.key("TextComponent{text='Disconnected for spam', siblings=[]}"));
        assertNull(RejoinWatch.key(null));
    }

    public static class Holder {
        public StringBuilder text() {
            return new StringBuilder("it");
        }

        public static StringBuilder none() {
            throw new AssertionError("a static one");
        }
    }

    public static class TwoOfThem extends Holder {
        public StringBuilder other() {
            throw new AssertionError("one of two");
        }
    }

    @Test
    void theOneMethodThatGivesATypeIsAsked() throws ReflectiveOperationException {
        assertEquals("it", RejoinWatch.given(new Holder(), StringBuilder.class).toString());
        assertNull(RejoinWatch.given(new TwoOfThem(), StringBuilder.class));
        assertNull(RejoinWatch.given(null, StringBuilder.class));
    }
}
