package to.fenek.skins.rejoin;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import to.fenek.skins.invite.Invite;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class RejoinTest {
    @Test
    void theLaunchersWordIsALoopbackAddressAndAState() {
        Rejoin.Word open = Rejoin.parse("127.0.0.1:41234\nopen\n");
        assertEquals("127.0.0.1:41234", open.address);
        assertEquals(Rejoin.State.OPEN, open.state);
        assertEquals(Rejoin.State.RESTARTING, Rejoin.parse("\nrestarting\n").state);
        assertEquals(Rejoin.State.AWAY, Rejoin.parse("127.0.0.1:41234\naway\n").state);
        assertNull(Rejoin.parse("\nrestarting\n").address);
        assertEquals("127.0.0.1:5", Rejoin.parse("localhost:5\nclosed").address);
        // Open needs an address; anything not loopback is no word at all.
        assertSame(Rejoin.NONE, Rejoin.parse("\nopen\n"));
        assertSame(Rejoin.NONE, Rejoin.parse("evil.example.com:25565\nopen\n"));
        assertSame(Rejoin.NONE, Rejoin.parse("10.0.0.1:25565\nopen\n"));
        assertSame(Rejoin.NONE, Rejoin.parse("127.0.0.1:0\nopen\n"));
        assertSame(Rejoin.NONE, Rejoin.parse("127.0.0.1:70000\nopen\n"));
        assertSame(Rejoin.NONE, Rejoin.parse("127.0.0.1:1\njoin now\n"));
        assertSame(Rejoin.NONE, Rejoin.parse("open"));
        assertSame(Rejoin.NONE, Rejoin.parse(null));
    }

    @Test
    void onlyALostConnectionWaitsNeverAKick() {
        assertTrue(Rejoin.lostConnection("disconnect.endOfStream"));
        assertTrue(Rejoin.lostConnection("disconnect.timeout"));
        // A server process that died closes the connection without a word.
        assertTrue(Rejoin.lostConnection("multiplayer.disconnect.generic"));
        assertTrue(Rejoin.lostConnection("multiplayer.disconnect.server_shutdown"));
        assertFalse(Rejoin.lostConnection("multiplayer.disconnect.kicked"));
        assertFalse(Rejoin.lostConnection("multiplayer.disconnect.banned"));
        assertFalse(Rejoin.lostConnection("multiplayer.disconnect.not_whitelisted"));
        assertFalse(Rejoin.lostConnection(null));
    }

    @Test
    void theFileIsReadFromTheSharedFolderOnlyAndBounded(@TempDir Path dir) throws IOException {
        String before = System.getProperty(Invite.PROPERTY);
        try {
            System.clearProperty(Invite.PROPERTY);
            assertSame(Rejoin.NONE, Rejoin.word());
            System.setProperty(Invite.PROPERTY, dir.toString());
            assertSame(Rejoin.NONE, Rejoin.word());
            Files.write(dir.resolve(Rejoin.FILE), "127.0.0.1:41234\nrestarting\n".getBytes(StandardCharsets.US_ASCII));
            assertEquals(Rejoin.State.RESTARTING, Rejoin.word().state);
            assertTrue(Rejoin.ours("127.0.0.1:41234"));
            assertTrue(Rejoin.ours("localhost:41234"));
            assertFalse(Rejoin.ours("127.0.0.1:41235"));
            assertFalse(Rejoin.ours("play.example.com:41234"));
            // The host's own server moves to a new port: any loopback while it restarts.
            Files.write(dir.resolve(Rejoin.FILE), "\nrestarting\n".getBytes(StandardCharsets.US_ASCII));
            assertTrue(Rejoin.ours("127.0.0.1:30001"));
            assertFalse(Rejoin.ours("play.example.com:30001"));
            Files.write(dir.resolve(Rejoin.FILE), ("127.0.0.1:1\nopen\n" + new String(new char[100]).replace((char) 0, (char) 120)).getBytes(StandardCharsets.US_ASCII));
            assertSame(Rejoin.NONE, Rejoin.word());
            Rejoin.rejoined();
            assertTrue(Files.exists(dir.resolve(Rejoin.REJOINED)));
        } finally {
            if (before == null) {
                System.clearProperty(Invite.PROPERTY);
            } else {
                System.setProperty(Invite.PROPERTY, before);
            }
        }
    }

    /** Seconds of the wait with one word; what it said to do last, or at once when not to stay. */
    private static Rejoin.Wait.Next waits(Rejoin.Wait wait, String word, int seconds) {
        for (int tick = 0; tick < seconds * 20; tick++) {
            if (wait.looks()) {
                Rejoin.Wait.Next next = wait.next(Rejoin.parse(word));
                if (next != Rejoin.Wait.Next.STAY) {
                    return next;
                }
            }
        }
        return Rejoin.Wait.Next.STAY;
    }

    private static final String AWAY = "127.0.0.1:5\naway\n";
    private static final String OPEN = "127.0.0.1:5\nopen\n";
    private static final String RESTARTING = "127.0.0.1:5\nrestarting\n";
    private static final String CLOSED = "127.0.0.1:5\nclosed\n";

    @Test
    void aBrokenWayIsWaitedForAndTheWorldJoinedOnceItIsOpen() {
        Rejoin.Text text = Rejoin.Text.of("en_us");
        Rejoin.Wait wait = new Rejoin.Wait(text);
        assertEquals("", wait.why());
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, AWAY, 150));
        assertEquals(text.lostTitle, wait.title());
        assertEquals(text.lostWhy, wait.why());
        assertEquals("Waiting 2:30", wait.waited());
        assertEquals(Rejoin.Wait.Next.JOIN, waits(wait, OPEN, 1));
    }

    @Test
    void theReasonIsTheOneTheLauncherGives() {
        Rejoin.Text text = Rejoin.Text.of("en_us");
        Rejoin.Wait wait = new Rejoin.Wait(text);
        // Said open so far: the world is lost, and why is not known yet.
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, OPEN, 2));
        assertEquals(text.lostTitle, wait.title());
        assertEquals("", wait.why());
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, RESTARTING, 2));
        assertEquals(text.title, wait.title());
        assertEquals(text.why, wait.why());
    }

    @Test
    void openAllAlongIsTriedOnceAfterAWhile() {
        Rejoin.Wait wait = new Rejoin.Wait(Rejoin.Text.of("en_us"));
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, OPEN, 29));
        assertEquals(Rejoin.Wait.Next.JOIN, waits(wait, OPEN, 1));
    }

    @Test
    void aClosedWorldStaysClosedUnlessItsHostComesBackAtOnce() {
        Rejoin.Text text = Rejoin.Text.of("en_us");
        Rejoin.Wait soon = new Rejoin.Wait(text);
        assertEquals(Rejoin.Wait.Next.STAY, waits(soon, CLOSED, 10));
        assertEquals(text.closedTitle, soon.title());
        assertEquals("", soon.waited());
        assertEquals(Rejoin.Wait.Next.JOIN, waits(soon, OPEN, 1));
        Rejoin.Wait late = new Rejoin.Wait(text);
        assertEquals(Rejoin.Wait.Next.STAY, waits(late, CLOSED, 600));
        assertEquals(Rejoin.Wait.Next.STAY, waits(late, OPEN, 60));
        assertEquals(text.closedTitle, late.title());
    }

    @Test
    void aFailedJoinGoesOnWaitingInsteadOfStartingOver() {
        Rejoin.Wait.over();
        Rejoin.Text text = Rejoin.Text.of("en_us");
        Rejoin.Wait wait = Rejoin.Wait.of(text);
        assertEquals(Rejoin.Wait.Next.JOIN, waits(wait, OPEN, 30));
        // The join failed: the game's lost screen comes again and gets the same wait.
        assertSame(wait, Rejoin.Wait.of(text));
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, OPEN, 300));
        assertEquals(Rejoin.Wait.Next.GIVE_UP, waits(wait, OPEN, 30));
        assertNotSame(wait, Rejoin.Wait.of(text), "a wait given up is not taken again");
        Rejoin.Wait.over();
    }

    @Test
    void aBrokenWayIsJoinedOncePerBreak() {
        Rejoin.Wait.over();
        Rejoin.Wait wait = Rejoin.Wait.of(Rejoin.Text.of("en_us"));
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, AWAY, 5));
        assertEquals(Rejoin.Wait.Next.JOIN, waits(wait, OPEN, 1));
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, OPEN, 60));
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, AWAY, 5));
        assertEquals(Rejoin.Wait.Next.JOIN, waits(wait, OPEN, 1));
        Rejoin.Wait.over();
        assertNotSame(wait, Rejoin.Wait.of(Rejoin.Text.of("en_us")));
        Rejoin.Wait.over();
    }

    @Test
    void theWaitEnds() {
        assertEquals(Rejoin.Wait.Next.GIVE_UP, waits(new Rejoin.Wait(Rejoin.Text.of("en_us")), "", 30));
        Rejoin.Wait wait = new Rejoin.Wait(Rejoin.Text.of("en_us"));
        assertEquals(Rejoin.Wait.Next.STAY, waits(wait, AWAY, 359));
        assertEquals(Rejoin.Wait.Next.GIVE_UP, waits(wait, AWAY, 1));
    }

    @Test
    void theWordsComeInTheGamesLanguage() {
        assertEquals("Мир перезапускается…", Rejoin.Text.of("ru_ru").title);
        assertEquals("The world is restarting…", Rejoin.Text.of("qq_qq").title);
        assertTrue(Rejoin.Text.of("ar_sa").menu.length() > 0);
    }
}
