package to.fenek.skins.invite;

import com.google.gson.stream.JsonWriter;
import io.netty.channel.Channel;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.io.StringWriter;
import java.net.InetAddress;
import java.net.ServerSocket;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.AtomicMoveNotSupportedException;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.util.Arrays;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;

/**
 * Friends in a single-player world: the launcher's request opens a second way into
 * the world the player has open, on 127.0.0.1 only, for its tunnel. Off unless the launcher
 * names a folder for the exchange ({@code -Dfenekskins.share=<run>/share}): it writes
 * {@code request.json} ({@link Request}), this answers in {@code game.json}.
 *
 * <p>The game's hooks call the static methods here. {@link #local} is where it starts: the
 * game makes its in-memory connection when it opens a single-player world, and the hook hands
 * over that world's connection listener and the release's {@link Host}. A thread of its own
 * then reads the request four times a second. Nothing it writes or logs names a player, a key
 * or a mark.
 */
public final class Invite {
    public static final String PROPERTY = "fenekskins.share";
    /** The hooks an agent or a coremod rewrote, as system properties: the one store every class loader shares. */
    static final String HOOKED = "fenekskins.invite.hooked.";
    public static final String AUTH = "auth";
    public static final String PUBLISHED = "published";
    public static final String OP = "op";
    public static final String PERMISSIONS = "permissions";
    /** 1.7.10 to 1.13.2: a stopping server lets go of a held world's saving first. */
    public static final String STOPPING = "stopping";
    /** 1.7.10, whose server has no queue of tasks: what is to run on its thread runs after a tick. */
    public static final String TICKED = "ticked";
    static final String REQUEST = "request.json";
    static final String GAME = "game.json";
    static final long TICK_MS = 250;
    /** game.json is written at least this often, so its {@code at} shows the game is alive. */
    static final long ALIVE_MS = 5_000;
    static final int MAX_NAME = 64;
    static final String MESSAGE = "Fenek Skins: ";

    private static volatile Host host;
    /** The connection listener of the single-player world being played, and its server. */
    private static volatile Object listener;
    private static volatile Object server;
    private static volatile Door door;
    /**
     * Every guest connection the gate passed, with its nick, until the connection has closed:
     * a guest stays without rights through a closing door, whose channels close later.
     */
    static final Map<Channel, String> GUESTS = new ConcurrentHashMap<>();
    /**
     * Guests whose connection closed, with when: the game may still run what they sent last
     * on its own thread, a tick or more later, so they stay without rights a while yet.
     */
    static final Map<String, Long> LEFT = new ConcurrentHashMap<>();
    /** How long a guest who left stays without rights. */
    static final long LEFT_MS = 30_000L;
    /**
     * Ports the game listens on that no gate could be put on: every connection to one is
     * closed, until the world is left and the game shuts its listener.
     */
    static final Set<Integer> UNGATED = ConcurrentHashMap.newKeySet();
    /** The login each network thread is checking ({@link #login}). */
    private static final ThreadLocal<Object> LOGIN = new ThreadLocal<>();
    private static Thread thread;

    private Invite() {}

    /** After the game made a world's in-memory connection: this world is the one to open. */
    public static SocketAddress local(SocketAddress address, Object listener, Host host) {
        try {
            begin(listener, host);
        } catch (RuntimeException e) {
            System.err.println(MESSAGE + "invites are off (" + e.getClass().getSimpleName() + ")");
        }
        return address;
    }

    /**
     * Whether this login is to be checked with Mojang ({@code online}, the game's answer).
     * Not for a guest the gate passed; and a connection that came to the door any other way is
     * closed, so it never gets in. Nor, when the launcher asks, for a guest on the same
     * network in a world opened with "Open to LAN" ({@link Lan}).
     */
    public static boolean auth(boolean online, Object login) {
        Door door = Invite.door;
        if (!UNGATED.isEmpty()) {
            Channel channel = Reflect.channel(login);
            if (channel != null && UNGATED.contains(Door.local(channel))) {
                channel.close();
                return online;
            }
        }
        Channel channel = Reflect.channel(login);
        if (channel == null) {
            return online;
        }
        if (door != null && door.passed(channel)) {
            return false;
        }
        if (door != null && door.mine(channel)) {
            channel.close();
            return online;
        }
        Host host = Invite.host;
        Object server = Invite.server;
        if (!online || !Lan.on() || host == null || server == null) {
            return online;
        }
        return !Lan.open(login, channel, host.host(server), host.folder(server));
    }

    /** The login the game checks on this thread from now on; null once it is done. */
    public static void login(Object login) {
        if (login == null) {
            LOGIN.remove();
        } else {
            LOGIN.set(login);
        }
    }

    /**
     * {@link #auth(boolean, Object)} for the login of this thread; any other asker gets the game's
     * answer. A login that ended with an error was not taken off: the game closes its connection.
     */
    public static boolean auth(boolean online) {
        Object login = LOGIN.get();
        if (login == null) {
            return online;
        }
        Channel channel = Reflect.channel(login);
        if (channel != null && !channel.isOpen()) {
            LOGIN.remove();
            return online;
        }
        return auth(online, login);
    }

    /** The server a connection listener belongs to, or null. */
    public static Object owner(Object listener) {
        return Reflect.server(listener);
    }

    /** Whether the player is in a world of their own that the door can open for friends. */
    static boolean playable() {
        Host host = Invite.host;
        Object server = Invite.server;
        try {
            return host != null && server != null && folder(System.getProperty(PROPERTY)) != null
                    && host.ready(server) && host.hooked();
        } catch (RuntimeException | LinkageError e) {
            return false;
        }
    }

    /** While the door is open the world counts as open to the network: no pause, no second "Open to LAN". */
    public static boolean published(boolean published) {
        Door door = Invite.door;
        return published || door != null && !door.closed();
    }

    /** No operator rights for a guest who came through the door, whatever the world or the host allows. */
    public static boolean op(boolean op, String nick) {
        return op && !guest(nick);
    }

    /** No rights at all for a guest who came through the door: the release's lowest permission level. */
    public static boolean guest(String nick) {
        if (nick == null) {
            return false;
        }
        if (!GUESTS.isEmpty() && GUESTS.containsValue(nick)) {
            return true;
        }
        Long left = LEFT.isEmpty() ? null : LEFT.get(nick);
        return left != null && System.currentTimeMillis() - left < LEFT_MS;
    }

    /** A guest's connection closed: see {@link #LEFT}. */
    static void left(Channel channel) {
        String nick = GUESTS.get(channel);
        if (nick == null) {
            return;
        }
        long now = System.currentTimeMillis();
        LEFT.values().removeIf(at -> now - at >= LEFT_MS);
        // Marked as left before it stops being a guest: never a moment with neither.
        LEFT.put(nick, now);
        GUESTS.remove(channel);
    }

    /** An agent or a coremod rewrote this hook into the game ({@link #AUTH} and the others). */
    public static void hook(String kind) {
        System.setProperty(HOOKED + kind, "true");
    }

    /** Whether all these hooks were rewritten in. */
    public static boolean hooked(String... kinds) {
        for (String kind : kinds) {
            if (!"true".equals(System.getProperty(HOOKED + kind))) {
                return false;
            }
        }
        return true;
    }

    /** A nick the game could give its player; anything else means the host is unknown. */
    static boolean hostNick(String nick) {
        return nick != null && nick.matches("[A-Za-z0-9_]{1,16}");
    }

    private static synchronized void begin(Object listener, Host host) {
        Invite.host = host;
        Invite.server = Reflect.server(listener);
        Invite.listener = listener;
        Path folder = folder(System.getProperty(PROPERTY));
        if (folder != null && thread == null) {
            Loop loop = new Loop(folder);
            thread = new Thread(loop, "Fenek Skins invite");
            thread.setDaemon(true);
            thread.start();
        }
    }

    /** The exchange folder the launcher named: an absolute path to a folder that exists. */
    public static Path folder(String named) {
        if (named == null || named.isEmpty() || named.indexOf('\0') >= 0) {
            return null;
        }
        try {
            Path path = path(named);
            return path.isAbsolute() && Files.isDirectory(path) ? path : null;
        } catch (RuntimeException e) {
            return null;
        }
    }

    /**
     * The path of this name. A Windows drive path may come written as {@code \\?\C:\...} (the
     * form Windows gives a path it resolved), which Java before 21 refuses: it is read without
     * that prefix. Other {@code \\?\} forms (network shares, devices) stay as they are.
     */
    public static Path path(String named) {
        char drive = named.length() > 7 ? (char) (named.charAt(4) | 32) : 0;
        if (named.startsWith("\\\\?\\") && drive >= 'a' && drive <= 'z' && named.charAt(5) == ':'
                && named.charAt(6) == '\\') {
            return Paths.get(named.substring(4));
        }
        return Paths.get(named);
    }

    /** The thread that follows the request and the world, and writes game.json. */
    static final class Loop implements Runnable {
        private final Path folder;
        private byte[] raw;
        /** A request read and not acted on yet. */
        private Request pending;
        private long done;
        private volatile long saved;
        private String error;
        private Object doorServer;
        /** A shut door whose port still took connections: game.json shows it until the port refuses. */
        private Door closing;
        /** The server whose saving this holds off, if any. */
        private Object held;
        private String written;
        private long writtenAt;

        Loop(Path folder) {
            this.folder = folder;
        }

        @Override
        public void run() {
            boolean told = false;
            while (true) {
                try {
                    tick(System.currentTimeMillis());
                } catch (RuntimeException | LinkageError e) {
                    if (!told) {
                        System.err.println(MESSAGE + "invite check failed (" + e.getClass().getSimpleName() + ")");
                        told = true;
                    }
                }
                try {
                    Thread.sleep(TICK_MS);
                } catch (InterruptedException e) {
                    return;
                }
            }
        }

        void tick(long now) {
            Host host = Invite.host;
            Object server = Invite.server;
            Object listener = Invite.listener;
            boolean ready = host != null && server != null && host.ready(server);
            String folder = ready ? host.folder(server) : null;
            if (!Request.folder(folder)) {
                ready = false;
                folder = null;
            }
            String name = ready ? clean(host.name(server)) : null;
            String nick = ready ? host.host(server) : null;

            byte[] read = read(this.folder.resolve(REQUEST));
            if (read != null && !Arrays.equals(read, raw)) {
                raw = read;
                Request request = Request.parse(read);
                if (request != null && request.seq > done) {
                    pending = request;
                }
            }

            Door open = door;
            if (open != null && (!ready || open.closed() || doorServer != server || !hostNick(nick))) {
                shut(open);
                open = null;
            }
            if (closing != null && !Door.listening(closing.port)) {
                closing = null;
            }
            if (!ready) {
                // The world unloaded: nothing of it is held, and no request waits on it.
                held = null;
                closing = null;
                UNGATED.clear();
            } else if (held != null && held != server) {
                held = null;
            }
            if (ready && pending != null) {
                Request request = pending;
                pending = null;
                done = request.seq;
                error = act(host, server, listener, request, folder, nick);
                open = door;
            }
            if (open != null) {
                open.sweep(now);
                for (Channel channel : Reflect.connections(listener)) {
                    if (open.mine(channel) && !open.passed(channel) && !open.tracked(channel)) {
                        channel.close();
                    }
                }
            }
            if (!UNGATED.isEmpty()) {
                for (Channel channel : Reflect.connections(listener)) {
                    if (UNGATED.contains(Door.local(channel))) {
                        channel.close();
                    }
                }
            }
            write(game(now, ready ? nick : null, folder, name, open != null ? open : closing), now);
        }

        /** Shuts the door; while its port still takes connections, game.json goes on showing it. */
        private void shut(Door open) {
            boolean refused = open.close();
            door = null;
            closing = refused ? null : open;
        }

        /** Does what the request asks of this world; the error word, or null. */
        private String act(Host host, Object server, Object listener, Request request, String folder, String nick) {
            if (!request.folder.equals(folder)) {
                return "world_changed";
            }
            if (request.hold != (held == server)) {
                host.hold(server, request.hold);
                held = request.hold ? server : null;
            }
            if (request.save) {
                final long seq = request.seq;
                host.save(server, new Runnable() {
                    @Override
                    public void run() {
                        saved = seq;
                    }
                });
            }
            Door open = door;
            if (!request.open) {
                if (open != null) {
                    shut(open);
                }
                return null;
            }
            if (!hostNick(nick)) {
                // Not knowing the host, a guest could come in under the host's own name.
                if (open != null) {
                    shut(open);
                }
                return "unsupported";
            }
            Entry.Terms terms = new Entry.Terms(request.key, request.nicks, nick);
            if (open != null) {
                open.terms(terms);
                return null;
            }
            if (!host.hooked()) {
                return "unsupported";
            }
            if (host.lanMode(server)) {
                return "lan";
            }
            if (!Reflect.readable(listener)) {
                // No gate could be found for a port: the game is not asked to listen at all.
                return "unsupported";
            }
            try {
                open = Invite.open(host, server, listener, terms);
            } catch (Ungated e) {
                return "unsupported";
            }
            if (open == null) {
                return "bind";
            }
            doorServer = server;
            door = open;
            return null;
        }

        private String game(long now, String nick, String folder, String name, Door open) {
            StringWriter text = new StringWriter();
            try (JsonWriter json = new JsonWriter(text)) {
                json.beginObject();
                json.name("v").value(1);
                json.name("at").value(now);
                json.name("host");
                if (hostNick(nick)) {
                    json.value(nick);
                } else {
                    json.nullValue();
                }
                json.name("world");
                if (folder == null) {
                    json.nullValue();
                } else {
                    json.beginObject();
                    json.name("folder").value(folder);
                    json.name("name").value(name == null ? "" : name);
                    json.endObject();
                }
                json.name("open");
                if (open == null) {
                    json.nullValue();
                } else {
                    json.beginObject();
                    json.name("port").value(open.port);
                    json.endObject();
                }
                json.name("players").beginArray();
                if (open != null) {
                    for (String guest : open.guests()) {
                        json.value(guest);
                    }
                }
                json.endArray();
                json.name("done").value(done);
                json.name("saved").value(saved);
                json.name("error");
                if (error == null) {
                    json.nullValue();
                } else {
                    json.value(error);
                }
                json.endObject();
            } catch (IOException e) {
                return null;
            }
            return text.toString();
        }

        /**
         * game.json when it changed, and at least every {@link #ALIVE_MS}: to a part file
         * first (never through a link), then moved over the old one.
         */
        private void write(String game, long now) {
            if (game == null) {
                return;
            }
            String same = game.replaceFirst("\"at\":\\d+", "");
            if (same.equals(written) && now - writtenAt < ALIVE_MS) {
                return;
            }
            Path target = folder.resolve(GAME);
            Path part = folder.resolve(GAME + ".tmp");
            try {
                Files.deleteIfExists(part);
                try (OutputStream out = Files.newOutputStream(part, StandardOpenOption.CREATE_NEW,
                        StandardOpenOption.WRITE, LinkOption.NOFOLLOW_LINKS)) {
                    out.write(game.getBytes(StandardCharsets.UTF_8));
                }
                try {
                    Files.move(part, target, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
                } catch (AtomicMoveNotSupportedException e) {
                    Files.move(part, target, StandardCopyOption.REPLACE_EXISTING);
                }
                written = same;
                writtenAt = now;
            } catch (IOException e) {
                // The launcher may be reading it: written again on the next tick.
            }
        }
    }

    /** The game listened on a port but no gate could be put on it; the port is shut or tracked. */
    static final class Ungated extends Exception {
        private static final long serialVersionUID = 1L;

        Ungated() {
            super(null, null, false, false);
        }
    }

    /** The door for these terms: a random free port on 127.0.0.1, the game's listener on it, the gate. */
    static Door open(Host host, Object server, Object listener, Entry.Terms terms) throws Ungated {
        InetAddress loopback;
        try {
            loopback = InetAddress.getByName("127.0.0.1");
        } catch (IOException e) {
            return null;
        }
        for (int attempt = 0; attempt < 3; attempt++) {
            int port;
            try (ServerSocket probe = new ServerSocket(0, 1, loopback)) {
                port = probe.getLocalPort();
            } catch (IOException e) {
                continue;
            }
            try {
                host.listen(server, loopback, port);
            } catch (IOException | RuntimeException e) {
                continue;
            }
            Channel bound = Reflect.bound(listener, port);
            if (bound == null) {
                ungated(listener, port);
                throw new Ungated();
            }
            Door door = new Door(port, bound, terms);
            door.install();
            // A connection the game took before the gate was there is closed.
            for (Channel channel : Reflect.connections(listener)) {
                if (door.mine(channel) && !door.tracked(channel)) {
                    channel.close();
                }
            }
            return door;
        }
        return null;
    }

    /**
     * The game took a port where no gate is: looked for a few times more and shut when found,
     * else every connection to it is closed from now on.
     */
    private static void ungated(Object listener, int port) {
        for (int attempt = 0; attempt < 5; attempt++) {
            try {
                Thread.sleep(100);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                break;
            }
            Channel late = Reflect.bound(listener, port);
            if (late != null) {
                if (Door.shut(late, port)) {
                    return;
                }
                break;
            }
        }
        UNGATED.add(port);
        for (Channel channel : Reflect.connections(listener)) {
            if (Door.local(channel) == port) {
                channel.close();
            }
        }
        System.err.println(MESSAGE + "an invite port could not be gated");
    }

    /** The request's bytes; null if there is none, or it is no regular file or too big to be one. */
    static byte[] read(Path path) {
        return read(path, Request.MAX_BYTES);
    }

    static byte[] read(Path path, int most) {
        if (!Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) {
            return null;
        }
        try (InputStream in = Files.newInputStream(path, LinkOption.NOFOLLOW_LINKS)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] chunk = new byte[4096];
            int count;
            while ((count = in.read(chunk)) > 0) {
                out.write(chunk, 0, count);
                if (out.size() > most) {
                    return null;
                }
            }
            return out.toByteArray();
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    /** A world's name as game.json shows it: control characters out, at most {@link #MAX_NAME}. */
    static String clean(String name) {
        if (name == null) {
            return "";
        }
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < name.length() && out.length() < MAX_NAME; i++) {
            char c = name.charAt(i);
            if (!Character.isISOControl(c)) {
                out.append(c);
            }
        }
        if (out.length() > 0 && Character.isHighSurrogate(out.charAt(out.length() - 1))) {
            out.setLength(out.length() - 1);
        }
        return out.toString();
    }
}
