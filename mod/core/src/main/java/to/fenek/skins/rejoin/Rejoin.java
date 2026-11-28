package to.fenek.skins.rejoin;

import to.fenek.skins.invite.Invite;
import to.fenek.skins.texts.Words;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Locale;

/**
 * "The world is restarting": while the server of a room world with friends restarts
 * after a crash or a freeze, the game waits on a screen of its own instead of "Connection
 * lost" and joins again once the world is open.
 *
 * <p>The launcher writes {@link #FILE} in the folder it shares with the mod
 * ({@code -Dfenekskins.share}): the loopback address to join, then the room's state. The
 * game takes over only a lost connection to that address, and joins only that address and only
 * when the file says {@code open}: nothing a server says makes it join anything.
 */
public final class Rejoin {
    public static final String FILE = "rejoin.txt";
    /** Written beside it once the game joined again by itself, for the launcher's count. */
    public static final String REJOINED = "rejoined";
    /** The file is two short lines; anything longer is not the launcher's. */
    static final int MAX_FILE = 64;

    /** What the launcher says about the room. */
    public enum State {
        /** The server restarts; the room waits for it. */
        RESTARTING,
        /** The world is open again: join. */
        OPEN,
        /** The world closed. */
        CLOSED,
        /** No word, or not one of ours. */
        UNKNOWN
    }

    /** The launcher's word: the address to join (null while none) and the state. */
    public static final class Word {
        public final String address;
        public final State state;

        Word(String address, State state) {
            this.address = address;
            this.state = state;
        }
    }

    static final Word NONE = new Word(null, State.UNKNOWN);

    private Rejoin() {}

    /** What the launcher wrote now; {@link #NONE} without the shared folder or the file. */
    public static Word word() {
        Path folder = Invite.folder(System.getProperty(Invite.PROPERTY));
        if (folder == null) {
            return NONE;
        }
        try {
            return parse(read(folder.resolve(FILE)));
        } catch (IOException | RuntimeException e) {
            return NONE;
        }
    }

    /** Whether a connection lost to {@code joined} is one the launcher may bring back. */
    public static boolean ours(String joined) {
        Word word = word();
        if (joined == null || word.state == State.UNKNOWN) {
            return false;
        }
        String address = loopback(joined);
        // The host's own game joined its server, whose port goes with it.
        return address != null
                && (address.equals(word.address) || word.address == null && word.state == State.RESTARTING);
    }

    /** Tells the launcher the game joined again by itself. */
    public static void rejoined() {
        Path folder = Invite.folder(System.getProperty(Invite.PROPERTY));
        if (folder == null) {
            return;
        }
        try {
            Files.write(folder.resolve(REJOINED), new byte[0]);
        } catch (IOException | RuntimeException e) {
            // Only a count.
        }
    }

    static String read(Path path) throws IOException {
        byte[] buffer = new byte[MAX_FILE + 1];
        int length = 0;
        try (InputStream in = Files.newInputStream(path)) {
            int n;
            while (length < buffer.length && (n = in.read(buffer, length, buffer.length - length)) > 0) {
                length += n;
            }
        }
        return length > MAX_FILE ? null : new String(buffer, 0, length, StandardCharsets.US_ASCII);
    }

    static Word parse(String text) {
        if (text == null) {
            return NONE;
        }
        String[] lines = text.split("\n", -1);
        if (lines.length < 2) {
            return NONE;
        }
        String address = lines[0].trim().isEmpty() ? null : loopback(lines[0]);
        if (address == null && !lines[0].trim().isEmpty()) {
            return NONE;
        }
        State state;
        switch (lines[1].trim().toLowerCase(Locale.ROOT)) {
            case "restarting":
                state = State.RESTARTING;
                break;
            case "open":
                state = address == null ? State.UNKNOWN : State.OPEN;
                break;
            case "closed":
                state = State.CLOSED;
                break;
            default:
                state = State.UNKNOWN;
        }
        return state == State.UNKNOWN ? NONE : new Word(address, state);
    }

    /** {@code 127.0.0.1:port} when the host is 127.0.0.1 or localhost and the port a port. */
    static String loopback(String address) {
        if (address == null) {
            return null;
        }
        String value = address.trim();
        int colon = value.lastIndexOf(':');
        if (colon <= 0 || colon == value.length() - 1 || value.length() > 32) {
            return null;
        }
        String host = value.substring(0, colon).toLowerCase(Locale.ROOT);
        if (!host.equals("127.0.0.1") && !host.equals("localhost")) {
            return null;
        }
        int port;
        try {
            port = Integer.parseInt(value.substring(colon + 1));
        } catch (NumberFormatException e) {
            return null;
        }
        return port > 0 && port <= 65535 ? "127.0.0.1:" + port : null;
    }

    /**
     * Whether a reason the game gives for a lost connection is a lost connection or a server
     * that shut down, not a kick, a ban or a refusal: only then the game waits.
     */
    public static boolean lostConnection(String key) {
        if (key == null) {
            return false;
        }
        switch (key) {
            case "disconnect.endOfStream":
            case "disconnect.timeout":
            case "disconnect.genericReason":
            case "disconnect.lost":
            case "disconnect.closed":
            case "multiplayer.disconnect.generic":
            case "multiplayer.disconnect.server_shutdown":
                return true;
            default:
                return false;
        }
    }

    /** The words of the screen shown while a world restarts. */
    public static final class Text {
        public final String title;
        public final String why;
        public final String back;
        public final String waited;
        public final String closedTitle;
        public final String closed;
        public final String menu;

        private Text(String title, String why, String back, String waited, String closedTitle, String closed,
                String menu) {
            this.title = title;
            this.why = why;
            this.back = back;
            this.waited = waited;
            this.closedTitle = closedTitle;
            this.closed = closed;
            this.menu = menu;
        }

        /**
         * The words in the game's language ({@link Words}); {@link #waited} is a format for
         * the minutes and seconds.
         */
        public static Text of(String lang) {
            String waited = Words.get(lang, "rejoin.waited").replace("%", "%%").replace("{time}", "%d:%02d");
            return new Text(Words.get(lang, "rejoin.title"), Words.get(lang, "rejoin.why"),
                    Words.get(lang, "rejoin.back"), waited, Words.get(lang, "rejoin.closedTitle"),
                    Words.get(lang, "rejoin.closed"), Words.get(lang, "rejoin.menu"));
        }
    }
}
