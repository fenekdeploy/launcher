package to.fenek.skins.rejoin;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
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

    @Test
    void theWordsComeInTheGamesLanguage() {
        assertEquals("Мир перезапускается…", Rejoin.Text.of("ru_ru").title);
        assertEquals("The world is restarting…", Rejoin.Text.of("qq_qq").title);
        assertTrue(Rejoin.Text.of("ar_sa").menu.length() > 0);
    }
}
