package to.fenek.gametest.core;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.Inet4Address;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.NetworkInterface;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.nio.charset.StandardCharsets;
import java.nio.file.AccessDeniedException;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.security.GeneralSecurityException;
import java.security.SecureRandom;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.Enumeration;
import java.util.List;
import java.util.Locale;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.zip.DataFormatException;
import java.util.zip.Inflater;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * The second player of the invite door: plays the launcher's part through the
 * exchange folder ({@code -Dfenekskins.share}, request.json in, game.json out) and the
 * tunnel's part on the socket, with plain sockets and no game class, so the same check runs
 * in every release. It saves the world with its saving held, as the launcher does first,
 * opens the door, asks the game for its status through it, logs a guest in (the game must
 * not ask Mojang about them, and game.json must list them), knocks with the wrong marks and
 * closes the door again. Runs on its own thread; {@link #result} is read at the end. Public
 * for the skins core's test, which plays it against the door on real sockets.
 */
public final class Visitor implements Runnable {
    static final String PROPERTY = "fenekskins.share";
    public static final String GUEST = "GT_Guest";
    /** A nick that never came through the door: the rights check's control. */
    public static final String OTHER = "GT_Other";
    /** What the game sends in a login, beside a refusal (0), Mojang's question (1) and a welcome (2). */
    private static final int COMPRESSION = 3;
    static final int QUESTION = 4;
    private static final int MAX_QUESTIONS = 32;
    private static final int MAX_PACKET = 1024 * 1024;
    private static final long WAIT_MS = 90_000;
    private static final int READ_MS = 5_000;
    /** request.json's rename, refused while the mod reads it: tried this often, this far apart. */
    private static final int MOVE_TRIES = 20;
    private static final long MOVE_PAUSE_MS = 50;
    private static final Pattern NUMBER = Pattern.compile("\"(done|saved)\":(\\d+)");
    private static final Pattern PORT = Pattern.compile("\"open\":\\{\"port\":(\\d+)\\}");
    private static final Pattern ERROR = Pattern.compile("\"error\":(null|\"([a-z_]{1,16})\")");
    private static final Pattern HOST = Pattern.compile("\"host\":\"([A-Za-z0-9_]{1,16})\"");
    private static final Pattern PLAYERS = Pattern.compile("\"players\":\\[([^\\]]*)\\]");
    private static final Pattern FOLDER = Pattern.compile("\"world\":\\{\"folder\":\"((?:[^\"\\\\]|\\\\.)*)\"");
    private static final Pattern PROTOCOL = Pattern.compile("\"protocol\":(\\d+)");
    private static final Pattern FML = Pattern.compile("\"fmlNetworkVersion\":(\\d+)");

    private final File folder;
    private final byte[] key = new byte[32];
    private final SecureRandom random = new SecureRandom();
    private final List<String> failed = Collections.synchronizedList(new ArrayList<String>());
    private final List<String> passed = Collections.synchronizedList(new ArrayList<String>());
    /** The rights check, asked here and answered by the bot on the game's thread. */
    private volatile boolean rightsAsked;
    private volatile boolean rightsAnswered;
    private volatile int[] rights;
    private volatile boolean done;

    public Visitor(File folder) {
        this.folder = folder;
        random.nextBytes(key);
    }

    /** The exchange folder the test gave the game, or null when this run has no door to check. */
    static File folder() {
        String path = System.getProperty(PROPERTY);
        return path == null || path.trim().isEmpty() ? null : new File(path.trim());
    }

    static void start(Visitor visitor) {
        Thread thread = new Thread(visitor, "gametest invite");
        thread.setDaemon(true);
        thread.start();
    }

    /** Null while it still runs; else an empty string when every part passed, or what failed. */
    public String result() {
        if (!done) {
            return null;
        }
        synchronized (failed) {
            return String.join("; ", failed);
        }
    }

    public String passedParts() {
        synchronized (passed) {
            return String.join(", ", passed);
        }
    }

    @Override
    public void run() {
        try {
            visit();
        } catch (IOException | GeneralSecurityException | RuntimeException e) {
            failed.add("stopped: " + e.getClass().getSimpleName());
        } finally {
            done = true;
        }
    }

    private void visit() throws IOException, GeneralSecurityException {
        State world = await(s -> s.folder != null && s.host != null, "the world and its host in game.json");
        if (world == null) {
            return;
        }
        String host = world.host;

        // As the launcher starts: the world saved, its saving held while the tunnel comes up.
        request(1, world.folder, true, true, false);
        State saved = await(s -> s.done >= 1 && (s.saved >= 1 || s.error != null), "the world to save");
        if (saved == null) {
            return;
        }
        if (saved.error != null) {
            failed.add("saving failed: " + saved.error);
            return;
        }
        passed.add("save");

        request(2, world.folder, false, false, true);
        State open = await(s -> s.done >= 2 && (s.port > 0 || s.error != null), "the door to open");
        if (open == null) {
            return;
        }
        if (open.port <= 0) {
            failed.add("the door stayed shut: " + open.error);
            return;
        }
        int port = open.port;
        passed.add("open");

        // The status as the launcher reads it, through a mark of its own.
        String status = status(port);
        int version = protocol(status);
        if (version < 0) {
            failed.add("no status through the door");
            return;
        }
        passed.add("status");
        String address = "127.0.0.1" + marker(status);

        // A guest gets in without Mojang: the game's first answer is no encryption request,
        // and game.json lists them while they are in.
        try (Socket guest = socket(port)) {
            int answer = first(guest, join(mark(GUEST, now() + 30_000, key), handshake(version, address, port, 2),
                    login(version, GUEST)));
            if (answer == 1) {
                failed.add("the guest was sent to Mojang");
            } else if (answer == 2 || answer == 3 || answer == 4) {
                passed.add("guest");
                if (await(s -> s.players.contains("\"" + GUEST + "\""), "the guest in game.json") != null) {
                    passed.add("players");
                    checkRights();
                }
            } else {
                failed.add("the guest got " + (answer < 0 ? "no answer" : "packet " + answer));
            }
        }

        // Every wrong knock is closed without a byte.
        byte[] game = join(handshake(version, address, port, 2), login(version, GUEST));
        knock(port, "no mark", game);
        knock(port, "a stranger", join(mark("GT_Stranger", now() + 30_000, key),
                handshake(version, address, port, 2), login(version, "GT_Stranger")));
        knock(port, "the host's nick", join(mark(host, now() + 30_000, key),
                handshake(version, address, port, 2), login(version, host)));
        knock(port, "another name", join(mark(GUEST, now() + 30_000, key),
                handshake(version, address, port, 2), login(version, "GT_Other")));
        knock(port, "a stale mark", join(mark(GUEST, now() - 1_000, key), game));
        byte[] wrong = key.clone();
        wrong[0] ^= 1;
        knock(port, "a wrong key", join(mark(GUEST, now() + 30_000, wrong), game));
        byte[] once = mark(GUEST, now() + 30_000, key);
        try (Socket first = socket(port)) {
            first(first, join(once, game));
        }
        knock(port, "a mark used twice", join(once, game));
        knock(port, "a ping as a guest", join(mark(GUEST, now() + 30_000, key), handshake(version, address, port, 1),
                new byte[] {1, 0}));
        outside(port);

        request(3, world.folder, false, false, false);
        State shut = await(s -> s.done >= 3 && s.port <= 0, "the door to close");
        if (shut != null) {
            String left = left(port, game);
            if (left == null) {
                passed.add("close");
            } else {
                failed.add("the port still listens after closing: " + left);
            }
        }
    }

    /**
     * What still takes connections on a shut door's port, in fixed words, or null when nothing
     * does: whether the game answers a login there (a listener without the gate), whether the
     * door was opened again on the same port, and whether the port goes on its own.
     */
    private String left(int port, byte[] game) throws IOException {
        InetAddress loopback = InetAddress.getByName("127.0.0.1");
        long start = System.currentTimeMillis();
        if (!connects(loopback, port)) {
            return null;
        }
        StringBuilder what = new StringBuilder("taken");
        try (Socket late = socket(port)) {
            late.getOutputStream().write(game);
            late.getOutputStream().flush();
            what.append(late.getInputStream().read() >= 0 ? ", the game answered a login" : ", closed without a byte");
        } catch (SocketTimeoutException e) {
            what.append(", kept waiting");
        } catch (IOException e) {
            what.append(", reset");
        }
        State now = read();
        if (now != null && now.port == port) {
            what.append(", the door is open on it again");
        }
        while (System.currentTimeMillis() - start < 10_000) {
            try {
                Thread.sleep(250);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                break;
            }
            if (!connects(loopback, port)) {
                return what.append(", gone after ").append(System.currentTimeMillis() - start).append(" ms").toString();
            }
        }
        return what.append(", still there after 10 s").toString();
    }

    /**
     * While the guest is in: no rights for them, however the server would give them, as an
     * operator or with commands allowed for every player; the control nick gets them.
     */
    private void checkRights() {
        rightsAsked = true;
        long until = System.currentTimeMillis() + WAIT_MS;
        while (!rightsAnswered && System.currentTimeMillis() < until) {
            try {
                Thread.sleep(100);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                break;
            }
        }
        int[] levels = rights;
        if (levels == null || levels.length != 4) {
            failed.add("no rights check");
        } else if (levels[0] != 0 || levels[2] != 0) {
            failed.add("the guest got rights: " + levels[0] + " as an operator, " + levels[2] + " with commands for all");
        } else if (levels[1] <= 0 || levels[3] <= 0) {
            failed.add("the rights check proves nothing: the control got " + levels[1] + " and " + levels[3]);
        } else {
            passed.add("rights");
        }
    }

    /** Whether the rights check waits for its answer. */
    public boolean rightsAsked() {
        return rightsAsked && !rightsAnswered;
    }

    /** The levels the game gave (Bot asks its Game#rights) for the guest and the control, in its order. */
    public void answer(int[] levels) {
        rights = levels == null ? null : levels.clone();
        rightsAnswered = true;
    }

    // The launcher's side: request.json in, game.json out.

    private void request(int seq, String world, boolean save, boolean hold, boolean open) throws IOException {
        StringBuilder text = new StringBuilder("{\"v\":1,\"seq\":").append(seq).append(",\"folder\":");
        Json.string(text, world);
        text.append(",\"save\":").append(save).append(",\"hold\":").append(hold).append(",\"open\":")
                .append(open).append(",\"nicks\":[\"").append(GUEST).append("\"]");
        if (open) {
            text.append(",\"key\":\"").append(hex(key)).append('"');
        }
        text.append('}');
        Path temp = new File(folder, "request.json.tmp").toPath();
        Files.write(temp, text.toString().getBytes(StandardCharsets.UTF_8));
        Path target = new File(folder, "request.json").toPath();
        // Java renames on Windows without POSIX semantics, so while the mod has request.json open
        // (it reads it every tick) the rename is refused («AccessDeniedException»): tried again a
        // few times. The launcher renames with Rust's std, which asks Windows for POSIX semantics.
        for (int attempt = 1; ; attempt++) {
            try {
                try {
                    Files.move(temp, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
                } catch (AtomicMoveNotSupportedException e) {
                    Files.move(temp, target, StandardCopyOption.REPLACE_EXISTING);
                }
                return;
            } catch (AccessDeniedException e) {
                if (attempt >= MOVE_TRIES) {
                    throw e;
                }
                try {
                    Thread.sleep(MOVE_PAUSE_MS);
                } catch (InterruptedException stop) {
                    Thread.currentThread().interrupt();
                    throw e;
                }
            }
        }
    }

    interface Wanted {
        boolean met(State state);
    }

    /** What game.json says: the fields the check needs, -1 or null when absent. */
    static final class State {
        long done = -1;
        long saved = -1;
        int port = -1;
        String error;
        String folder;
        String host;
        String players = "";

        static State parse(String text) {
            State state = new State();
            Matcher number = NUMBER.matcher(text);
            while (number.find()) {
                long value = Long.parseLong(number.group(2));
                if (number.group(1).equals("done")) {
                    state.done = value;
                } else {
                    state.saved = value;
                }
            }
            Matcher port = PORT.matcher(text);
            state.port = port.find() ? Integer.parseInt(port.group(1)) : -1;
            Matcher error = ERROR.matcher(text);
            state.error = error.find() ? error.group(2) : null;
            Matcher folder = FOLDER.matcher(text);
            state.folder = folder.find() ? unescape(folder.group(1)) : null;
            Matcher host = HOST.matcher(text);
            state.host = host.find() ? host.group(1) : null;
            Matcher players = PLAYERS.matcher(text);
            state.players = players.find() ? players.group(1) : "";
            return state;
        }
    }

    private State await(Wanted wanted, String what) {
        long until = System.currentTimeMillis() + WAIT_MS;
        while (System.currentTimeMillis() < until) {
            State state = read();
            if (state != null && wanted.met(state)) {
                return state;
            }
            try {
                Thread.sleep(200);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                break;
            }
        }
        failed.add("no " + what);
        return null;
    }

    private State read() {
        File file = new File(folder, "game.json");
        if (!file.isFile() || file.length() > 64 * 1024) {
            return null;
        }
        try (InputStream in = new FileInputStream(file)) {
            return State.parse(new String(readAll(in), StandardCharsets.UTF_8));
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    // The tunnel's side: a mark line, then the game's own bytes.

    private String status(int port) throws IOException, GeneralSecurityException {
        try (Socket socket = socket(port)) {
            OutputStream out = socket.getOutputStream();
            out.write(mark("*", now() + 30_000, key));
            return status(socket, port);
        }
    }

    /** The status of a world open to the network, as the game's server list asks for it. */
    static String lanStatus(InetAddress address, int port) throws IOException {
        try (Socket socket = new Socket()) {
            socket.connect(new InetSocketAddress(address, port), 5_000);
            socket.setSoTimeout(READ_MS);
            return status(socket, port);
        }
    }

    /** The protocol a status names, or -1. */
    static int protocol(String status) {
        Matcher protocol = status == null ? null : PROTOCOL.matcher(status);
        return protocol != null && protocol.find() ? Integer.parseInt(protocol.group(1)) : -1;
    }

    private static String status(Socket socket, int port) throws IOException {
        try {
            OutputStream out = socket.getOutputStream();
            out.write(join(handshake(-1, "127.0.0.1", port, 1), new byte[] {1, 0}));
            out.flush();
            InputStream in = socket.getInputStream();
            int length = varint(in);
            if (length <= 0 || length > 1 << 20) {
                return null;
            }
            byte[] body = exactly(in, length);
            int[] at = {0};
            if (varint(body, at) != 0) {
                return null;
            }
            int text = varint(body, at);
            if (text < 0 || at[0] + text > body.length) {
                return null;
            }
            return new String(body, at[0], text, StandardCharsets.UTF_8);
        } catch (SocketTimeoutException e) {
            return null;
        }
    }

    /** The id of the first packet the game answers with; -1 when it closes without one. */
    static int first(Socket socket, byte[] bytes) {
        return first(socket, bytes, -1);
    }

    /** The same; a packet of the id {@code whole} is read to its end, so the next can be. */
    private static int first(Socket socket, byte[] bytes, int whole) {
        try {
            socket.getOutputStream().write(bytes);
            socket.getOutputStream().flush();
            InputStream in = socket.getInputStream();
            int length = varint(in);
            if (length <= 0) {
                return -1;
            }
            int read = Math.min(length, 5);
            int id = exactly(in, read)[0] & 0xff;
            if (id == whole && length > read) {
                exactly(in, Math.min(length - read, MAX_PACKET));
            }
            return id;
        } catch (IOException e) {
            return -1;
        }
    }

    /**
     * The id of the packet that settles a login: Mojang's question, a refusal or a welcome; -1
     * when it closes without one. The Fabric API turns compression on, and asks its own
     * questions, before the game looks at the guest at all: those are read past, and its
     * questions answered as a game without mods does. A question before that is Forge's, and
     * is what this returns.
     */
    static int settled(Socket socket, byte[] bytes) {
        int first = first(socket, bytes, COMPRESSION);
        if (first != COMPRESSION) {
            return first;
        }
        try {
            InputStream in = socket.getInputStream();
            for (int i = 0; i < MAX_QUESTIONS; i++) {
                int length = varint(in);
                if (length <= 0 || length > MAX_PACKET) {
                    return -1;
                }
                byte[] body = unpacked(exactly(in, length));
                int[] at = {0};
                int id = varint(body, at);
                if (id != QUESTION) {
                    return id;
                }
                ByteArrayOutputStream answer = new ByteArrayOutputStream();
                // Not compressed, the answer to a question, its number, not understood.
                varint(answer, 0);
                varint(answer, 2);
                varint(answer, varint(body, at));
                answer.write(0);
                socket.getOutputStream().write(packet(answer.toByteArray()));
                socket.getOutputStream().flush();
            }
        } catch (IOException | DataFormatException e) {
            // Closed, or not the game's language.
        }
        return -1;
    }

    /** A packet's body once compression is on: its size before it, 0 for one sent as it is. */
    private static byte[] unpacked(byte[] packet) throws DataFormatException {
        int[] at = {0};
        int size = varint(packet, at);
        if (size <= 0 || size > MAX_PACKET) {
            return Arrays.copyOfRange(packet, at[0], packet.length);
        }
        Inflater inflater = new Inflater();
        try {
            inflater.setInput(packet, at[0], packet.length - at[0]);
            byte[] body = new byte[size];
            return Arrays.copyOf(body, inflater.inflate(body));
        } finally {
            inflater.end();
        }
    }

    private void knock(int port, String who, byte[] bytes) {
        Socket open;
        try {
            open = socket(port);
        } catch (IOException e) {
            // Nobody listens: the door did not refuse anyone.
            failed.add(who + " found no door");
            return;
        }
        try (Socket socket = open) {
            socket.getOutputStream().write(bytes);
            socket.getOutputStream().flush();
            int got = socket.getInputStream().read();
            if (got >= 0) {
                failed.add(who + " was answered");
                return;
            }
        } catch (SocketTimeoutException e) {
            failed.add(who + " was kept waiting");
            return;
        } catch (IOException e) {
            // Closed or reset: refused.
        }
        passed.add("refused " + who);
    }

    /** The door is on the loopback address only: from this machine's other addresses nothing answers. */
    private void outside(int port) throws IOException {
        Enumeration<NetworkInterface> interfaces = NetworkInterface.getNetworkInterfaces();
        while (interfaces != null && interfaces.hasMoreElements()) {
            NetworkInterface face = interfaces.nextElement();
            if (!face.isUp() || face.isLoopback()) {
                continue;
            }
            Enumeration<InetAddress> addresses = face.getInetAddresses();
            while (addresses.hasMoreElements()) {
                InetAddress address = addresses.nextElement();
                if (address instanceof Inet4Address && !address.isLoopbackAddress()) {
                    if (connects(address, port)) {
                        failed.add("the door answers off the loopback address");
                    } else {
                        passed.add("loopback only");
                    }
                    return;
                }
            }
        }
    }

    private static boolean connects(InetAddress address, int port) {
        try (Socket socket = new Socket()) {
            socket.connect(new InetSocketAddress(address, port), 2_000);
            return true;
        } catch (IOException e) {
            return false;
        }
    }

    private static Socket socket(int port) throws IOException {
        Socket socket = new Socket();
        socket.connect(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), port), 5_000);
        socket.setSoTimeout(READ_MS);
        return socket;
    }

    /**
     * How a modded game wants the client named in the handshake, read from its status. A Forge game
     * without it takes the guest for an unmodded client and turns it away when one of its mods needs
     * a mod channel. Forge 1.13 to 1.20.1 reads the part after the first NUL ({@code FML2}, {@code
     * FML3}), Forge from 1.20.2 any part starting {@code FORGE}; each ignores the other's.
     */
    static String marker(String status) {
        Matcher fml = FML.matcher(status);
        if (fml.find()) {
            return "\0FML" + fml.group(1) + "\0FORGE";
        }
        return status.contains("\"modinfo\"") && status.contains("\"FML\"") ? "\0FML\0" : "";
    }

    static byte[] mark(String nick, long expires, byte[] key) throws GeneralSecurityException {
        byte[] nonce = new byte[16];
        new SecureRandom().nextBytes(nonce);
        String signed = "lnch1 " + nick + " " + expires + " " + hex(nonce);
        Mac mac = Mac.getInstance("HmacSHA256");
        mac.init(new SecretKeySpec(key, "HmacSHA256"));
        String line = signed + " " + hex(mac.doFinal(signed.getBytes(StandardCharsets.US_ASCII))) + "\n";
        return line.getBytes(StandardCharsets.US_ASCII);
    }

    static byte[] handshake(int protocol, String address, int port, int next) {
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        varint(body, 0);
        varint(body, protocol);
        string(body, address);
        body.write(port >> 8 & 0xff);
        body.write(port & 0xff);
        varint(body, next);
        return packet(body.toByteArray());
    }

    /**
     * A Login Start as that release's client sends it: the name alone up to 1.18.2, then
     * with the signature and UUID flags of 1.19 to 1.20.1, then with a UUID always.
     */
    static byte[] login(int protocol, String name) {
        ByteArrayOutputStream body = new ByteArrayOutputStream();
        varint(body, 0);
        string(body, name);
        if (protocol == 759) {
            body.write(0);
        } else if (protocol == 760) {
            body.write(0);
            body.write(0);
        } else if (protocol >= 761 && protocol <= 763) {
            body.write(0);
        } else if (protocol >= 764) {
            body.write(new byte[16], 0, 16);
        }
        return packet(body.toByteArray());
    }

    static byte[] packet(byte[] body) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        varint(out, body.length);
        out.write(body, 0, body.length);
        return out.toByteArray();
    }

    private static void string(ByteArrayOutputStream out, String text) {
        byte[] bytes = text.getBytes(StandardCharsets.UTF_8);
        varint(out, bytes.length);
        out.write(bytes, 0, bytes.length);
    }

    static void varint(ByteArrayOutputStream out, int value) {
        while ((value & ~0x7f) != 0) {
            out.write(value & 0x7f | 0x80);
            value >>>= 7;
        }
        out.write(value);
    }

    private static int varint(InputStream in) throws IOException {
        int value = 0;
        for (int i = 0; i < 5; i++) {
            int b = in.read();
            if (b < 0) {
                return -1;
            }
            value |= (b & 0x7f) << 7 * i;
            if ((b & 0x80) == 0) {
                return value;
            }
        }
        return -1;
    }

    private static int varint(byte[] bytes, int[] at) {
        int value = 0;
        for (int i = 0; i < 5 && at[0] < bytes.length; i++) {
            int b = bytes[at[0]++];
            value |= (b & 0x7f) << 7 * i;
            if ((b & 0x80) == 0) {
                return value;
            }
        }
        return -1;
    }

    private static byte[] exactly(InputStream in, int length) throws IOException {
        byte[] bytes = new byte[length];
        int at = 0;
        while (at < length) {
            int got = in.read(bytes, at, length - at);
            if (got < 0) {
                throw new IOException("closed");
            }
            at += got;
        }
        return bytes;
    }

    private static byte[] readAll(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buffer = new byte[4096];
        int got;
        while ((got = in.read(buffer)) >= 0) {
            out.write(buffer, 0, got);
        }
        return out.toByteArray();
    }

    static byte[] join(byte[]... parts) {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        for (byte[] part : parts) {
            out.write(part, 0, part.length);
        }
        return out.toByteArray();
    }

    static String hex(byte[] bytes) {
        StringBuilder text = new StringBuilder();
        for (byte b : bytes) {
            text.append(String.format(Locale.ROOT, "%02x", b & 0xff));
        }
        return text.toString();
    }

    /** A JSON string's body without its escapes. */
    static String unescape(String text) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (c != '\\' || i + 1 >= text.length()) {
                out.append(c);
                continue;
            }
            char next = text.charAt(++i);
            switch (next) {
                case 'n':
                    out.append('\n');
                    break;
                case 't':
                    out.append('\t');
                    break;
                case 'r':
                    out.append('\r');
                    break;
                case 'b':
                    out.append('\b');
                    break;
                case 'f':
                    out.append('\f');
                    break;
                case 'u':
                    if (i + 4 < text.length()) {
                        out.append((char) Integer.parseInt(text.substring(i + 1, i + 5), 16));
                        i += 4;
                    }
                    break;
                default:
                    out.append(next);
                    break;
            }
        }
        return out.toString();
    }

    private static long now() {
        return System.currentTimeMillis();
    }
}
