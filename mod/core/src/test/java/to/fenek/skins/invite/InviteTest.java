package to.fenek.skins.invite;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNotSame;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assertions.fail;

import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import io.netty.bootstrap.Bootstrap;
import io.netty.bootstrap.ServerBootstrap;
import to.fenek.gametest.core.Visitor;
import io.netty.buffer.ByteBuf;
import io.netty.buffer.Unpooled;
import io.netty.channel.Channel;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.ChannelInitializer;
import io.netty.channel.EventLoopGroup;
import io.netty.channel.ServerChannel;
import io.netty.channel.local.LocalAddress;
import io.netty.channel.local.LocalServerChannel;
import io.netty.channel.nio.NioEventLoopGroup;
import io.netty.channel.socket.nio.NioDatagramChannel;
import io.netty.channel.socket.nio.NioServerSocketChannel;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.SocketTimeoutException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.RepeatedTest;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

/**
 * The door end to end on real sockets, with a stand-in for the game: a connection listener
 * whose fields have the game's shape (its server, bound channels and connections) and a
 * pipeline that records what the game would be given.
 */
class InviteTest {
    private static EventLoopGroup group;

    /** The game's server: a class of the game's own, as the listener's only such field. */
    static final class Server {
        final String folder = "New World";
    }

    /** The game's connection: holds its channel and what reached the game's handlers. */
    static final class Connection {
        final Channel channel;
        final ByteArrayOutputStream got = new ByteArrayOutputStream();
        volatile boolean answered;

        Connection(Channel channel) {
            this.channel = channel;
        }

        synchronized byte[] got() {
            return got.toByteArray();
        }
    }

    /** The game's login listener, which holds its connection. */
    static final class Login {
        final Connection connection;

        Login(Connection connection) {
            this.connection = connection;
        }
    }

    static final class Listener {
        final Server server = new Server();
        /** Whether the game answers a status request and a login, as the game test's visitor needs. */
        volatile boolean answers;
        final List<ChannelFuture> channels = Collections.synchronizedList(new ArrayList<ChannelFuture>());
        final List<Connection> connections = Collections.synchronizedList(new ArrayList<Connection>());
        /** Whether a port it listens on is kept where no list shows it, as an unknown release might. */
        volatile boolean hides;
        /** Whether a mod binds a UDP channel to the same port first, as Sable does. */
        volatile boolean datagrams;
        final ChannelFuture[] hidden = new ChannelFuture[1];

        /** As the game does when it opens a world: its in-memory channel first. */
        Listener() {
            channels.add(new ServerBootstrap().group(group).channel(LocalServerChannel.class)
                    .childHandler(new ChannelInboundHandlerAdapter()).localAddress(LocalAddress.ANY).bind()
                    .syncUninterruptibly());
        }

        void listen(InetAddress address, int port) {
            if (datagrams) {
                channels.add(new Bootstrap().group(group).channel(NioDatagramChannel.class)
                        .handler(new ChannelInboundHandlerAdapter()).localAddress(address, port).bind()
                        .syncUninterruptibly());
            }
            ChannelFuture future = new ServerBootstrap().group(group).channel(NioServerSocketChannel.class)
                    .childHandler(new ChannelInitializer<Channel>() {
                        @Override
                        protected void initChannel(Channel channel) {
                            final Connection connection = new Connection(channel);
                            connections.add(connection);
                            channel.pipeline().addLast("game", new ChannelInboundHandlerAdapter() {
                                @Override
                                public void channelRead(ChannelHandlerContext ctx, Object message) {
                                    ByteBuf buffer = (ByteBuf) message;
                                    synchronized (connection) {
                                        byte[] bytes = new byte[buffer.readableBytes()];
                                        buffer.readBytes(bytes);
                                        connection.got.write(bytes, 0, bytes.length);
                                    }
                                    buffer.release();
                                    if (answers) {
                                        byte[] answer = answer(connection);
                                        if (answer != null) {
                                            ctx.writeAndFlush(Unpooled.wrappedBuffer(answer));
                                        }
                                    }
                                }
                            });
                        }
                    }).localAddress(address, port).bind().syncUninterruptibly();
            if (hides) {
                hidden[0] = future;
            } else {
                channels.add(future);
            }
        }

        /**
         * The game's first answer once the handshake and the next packet are in: its status,
         * or for a login an encryption request when it would ask Mojang, else a login success.
         */
        static byte[] answer(Connection connection) {
            byte[] got = connection.got();
            int[] at = {0};
            int handshake = frame(got, at);
            if (handshake < 0) {
                return null;
            }
            int next = got[handshake - 1];
            at[0] = handshake;
            if (frame(got, at) < 0 || connection.answered) {
                return null;
            }
            connection.answered = true;
            if (next == 1) {
                byte[] json = "{\"version\":{\"name\":\"26.3\",\"protocol\":774}}".getBytes(StandardCharsets.UTF_8);
                ByteArrayOutputStream body = new ByteArrayOutputStream();
                body.write(0);
                Marks.varint(body, json.length);
                body.write(json, 0, json.length);
                return Marks.packet(body.toByteArray());
            }
            boolean online = Invite.auth(true, new Login(connection));
            return Marks.packet(new byte[] {(byte) (online ? 1 : 2), 0});
        }

        /** Where the length-prefixed packet at {@code at[0]} ends, or -1 when it is not all in. */
        private static int frame(byte[] bytes, int[] at) {
            int size = 0;
            for (int i = 0; i < 3 && at[0] + i < bytes.length; i++) {
                int b = bytes[at[0] + i] & 0xff;
                size |= (b & 0x7f) << 7 * i;
                if ((b & 0x80) == 0) {
                    int end = at[0] + i + 1 + size;
                    return end <= bytes.length ? end : -1;
                }
            }
            return -1;
        }

        Connection connection(int localPort, int remotePort) {
            synchronized (connections) {
                for (Connection connection : connections) {
                    InetSocketAddress local = (InetSocketAddress) connection.channel.localAddress();
                    InetSocketAddress remote = (InetSocketAddress) connection.channel.remoteAddress();
                    if (local.getPort() == localPort && remote.getPort() == remotePort) {
                        return connection;
                    }
                }
            }
            return null;
        }
    }

    static final class Game implements Host {
        final Listener listener;
        volatile boolean ready = true;
        volatile boolean lanMode;
        volatile boolean hooked = true;
        volatile String host = "Host";
        volatile int saves;
        final List<Boolean> holds = Collections.synchronizedList(new ArrayList<Boolean>());

        Game(Listener listener) {
            this.listener = listener;
        }

        @Override
        public boolean ready(Object server) {
            return ready;
        }

        @Override
        public String folder(Object server) {
            return ((Server) server).folder;
        }

        @Override
        public String name(Object server) {
            return "Мой мир";
        }

        @Override
        public String host(Object server) {
            return host;
        }

        @Override
        public void hold(Object server, boolean hold) {
            holds.add(hold);
        }

        @Override
        public boolean lanMode(Object server) {
            return lanMode;
        }

        @Override
        public void listen(Object server, InetAddress address, int port) {
            listener.listen(address, port);
        }

        @Override
        public void save(Object server, Runnable done) {
            saves++;
            done.run();
        }

        @Override
        public boolean hooked() {
            return hooked;
        }
    }

    @TempDir
    Path folder;
    private Listener listener;
    private Game game;
    private Invite.Loop loop;
    private long now;
    private final List<Socket> sockets = new ArrayList<>();

    @BeforeEach
    void setUp() {
        if (group == null) {
            group = new NioEventLoopGroup(2);
        }
        listener = new Listener();
        game = new Game(listener);
        Invite.local(null, listener, game);
        loop = new Invite.Loop(folder);
        now = System.currentTimeMillis();
    }

    @AfterEach
    void tearDown() throws IOException, InterruptedException {
        request(InviteTestRequests.close(99));
        tick();
        for (Socket socket : sockets) {
            socket.close();
        }
        synchronized (listener.channels) {
            for (ChannelFuture future : listener.channels) {
                future.channel().close().syncUninterruptibly();
            }
        }
        for (int i = 0; i < 300 && !Invite.GUESTS.isEmpty(); i++) {
            Thread.sleep(10);
        }
        assertTrue(Invite.GUESTS.isEmpty(), "a closed guest connection is forgotten");
        Invite.LEFT.clear();
    }

    private void request(String json) throws IOException {
        Files.write(folder.resolve(Invite.REQUEST), json.getBytes(StandardCharsets.UTF_8));
    }

    private JsonObject tick() throws IOException {
        loop.tick(now);
        return state();
    }

    private JsonObject state() throws IOException {
        byte[] bytes = Files.readAllBytes(folder.resolve(Invite.GAME));
        return new JsonParser().parse(new String(bytes, StandardCharsets.UTF_8)).getAsJsonObject();
    }

    private int open(String... guests) throws IOException {
        request(InviteTestRequests.open(7, guests));
        JsonObject state = tick();
        assertTrue(state.get("open").isJsonObject(), state.toString());
        assertTrue(state.get("error").isJsonNull(), state.toString());
        assertEquals(7, state.get("done").getAsLong());
        return port(state);
    }

    private static int port(JsonObject state) {
        return state.getAsJsonObject("open").get("port").getAsInt();
    }

    private Socket guest(int port, String nick) throws Exception {
        byte[] login = Marks.join(Marks.handshake(774, "x", port, 2), Marks.login(nick, 0));
        Socket socket = connect(port, Marks.join(Marks.ascii(Marks.line(nick, now)), login));
        assertNotNull(waitFor(port, socket, login.length));
        return socket;
    }

    private Socket connect(int port, byte[] bytes) throws IOException {
        Socket socket = new Socket(InetAddress.getByName("127.0.0.1"), port);
        sockets.add(socket);
        socket.setSoTimeout(3000);
        OutputStream out = socket.getOutputStream();
        out.write(bytes);
        out.flush();
        return socket;
    }

    /** Whether the far end closed the socket (rather than keeping it open). */
    private static boolean closed(Socket socket) throws IOException {
        InputStream in = socket.getInputStream();
        try {
            return in.read() < 0;
        } catch (SocketTimeoutException e) {
            return false;
        } catch (IOException e) {
            return true;
        }
    }

    private Connection waitFor(int port, Socket socket, int bytes) throws InterruptedException {
        for (int i = 0; i < 300; i++) {
            Connection connection = listener.connection(port, socket.getLocalPort());
            if (connection != null && connection.got().length >= bytes) {
                return connection;
            }
            Thread.sleep(10);
        }
        return listener.connection(port, socket.getLocalPort());
    }

    @Test
    void theGameTestsSecondPlayerPassesEveryPart() throws Exception {
        listener.answers = true;
        Visitor visitor = new Visitor(folder.toFile());
        Thread ticks = new Thread(() -> {
            while (!Thread.currentThread().isInterrupted()) {
                loop.tick(System.currentTimeMillis());
                if (visitor.rightsAsked()) {
                    // As a game layer answers: operator level 4 unless the door's rule takes it away.
                    visitor.answer(new int[] {
                        Invite.op(true, Visitor.GUEST) ? 4 : 0, Invite.op(true, Visitor.OTHER) ? 4 : 0,
                        Invite.op(true, Visitor.GUEST) ? 4 : 0, Invite.op(true, Visitor.OTHER) ? 4 : 0,
                    });
                }
                try {
                    Thread.sleep(20);
                } catch (InterruptedException e) {
                    return;
                }
            }
        });
        ticks.start();
        try {
            visitor.run();
            assertEquals("", visitor.result(), visitor.passedParts());
            for (String part : new String[] {"save", "open", "status", "guest", "players", "rights", "close"}) {
                assertTrue(visitor.passedParts().contains(part), visitor.passedParts());
            }
            assertEquals(1, game.saves);
            assertEquals(java.util.Arrays.asList(true, false), game.holds);
        } finally {
            ticks.interrupt();
            ticks.join();
        }
    }

    @Test
    void theWorldIsToldBeforeAnyRequest() throws IOException {
        JsonObject state = tick();
        assertEquals(1, state.get("v").getAsInt());
        assertEquals(now, state.get("at").getAsLong());
        assertEquals("Host", state.get("host").getAsString());
        assertEquals("New World", state.getAsJsonObject("world").get("folder").getAsString());
        assertEquals("Мой мир", state.getAsJsonObject("world").get("name").getAsString());
        assertTrue(state.get("open").isJsonNull());
        assertEquals(0, state.getAsJsonArray("players").size());
        assertEquals(0, state.get("done").getAsLong());
        assertEquals(0, state.get("saved").getAsLong());
        assertTrue(state.get("error").isJsonNull());
        game.ready = false;
        state = tick();
        assertTrue(state.get("world").isJsonNull());
        assertTrue(state.get("host").isJsonNull());
        assertFalse(Files.exists(folder.resolve(Invite.GAME + ".tmp")));
    }

    @Test
    void gameJsonIsRewrittenWhenItChangesAndToShowTheGameIsAlive() throws IOException {
        assertEquals(now, tick().get("at").getAsLong());
        long first = now;
        now += 1_000;
        assertEquals(first, tick().get("at").getAsLong(), "nothing changed: not written");
        now += Invite.ALIVE_MS;
        assertEquals(now, tick().get("at").getAsLong(), "written again to show the game is alive");
        now += 10;
        game.ready = false;
        assertEquals(now, tick().get("at").getAsLong(), "a change is written at once");
    }

    @Test
    void aGuestGetsInAndTheGameSeesOnlyTheirOwnBytes() throws Exception {
        int port = open("Friend");
        assertTrue(port > 0);
        byte[] game = Marks.join(Marks.handshake(774, "127.0.0.1", port, 2), Marks.login("Friend", 16));
        Socket socket = connect(port, Marks.join(Marks.ascii(Marks.line("Friend", now)), game));
        Connection connection = waitFor(port, socket, game.length);
        assertNotNull(connection);
        assertArrayEquals(game, connection.got());
        // Later bytes go straight to the game.
        socket.getOutputStream().write(new byte[] {1, 2, 3});
        connection = waitFor(port, socket, game.length + 3);
        assertEquals(game.length + 3, connection.got().length);

        assertFalse(Invite.auth(true, new Login(connection)), "no Mojang check for a guest the gate passed");
        assertTrue(Invite.auth(true), "no login is being checked on this thread");
        Invite.login(new Login(connection));
        assertFalse(Invite.auth(true), "the answer is for the login named on this thread");
        Invite.login(null);
        assertTrue(Invite.auth(true));
        assertFalse(Invite.op(true, "Friend"), "no rights for a guest");
        assertTrue(Invite.guest("Friend"));
        assertFalse(Invite.guest("Host"));
        assertTrue(Invite.op(true, "Host"));
        assertFalse(Invite.op(false, "Host"));
        assertTrue(Invite.published(false), "the world counts as open while the door is");
        JsonObject state = tick();
        assertEquals("Friend", state.getAsJsonArray("players").get(0).getAsString());
        assertEquals(1, state.getAsJsonArray("players").size());
        assertEquals(port, port(state));
        assertFalse(closed(socket));
    }

    @Test
    void aBadMarkNeverReachesTheGame() throws Exception {
        int port = open("Friend");
        byte[] login = Marks.join(Marks.handshake(774, "x", port, 2), Marks.login("Friend", 0));
        byte[][] tries = {
            login,
            Marks.join(Marks.ascii(Marks.line("Friend", now + 30_000, Marks.nonce(), new byte[32])), login),
            Marks.join(Marks.ascii(Marks.line("Stranger", now)), Marks.handshake(774, "x", port, 2), Marks.login("Stranger", 0)),
            Marks.join(Marks.ascii(Marks.line("Host", now)), Marks.handshake(774, "x", port, 2), Marks.login("Host", 0)),
            Marks.join(Marks.ascii(Marks.line("Friend", now)), Marks.handshake(774, "x", port, 2), Marks.login("Other", 0)),
            Marks.join(Marks.ascii(Marks.line("*", now)), login),
            "GET / HTTP/1.1\r\nHost: x\r\n\r\n".getBytes(StandardCharsets.US_ASCII),
        };
        for (byte[] bytes : tries) {
            Socket socket = connect(port, bytes);
            assertTrue(closed(socket));
            Connection connection = listener.connection(port, socket.getLocalPort());
            assertTrue(connection == null || connection.got().length == 0);
        }
        // A mark seen once is refused the second time.
        byte[] good = Marks.join(Marks.ascii(Marks.line("Friend", now)), login);
        Socket first = connect(port, good);
        assertNotNull(waitFor(port, first, login.length));
        Socket again = connect(port, good);
        assertTrue(closed(again));
        assertFalse(closed(first));
    }

    @Test
    void theLaunchersPingPasses() throws Exception {
        int port = open("Friend");
        byte[] ping = Marks.join(Marks.handshake(774, "127.0.0.1", port, 1), Marks.packet(new byte[] {0}));
        Socket socket = connect(port, Marks.join(Marks.ascii(Marks.line("*", now)), ping));
        assertArrayEquals(ping, waitFor(port, socket, ping.length).got());
        assertEquals(0, tick().getAsJsonArray("players").size(), "a ping is no guest");
    }

    @Test
    void aSlowOrSilentConnectionIsClosed() throws Exception {
        int port = open("Friend");
        Socket socket = connect(port, Marks.ascii("lnch1 Fri"));
        Thread.sleep(100);
        now = System.currentTimeMillis() + Door.GATE_MS + 1;
        tick();
        assertTrue(closed(socket));
    }

    @Test
    void onlySixteenConnectionsAtOnce() throws Exception {
        int port = open("Friend");
        List<Socket> held = new ArrayList<>();
        for (int i = 0; i < Door.MAX_CONNECTIONS; i++) {
            held.add(connect(port, new byte[0]));
        }
        Thread.sleep(200);
        Socket extra = connect(port, new byte[0]);
        assertTrue(closed(extra));
        for (Socket socket : held) {
            socket.setSoTimeout(50);
            assertFalse(closed(socket));
        }
    }

    @Test
    void theLanWayIsLeftAlone() throws Exception {
        int port = open("Friend");
        InetAddress any = InetAddress.getByName("127.0.0.1");
        int lan;
        try (java.net.ServerSocket probe = new java.net.ServerSocket(0, 1, any)) {
            lan = probe.getLocalPort();
        }
        listener.listen(any, lan);
        byte[] login = Marks.join(Marks.handshake(774, "x", lan, 2), Marks.login("Friend", 0));
        Socket socket = connect(lan, login);
        Connection connection = waitFor(lan, socket, login.length);
        assertArrayEquals(login, connection.got(), "no gate on the game's own listener");
        assertTrue(Invite.auth(true, new Login(connection)), "Mojang still checks there");
        assertFalse(closed(socket));
        assertTrue(port != lan);
    }

    @Test
    void closingShutsThePortAndDropsTheGuests() throws Exception {
        int port = open("Friend");
        Socket socket = guest(port, "Friend");
        Connection connection = listener.connection(port, socket.getLocalPort());
        // The guest's connection is held open while the door closes: its loop is busy.
        final java.util.concurrent.CountDownLatch busy = new java.util.concurrent.CountDownLatch(1);
        final java.util.concurrent.CountDownLatch hold = new java.util.concurrent.CountDownLatch(1);
        connection.channel.eventLoop().execute(() -> {
            busy.countDown();
            try {
                hold.await();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        });
        busy.await();
        request(InviteTestRequests.close(8));
        JsonObject state;
        try {
            state = tick();
            assertTrue(connection.channel.isOpen(), "still closing");
            assertFalse(Invite.op(true, "Friend"), "no rights while the door's guest is still connected");
            assertTrue(Invite.guest("Friend"));
        } finally {
            hold.countDown();
        }
        assertTrue(state.get("open").isJsonNull());
        assertEquals(8, state.get("done").getAsLong());
        assertTrue(closed(socket));
        connection.channel.closeFuture().syncUninterruptibly();
        for (int i = 0; i < 300 && !Invite.GUESTS.isEmpty(); i++) {
            Thread.sleep(10);
        }
        assertFalse(Invite.published(false));
        // What the guest sent last may still run on the game's thread: no rights a while yet.
        assertFalse(Invite.op(true, "Friend"), "a guest who just left has no rights yet");
        Invite.LEFT.replaceAll((nick, at) -> at - Invite.LEFT_MS);
        assertTrue(Invite.op(true, "Friend"), "the nick is forgotten a while after its connection closed");
        assertTrue(Invite.auth(true, new Login(connection)));
        try (Socket late = new Socket()) {
            late.connect(new InetSocketAddress("127.0.0.1", port), 1000);
            assertTrue(closed(late));
        } catch (IOException e) {
            // Refused: the port is shut.
        }
    }

    /** Repeated: the port lingered about once in a hundred closes before it waited for the selector. */
    @RepeatedTest(50)
    void nothingListensOnceGameJsonSaysTheDoorIsShut() throws Exception {
        int port = open("Friend");
        request(InviteTestRequests.close(8));
        assertTrue(tick().get("open").isJsonNull());
        try (Socket late = new Socket()) {
            late.connect(new InetSocketAddress("127.0.0.1", port), 1000);
            fail("the shut port took a connection");
        } catch (java.net.ConnectException e) {
            // Refused: nothing listens there any more.
        }
    }

    @Test
    void aShutDoorIsShownUntilItsPortRefuses() throws Exception {
        int port = open("Friend");
        Channel server = null;
        synchronized (listener.channels) {
            for (ChannelFuture future : listener.channels) {
                if (Door.local(future.channel()) == port) {
                    server = future.channel();
                }
            }
        }
        assertNotNull(server);
        // The network thread is busy: the close cannot run, the port goes on listening.
        final java.util.concurrent.CountDownLatch busy = new java.util.concurrent.CountDownLatch(1);
        final java.util.concurrent.CountDownLatch hold = new java.util.concurrent.CountDownLatch(1);
        server.eventLoop().execute(() -> {
            busy.countDown();
            try {
                hold.await();
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
            }
        });
        busy.await();
        JsonObject state;
        try {
            request(InviteTestRequests.close(8));
            state = tick();
        } finally {
            hold.countDown();
        }
        assertEquals(8, state.get("done").getAsLong());
        assertTrue(state.get("open").isJsonObject(), "still shown while the port takes connections");
        assertEquals(port, port(state));
        assertFalse(Invite.guest("Friend"));
        server.closeFuture().awaitUninterruptibly(2000);
        boolean shown = true;
        for (int i = 0; i < 50 && shown; i++) {
            Thread.sleep(20);
            shown = tick().get("open").isJsonObject();
        }
        assertFalse(shown, "gone once the port refuses");
    }

    @Test
    void aListenerWhosePortsCannotBeReadIsNeverAskedToListen() throws Exception {
        synchronized (listener.channels) {
            for (ChannelFuture future : listener.channels) {
                future.channel().close().syncUninterruptibly();
            }
            listener.channels.clear();
        }
        request(InviteTestRequests.open(7, "Friend"));
        JsonObject state = tick();
        assertTrue(state.get("open").isJsonNull());
        assertEquals("unsupported", state.get("error").getAsString());
        assertEquals(7, state.get("done").getAsLong());
        assertTrue(listener.channels.isEmpty(), "no port was taken");
    }

    @Test
    void aPortThatCannotBeGatedLetsNobodyIn() throws Exception {
        listener.hides = true;
        try {
            request(InviteTestRequests.open(7, "Friend"));
            JsonObject state = tick();
            assertTrue(state.get("open").isJsonNull());
            assertEquals("unsupported", state.get("error").getAsString());
            assertEquals(7, state.get("done").getAsLong());
            int port = Door.local(listener.hidden[0].channel());
            assertTrue(Invite.UNGATED.contains(port));
            byte[] login = Marks.join(Marks.handshake(774, "x", port, 2), Marks.login("Friend", 0));
            Socket socket = connect(port, Marks.join(Marks.ascii(Marks.line("Friend", now)), login));
            Connection connection = null;
            for (int i = 0; i < 300 && connection == null; i++) {
                Thread.sleep(10);
                connection = listener.connection(port, socket.getLocalPort());
            }
            assertNotNull(connection);
            // Its login is closed at once, before any tick.
            Invite.auth(true, new Login(connection));
            assertTrue(connection.channel.closeFuture().awaitUninterruptibly(1000), "closed at its login");
            assertTrue(closed(socket), "a connection to the ungated port is closed");
            Socket second = connect(port, Marks.join(Marks.ascii(Marks.line("Friend", now)), login));
            for (int i = 0; i < 300 && listener.connection(port, second.getLocalPort()) == null; i++) {
                Thread.sleep(10);
            }
            assertEquals(7, tick().get("done").getAsLong(), "the request is not acted on again");
            assertTrue(closed(second), "and by the next tick without a login");
            assertFalse(Invite.guest("Friend"));
        } finally {
            listener.hidden[0].channel().close().syncUninterruptibly();
            Invite.UNGATED.clear();
        }
    }

    @Test
    void aGuestTakenOffTheListIsDropped() throws Exception {
        int port = open("Friend", "Other");
        Socket socket = guest(port, "Friend");
        request(InviteTestRequests.open(8, "Other"));
        JsonObject state = tick();
        assertEquals(port, port(state), "the same door, new terms");
        assertTrue(closed(socket));
    }

    @Test
    void aBadRequestIsIgnoredWhole() throws Exception {
        int port = open("Friend");
        Socket socket = guest(port, "Friend");
        String[] junk = {
            "{\"v\":1,\"seq\":8,\"open\":false}",
            InviteTestRequests.close(8).replace("\"v\":1", "\"v\":2"),
            InviteTestRequests.close(8).replace("New World", "../x"),
            InviteTestRequests.close(8).replace("}", ",\"seq\":9}"),
            InviteTestRequests.close(8) + "x",
            InviteTestRequests.request(8, true, false, false, "Friend").replace("," + "\"key\":\"" + Marks.KEY_HEX + "\"", ""),
            InviteTestRequests.request(8, false, false, false, "a b"),
            "\u0000",
        };
        for (String request : junk) {
            request(request);
            JsonObject state = tick();
            assertEquals(port, port(state), request);
            assertEquals(7, state.get("done").getAsLong(), request);
            assertTrue(state.get("error").isJsonNull(), request);
        }
        Files.write(folder.resolve(Invite.REQUEST), new byte[Request.MAX_BYTES + 1]);
        assertEquals(7, tick().get("done").getAsLong());
        Files.delete(folder.resolve(Invite.REQUEST));
        assertEquals(port, port(tick()), "no request is no change");
        assertFalse(closed(socket));
        // An old seq is not taken again.
        request(InviteTestRequests.close(7));
        assertEquals(port, port(tick()));
        // Fields it does not know are passed over.
        request(InviteTestRequests.close(8).replace("}", ",\"later\":{\"x\":[1,2]}}"));
        JsonObject state = tick();
        assertTrue(state.get("open").isJsonNull());
        assertEquals(8, state.get("done").getAsLong());
    }

    @Test
    void theRequestIsReadOnlyFromARegularFile() throws Exception {
        Path elsewhere = Files.createTempFile("request", ".json");
        try {
            Files.write(elsewhere, InviteTestRequests.open(7, "Friend").getBytes(StandardCharsets.UTF_8));
            try {
                Files.createSymbolicLink(folder.resolve(Invite.REQUEST), elsewhere);
            } catch (UnsupportedOperationException | IOException e) {
                return;
            }
            JsonObject state = tick();
            assertTrue(state.get("open").isJsonNull(), "a link is not followed");
            assertEquals(0, state.get("done").getAsLong());
        } finally {
            Files.deleteIfExists(folder.resolve(Invite.REQUEST));
            Files.deleteIfExists(elsewhere);
        }
        Files.createDirectory(folder.resolve(Invite.REQUEST));
        assertEquals(0, tick().get("done").getAsLong());
        Files.delete(folder.resolve(Invite.REQUEST));
    }

    @Test
    void gameJsonIsNotWrittenThroughALink() throws Exception {
        Path elsewhere = Files.createTempFile("game", ".json");
        try {
            try {
                Files.createSymbolicLink(folder.resolve(Invite.GAME + ".tmp"), elsewhere);
            } catch (UnsupportedOperationException | IOException e) {
                return;
            }
            tick();
            assertEquals(0, Files.size(elsewhere), "the link's target is untouched");
            assertFalse(Files.isSymbolicLink(folder.resolve(Invite.GAME)));
        } finally {
            Files.deleteIfExists(elsewhere);
        }
    }

    @Test
    void atMostEightGuestsAtOnce() throws Exception {
        String[] nicks = new String[Door.MAX_PLAYERS + 1];
        for (int i = 0; i < nicks.length; i++) {
            nicks[i] = "Friend" + i;
        }
        int port = open(nicks);
        List<Socket> in = new ArrayList<>();
        for (int i = 0; i < Door.MAX_PLAYERS; i++) {
            in.add(guest(port, nicks[i]));
        }
        byte[] login = Marks.join(Marks.handshake(774, "x", port, 2), Marks.login(nicks[Door.MAX_PLAYERS], 0));
        Socket extra = connect(port, Marks.join(Marks.ascii(Marks.line(nicks[Door.MAX_PLAYERS], now)), login));
        assertTrue(closed(extra), "a ninth guest is turned away");
        assertEquals(Door.MAX_PLAYERS, tick().getAsJsonArray("players").size());
        // A guest already in may come again on a second connection.
        guest(port, nicks[0]);
        // A ping still passes.
        byte[] ping = Marks.join(Marks.handshake(774, "127.0.0.1", port, 1), Marks.packet(new byte[] {0}));
        Socket status = connect(port, Marks.join(Marks.ascii(Marks.line("*", now)), ping));
        assertArrayEquals(ping, waitFor(port, status, ping.length).got());
        // Once one leaves, another gets in.
        in.get(1).close();
        for (int i = 0; i < 300 && tick().getAsJsonArray("players").size() == Door.MAX_PLAYERS; i++) {
            Thread.sleep(10);
        }
        guest(port, nicks[Door.MAX_PLAYERS]);
        for (Socket socket : in) {
            if (!socket.isClosed()) {
                socket.setSoTimeout(50);
                assertFalse(closed(socket));
            }
        }
    }

    @Test
    void anotherWorldOrALanModeKeepsItShut() throws IOException {
        request(InviteTestRequests.open(7, "Friend").replace("New World", "Other World"));
        JsonObject state = tick();
        assertTrue(state.get("open").isJsonNull());
        assertEquals("world_changed", state.get("error").getAsString());
        assertEquals(7, state.get("done").getAsLong(), "done moves when the request ended in an error");
        game.lanMode = true;
        request(InviteTestRequests.open(8, "Friend"));
        state = tick();
        assertTrue(state.get("open").isJsonNull());
        assertEquals("lan", state.get("error").getAsString());
        game.lanMode = false;
        game.hooked = false;
        request(InviteTestRequests.open(9, "Friend"));
        assertEquals("unsupported", tick().get("error").getAsString());
        assertEquals("unsupported", tick().get("error").getAsString(), "until the next request");
        game.hooked = true;
        request(InviteTestRequests.open(10, "Friend"));
        state = tick();
        assertTrue(state.get("open").isJsonObject());
        assertTrue(state.get("error").isJsonNull());
    }

    @Test
    void anUnknownHostKeepsItShut() throws IOException {
        long seq = 1;
        for (String unknown : new String[] {null, "", "Host name", "Хост", "12345678901234567"}) {
            game.host = unknown;
            request(InviteTestRequests.open(seq++, "Friend"));
            JsonObject state = tick();
            assertTrue(state.get("open").isJsonNull(), String.valueOf(unknown));
            assertEquals("unsupported", state.get("error").getAsString());
        }
    }

    @Test
    void theDoorShutsWhenTheHostStopsBeingKnown() throws Exception {
        int port = open("Friend");
        Socket socket = guest(port, "Friend");
        game.host = null;
        assertTrue(tick().get("open").isJsonNull());
        assertTrue(closed(socket));
    }

    @Test
    void aRequestWaitsForTheWorld() throws IOException {
        game.ready = false;
        request(InviteTestRequests.open(7, "Friend"));
        assertEquals(0, tick().get("done").getAsLong());
        game.ready = true;
        JsonObject state = tick();
        assertEquals(7, state.get("done").getAsLong());
        assertTrue(state.get("open").isJsonObject());
    }

    @Test
    void aModsDatagramChannelOnThePortIsNotTheDoor() throws Exception {
        listener.datagrams = true;
        int port = open("Friend");
        assertTrue(Reflect.bound(listener, port) instanceof ServerChannel);
        Socket socket = guest(port, "Friend");
        assertFalse(closed(socket));
    }

    @Test
    void anOldClosedDoorOnThePortIsNotTheDoor() throws Exception {
        int port = open("Friend");
        Channel old = Reflect.bound(listener, port);
        old.close().syncUninterruptibly();
        assertNull(Reflect.bound(listener, port));
        listener.listen(InetAddress.getByName("127.0.0.1"), port);
        Channel now = Reflect.bound(listener, port);
        assertNotNull(now);
        assertNotSame(old, now);
    }

    @Test
    void aLoginThatEndedWithAnErrorIsForgotten() throws Exception {
        int port = open("Friend");
        byte[] game = Marks.join(Marks.handshake(774, "127.0.0.1", port, 2), Marks.login("Friend", 16));
        Socket socket = connect(port, Marks.join(Marks.ascii(Marks.line("Friend", now)), game));
        Connection connection = waitFor(port, socket, game.length);
        Invite.login(new Login(connection));
        assertFalse(Invite.auth(true));
        connection.channel.close().syncUninterruptibly();
        assertTrue(Invite.auth(true));
    }

    @Test
    void leavingTheWorldShutsIt() throws Exception {
        int port = open("Friend");
        Socket socket = guest(port, "Friend");
        game.ready = false;
        JsonObject state = tick();
        assertTrue(state.get("open").isJsonNull());
        assertTrue(state.get("world").isJsonNull());
        assertTrue(closed(socket));
        // Coming back opens nothing by itself: the launcher asks again.
        game.ready = true;
        assertTrue(tick().get("open").isJsonNull());
        request(InviteTestRequests.open(8, "Friend"));
        state = tick();
        assertNotNull(Reflect.bound(listener, port(state)));
        // The game closing its listeners shuts it too.
        synchronized (listener.channels) {
            for (ChannelFuture future : listener.channels) {
                future.channel().close().syncUninterruptibly();
            }
        }
        Thread.sleep(50);
        assertFalse(Invite.published(false));
    }

    @Test
    void saveIsDoneOncePerRequest() throws IOException {
        request(InviteTestRequests.request(7, false, true, false));
        JsonObject state = tick();
        assertEquals(7, state.get("saved").getAsLong());
        assertTrue(state.get("open").isJsonNull(), "saving alone opens nothing");
        tick();
        assertEquals(1, game.saves);
        request(InviteTestRequests.request(9, true, true, false, "Friend"));
        assertEquals(9, tick().get("saved").getAsLong());
        assertEquals(2, game.saves);
        request(InviteTestRequests.request(10, true, false, false, "Friend"));
        assertEquals(9, tick().get("saved").getAsLong(), "saved stays at the last save");
    }

    @Test
    void holdTurnsSavingOffUntilAskedOrTheWorldIsLeft() throws IOException {
        request(InviteTestRequests.request(7, false, true, true));
        tick();
        assertEquals(java.util.Arrays.asList(true), game.holds);
        request(InviteTestRequests.request(8, true, false, true, "Friend"));
        tick();
        assertEquals(java.util.Arrays.asList(true), game.holds, "already held");
        request(InviteTestRequests.request(9, true, false, false, "Friend"));
        tick();
        assertEquals(java.util.Arrays.asList(true, false), game.holds);
        request(InviteTestRequests.request(10, false, false, true));
        tick();
        game.ready = false;
        tick();
        game.ready = true;
        request(InviteTestRequests.request(11, false, false, true));
        tick();
        assertEquals(java.util.Arrays.asList(true, false, true, true), game.holds,
                "a new load of the world is held afresh");
    }

    @Test
    void theFolderMustBeAnAbsoluteOne() throws IOException {
        assertNull(Invite.folder(null));
        assertNull(Invite.folder(""));
        assertNull(Invite.folder("relative/invite"));
        assertNull(Invite.folder(folder.resolve("missing").toString()));
        assertNull(Invite.folder(folder + "\0x"));
        assertEquals(folder, Invite.folder(folder.toString()));
        Path file = folder.resolve("file");
        Files.write(file, new byte[0]);
        assertNull(Invite.folder(file.toString()));
    }

    @Test
    void aWindowsDrivePathIsReadWithoutItsResolvedPrefix() {
        assertEquals(Paths.get("C:\\runs\\r1\\share"), Invite.path("\\\\?\\C:\\runs\\r1\\share"));
        assertEquals(Paths.get("d:\\x"), Invite.path("\\\\?\\d:\\x"));
        // Network shares, devices and junk keep the prefix (and Java's own answer to it).
        kept("\\\\?\\UNC\\host\\share");
        kept("\\\\?\\1:\\x");
        kept("\\\\?\\C:");
        kept("\\\\?\\");
        assertEquals(folder, Invite.folder(folder.toString()));
    }

    /** Invite.path gives what Java itself makes of the name, a path or a refusal. */
    private static void kept(String named) {
        Path expected;
        try {
            expected = Paths.get(named);
        } catch (java.nio.file.InvalidPathException e) {
            assertThrows(java.nio.file.InvalidPathException.class, () -> Invite.path(named));
            return;
        }
        assertEquals(expected, Invite.path(named));
    }

    @Test
    void hooksAreToldThroughSystemProperties() {
        assertFalse(Invite.hooked("test-kind"));
        Invite.hook("test-kind");
        assertTrue(Invite.hooked("test-kind"));
        assertFalse(Invite.hooked("test-kind", "other-kind"));
    }

    @Test
    void aLoginElsewhereIsUntouched() {
        assertTrue(Invite.auth(true, new Object()));
        assertTrue(Invite.auth(true, null));
        assertTrue(Invite.op(true, null));
        assertTrue(Invite.op(true, "Friend"));
        assertFalse(Invite.guest(null));
    }

    @Test
    void theGamesMenusOfferAnInviteOnlyWhereTheDoorOpens() {
        try {
            assertFalse(Menu.shown(Menu.PAUSE), "the launcher asks for none");
            System.setProperty(Menu.PROPERTY, "lan");
            assertFalse(Menu.shown(Menu.LAN), "no folder to ask the launcher through");
            System.setProperty(Invite.PROPERTY, folder.toString());
            assertTrue(Menu.shown(Menu.LAN));
            assertFalse(Menu.shown(Menu.PAUSE), "a phone has its own button there");
            System.setProperty(Menu.PROPERTY, "pause,lan");
            assertTrue(Menu.shown(Menu.PAUSE));
            game.ready = false;
            assertFalse(Menu.shown(Menu.PAUSE), "no world of the player's own");
            game.ready = true;
            game.hooked = false;
            assertFalse(Menu.shown(Menu.PAUSE), "a door that cannot open");
        } finally {
            System.clearProperty(Menu.PROPERTY);
            System.clearProperty(Invite.PROPERTY);
        }
    }
}
