package to.fenek.skins.invite;

import static to.fenek.skins.invite.Marks.ascii;
import static to.fenek.skins.invite.Marks.handshake;
import static to.fenek.skins.invite.Marks.join;
import static to.fenek.skins.invite.Marks.line;
import static to.fenek.skins.invite.Marks.login;
import static to.fenek.skins.invite.Marks.nonce;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.util.Arrays;
import java.util.Collections;
import java.util.Random;
import org.junit.jupiter.api.Test;

class EntryTest {
    private static final long NOW = 1_800_000_000_000L;
    private final Entry.Terms terms = Marks.terms("Friend", "Other_2");

    /** What the gate decides on these bytes: the nick and where the game's bytes start, or a refusal. */
    private String verdict(byte[] bytes, Entry.Nonces nonces) {
        int[] end = new int[1];
        String nick = Entry.line(bytes, bytes.length, terms, nonces, NOW, end);
        if (nick == null) {
            return end[0] == Entry.MORE ? "more" : "refused";
        }
        int game = Entry.game(bytes, end[0], bytes.length, nick);
        return game == Entry.MORE ? "more" : game == Entry.REFUSED ? "refused" : nick + "@" + end[0];
    }

    private String verdict(byte[] bytes) {
        return verdict(bytes, new Entry.Nonces());
    }

    private static String zeros(int count) {
        char[] chars = new char[count];
        Arrays.fill(chars, '0');
        return new String(chars);
    }

    @Test
    void aGuestPassesAndTheGameGetsWhatFollowsTheLine() {
        String line = line("Friend", NOW);
        byte[] bytes = join(ascii(line), handshake(774, "127.0.0.1\0FML3\0", 25565, 2), login("Friend", 16));
        assertEquals("Friend@" + line.length(), verdict(bytes));
    }

    @Test
    void everyCutBeforeTheEndAsksForMore() {
        String line = line("Friend", NOW);
        byte[] bytes = join(ascii(line), handshake(5, "localhost", 25565, 2), login("Friend", 0));
        for (int cut = 0; cut < bytes.length; cut++) {
            Entry.Nonces nonces = new Entry.Nonces();
            byte[] part = Arrays.copyOf(bytes, cut);
            int[] end = new int[1];
            String nick = Entry.line(part, cut, terms, nonces, NOW, end);
            if (nick == null) {
                assertEquals(Entry.MORE, end[0], "cut at " + cut);
                continue;
            }
            assertEquals(Entry.MORE, Entry.game(part, end[0], cut, nick), "cut at " + cut);
        }
    }

    @Test
    void theLauncherPingsWithAStar() {
        byte[] bytes = join(ascii(line("*", NOW)), handshake(774, "127.0.0.1", 1, 1));
        assertTrue(verdict(bytes).startsWith("*@"));
        // A star never logs in, a guest never only pings.
        assertEquals("refused", verdict(join(ascii(line("*", NOW)), handshake(774, "x", 1, 2), login("Friend", 0))));
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW)), handshake(774, "x", 1, 1))));
    }

    @Test
    void theLoginMustBeTheMarksNick() {
        String line = line("Friend", NOW);
        assertEquals("refused", verdict(join(ascii(line), handshake(774, "x", 1, 2), login("Other_2", 0))));
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW)), handshake(774, "x", 1, 2), login("friend", 0))));
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW)), handshake(774, "x", 1, 2), login("Friend2", 0))));
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW)), handshake(774, "x", 1, 2), login("Frien", 0))));
    }

    @Test
    void onlyTheCommandsGuestsAndNeverTheHost() {
        assertEquals("refused", verdict(join(ascii(line("Stranger", NOW)), handshake(774, "x", 1, 2), login("Stranger", 0))));
        Entry.Terms withHost = new Entry.Terms(Marks.KEY, Collections.singleton("host"), "Host");
        int[] end = new int[1];
        byte[] bytes = join(ascii(line("host", NOW)), handshake(774, "x", 1, 2), login("host", 0));
        assertNull(Entry.line(bytes, bytes.length, withHost, new Entry.Nonces(), NOW, end));
        assertEquals(Entry.REFUSED, end[0]);
        // The host's name in other letters is still the host.
        Entry.Terms mixed = new Entry.Terms(Marks.KEY, Collections.singleton("hOsT"), "Host");
        bytes = join(ascii(line("hOsT", NOW)), handshake(774, "x", 1, 2), login("hOsT", 0));
        assertNull(Entry.line(bytes, bytes.length, mixed, new Entry.Nonces(), NOW, end));
        // With the host unknown no guest comes in, since any of them could be the host.
        Entry.Terms unknown = new Entry.Terms(Marks.KEY, Collections.singleton("Friend"), null);
        bytes = join(ascii(line("Friend", NOW)), handshake(774, "x", 1, 2), login("Friend", 0));
        assertNull(Entry.line(bytes, bytes.length, unknown, new Entry.Nonces(), NOW, end));
        assertEquals(Entry.REFUSED, end[0]);
    }

    @Test
    void aForgedOrStaleMarkIsRefused() {
        String nonce = nonce();
        byte[] game = join(handshake(774, "x", 1, 2), login("Friend", 0));
        byte[] otherKey = new byte[32];
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW + 30_000, nonce, otherKey)), game)));
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW, nonce(), Marks.KEY)), game)), "expired now");
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW - 1, nonce(), Marks.KEY)), game)));
        assertEquals("refused", verdict(join(ascii(line("Friend", NOW + 60_001, nonce(), Marks.KEY)), game)), "too far ahead");
        assertTrue(verdict(join(ascii(line("Friend", NOW + 60_000, nonce(), Marks.KEY)), game)).startsWith("Friend@"));
        // The mac covers the nick: another nick with the same mac fails.
        String good = line("Friend", NOW);
        String swapped = good.replace("lnch1 Friend ", "lnch1 Other_2 ");
        assertEquals("refused", verdict(join(ascii(swapped), handshake(774, "x", 1, 2), login("Other_2", 0))));
        // A key of no command lets nothing in.
        Entry.Terms closed = new Entry.Terms(null, Collections.singleton("Friend"), "Host");
        byte[] bytes = join(ascii(good), game);
        int[] end = new int[1];
        assertNull(Entry.line(bytes, bytes.length, closed, new Entry.Nonces(), NOW, end));
    }

    @Test
    void aNonceIsTakenOnce() {
        Entry.Nonces nonces = new Entry.Nonces();
        byte[] bytes = join(ascii(line("Friend", NOW)), handshake(774, "x", 1, 2), login("Friend", 0));
        assertTrue(verdict(bytes, nonces).startsWith("Friend@"));
        assertEquals("refused", verdict(bytes, nonces));
    }

    @Test
    void aFullNonceTableRefusesRatherThanForgets() {
        Entry.Nonces nonces = new Entry.Nonces();
        for (int i = 0; i < Entry.Nonces.MAX; i++) {
            assertTrue(nonces.take(nonce(), NOW + 30_000, NOW));
        }
        assertFalse(nonces.take(nonce(), NOW + 30_000, NOW));
        // Once they expire there is room again.
        assertTrue(nonces.take(nonce(), NOW + 90_000, NOW + 30_000));
    }

    @Test
    void theLineIsStrict() {
        byte[] game = join(handshake(774, "x", 1, 2), login("Friend", 0));
        String good = line("Friend", NOW);
        String[] bad = {
            good.replace("lnch1", "lnch2"),
            good.replace("lnch1 ", "lnch1  "),
            " " + good,
            good.replace("\n", " \n"),
            good.replace("\n", "\r\n"),
            good.toUpperCase(),
            good.replace(" Friend ", " Friénd "),
            good.replace(" Friend ", " Friend\0 "),
            "lnch1 Friend " + (NOW + 1000) + "\n",
            "lnch1 Friend -1 " + nonce() + " " + zeros(64) + "\n",
            "lnch1 Friend +" + (NOW + 1000) + " " + nonce() + " " + zeros(64) + "\n",
            "\n",
        };
        for (String line : bad) {
            byte[] bytes = join(line.getBytes(java.nio.charset.StandardCharsets.ISO_8859_1), game);
            assertEquals("refused", verdict(bytes), line);
        }
        // No newline in the first 160 bytes is a refusal, not a wait.
        byte[] longLine = new byte[Entry.MAX_LINE];
        Arrays.fill(longLine, (byte) 'a');
        System.arraycopy(ascii("lnch1 "), 0, longLine, 0, 6);
        assertEquals("refused", verdict(longLine));
        assertEquals("more", verdict(Arrays.copyOf(longLine, Entry.MAX_LINE - 1)));
        // What does not start as a mark is refused at its first wrong byte.
        assertEquals("refused", verdict(ascii("G")));
        assertEquals("refused", verdict(ascii("lnch2")));
        assertEquals("more", verdict(ascii("lnch")));
        assertEquals("more", verdict(new byte[0]));
    }

    @Test
    void theGamesBytesAreStrictToo() {
        String nick = "Friend";
        byte[] line = ascii(line(nick, NOW));
        // Transfer (1.20.5) and other intents, a handshake with bytes left over, an empty or huge packet.
        assertEquals("refused", verdict(join(line, handshake(774, "x", 1, 3), login(nick, 0))));
        assertEquals("refused", verdict(join(line, handshake(774, "x", 1, 0), login(nick, 0))));
        assertEquals("refused", verdict(join(line, Marks.packet(new byte[] {0, 5, 1, 'x', 0, 1, 2, 9}), login(nick, 0))));
        assertEquals("refused", verdict(join(line, new byte[] {0})));
        assertEquals("refused", verdict(join(line, new byte[] {(byte) 0xff, (byte) 0xff, (byte) 0xff, 1})));
        assertEquals("more", verdict(join(line, new byte[] {(byte) 0xfe, 1})), "a legacy ping could be a long packet");
        assertEquals("refused", verdict(join(line, new byte[] {(byte) 0xfe, 1, (byte) 0xfa}, new byte[300])), "until it is not");
        assertEquals("refused", verdict(join(line, Marks.packet(new byte[] {1, 5}))), "another packet first");
        byte[] bigAddress = new byte[300];
        Arrays.fill(bigAddress, (byte) 'a');
        assertEquals("refused", verdict(join(line, handshake(774, new String(bigAddress, java.nio.charset.StandardCharsets.US_ASCII)
                + new String(bigAddress, java.nio.charset.StandardCharsets.US_ASCII)
                + new String(bigAddress, java.nio.charset.StandardCharsets.US_ASCII), 1, 2), login(nick, 0))));
        // A Login Start of another packet id.
        byte[] other = Marks.packet(join(new byte[] {2, 6}, ascii(nick)));
        assertEquals("refused", verdict(join(line, handshake(774, "x", 1, 2), other)));
    }

    @Test
    void junkNeverThrowsAndNeverPasses() {
        Random random = new Random(1);
        for (int round = 0; round < 20_000; round++) {
            byte[] bytes = new byte[random.nextInt(400)];
            random.nextBytes(bytes);
            if (round % 2 == 0) {
                // Junk after a good line.
                bytes = join(ascii(line("Friend", NOW)), bytes);
            }
            String verdict = verdict(bytes);
            assertTrue(verdict.equals("more") || verdict.equals("refused") || verdict.startsWith("Friend@"), verdict);
        }
    }
}
