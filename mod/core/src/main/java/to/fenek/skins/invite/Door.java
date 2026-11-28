package to.fenek.skins.invite;

import io.netty.buffer.ByteBuf;
import io.netty.channel.Channel;
import io.netty.channel.ChannelFuture;
import io.netty.channel.ChannelFutureListener;
import io.netty.channel.ChannelHandlerContext;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.util.ReferenceCountUtil;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.Socket;
import java.net.SocketAddress;
import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.TimeUnit;

/**
 * The second way into the world: the game's own listener on 127.0.0.1 at a random
 * port, with a {@link Gate} put first on every connection it takes. Only connections whose
 * first bytes the gate passed skip Mojang's check and lose their rights; any other on this
 * port is closed.
 */
final class Door {
    static final int MAX_CONNECTIONS = 16;
    /** Guests in through the door at once. */
    static final int MAX_PLAYERS = 8;
    static final long GATE_MS = 5_000;
    static final String GATE = "fenekskins_invite";
    /** How long closing waits for the game's network thread to let the port go. */
    static final long CLOSE_MS = 2_000;
    /** How long one try of a shut port from outside waits, and the pause between tries. */
    static final long PROBE_MS = 100;

    final int port;
    private final Channel server;
    private volatile Entry.Terms terms;
    private final Entry.Nonces nonces = new Entry.Nonces();
    /** Every connection on this port, with when it came; a gate removes nothing from here. */
    private final Map<Channel, Long> connections = new ConcurrentHashMap<>();
    /** The connections the gate passed, with their guest's nick ({@link Entry#STATUS} for a ping). */
    private final Map<Channel, String> passed = new ConcurrentHashMap<>();
    private volatile boolean closed;

    Door(int port, Channel server, Entry.Terms terms) {
        this.port = port;
        this.server = server;
        this.terms = terms;
    }

    /** Puts the gate on every connection the server channel takes from now on. */
    void install() {
        server.pipeline().addFirst(GATE, new Acceptor());
        server.closeFuture().addListener(new ChannelFutureListener() {
            @Override
            public void operationComplete(ChannelFuture future) {
                close();
            }
        });
    }

    void terms(Entry.Terms terms) {
        this.terms = terms;
        for (Map.Entry<Channel, String> entry : passed.entrySet()) {
            String nick = entry.getValue();
            if (!Entry.STATUS.equals(nick) && !terms.guests.contains(nick)) {
                entry.getKey().close();
            }
        }
    }

    boolean closed() {
        return closed || !server.isOpen();
    }

    /** Shuts the port and every connection that came through it; whether the port refuses now (see {@link #shut}). */
    boolean close() {
        closed = true;
        for (Channel channel : connections.keySet()) {
            channel.close();
        }
        return shut(server, port);
    }

    /**
     * Closes a listening channel; off the network thread, whether its port refuses
     * connections now. A channel registered with a selector is let go by that selector's next
     * select, not by the close itself, and the tasks a turn of the network thread runs all run
     * before that select; a task scheduled ahead is taken only on a later turn, after it. Then
     * the port is tried from outside, whatever netty and the system do, for up to
     * {@link #CLOSE_MS}.
     */
    static boolean shut(Channel server, int port) {
        ChannelFuture closing = server.close();
        if (server.eventLoop().inEventLoop()) {
            return true;
        }
        try {
            if (closing.awaitUninterruptibly(CLOSE_MS)) {
                server.eventLoop().schedule(new Runnable() {
                    @Override
                    public void run() {
                        // Only a later turn of the network thread.
                    }
                }, 1, TimeUnit.MILLISECONDS).awaitUninterruptibly(CLOSE_MS);
            }
        } catch (RuntimeException e) {
            // The game is stopping its network thread: it closes the port itself.
        }
        long until = System.currentTimeMillis() + CLOSE_MS;
        while (listening(port)) {
            if (System.currentTimeMillis() >= until) {
                System.err.println(Invite.MESSAGE + "an invite port did not close");
                return false;
            }
            try {
                Thread.sleep(PROBE_MS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return !listening(port);
            }
        }
        return true;
    }

    /**
     * Whether something on 127.0.0.1 takes a connection on this port. A refusal, or no answer
     * within {@link #PROBE_MS} (Windows tries a refused loopback port again for a second), is no.
     * A connection taken here meets a gate that is closed: it gets no byte.
     */
    static boolean listening(int port) {
        if (port <= 0 || port > 65535) {
            return false;
        }
        try (Socket probe = new Socket()) {
            probe.connect(new InetSocketAddress(InetAddress.getByName("127.0.0.1"), port), (int) PROBE_MS);
            return true;
        } catch (IOException e) {
            return false;
        }
    }

    /** Closes connections that have not passed the gate in time. */
    void sweep(long now) {
        for (Map.Entry<Channel, Long> entry : connections.entrySet()) {
            if (now - entry.getValue() > GATE_MS && !passed.containsKey(entry.getKey())) {
                entry.getKey().close();
            }
        }
    }

    /** Whether this connection is one of this port's, and whether it passed the gate. */
    boolean mine(Channel channel) {
        return local(channel) == port;
    }

    /** Whether the gate has this connection, passed or not yet. */
    boolean tracked(Channel channel) {
        return connections.containsKey(channel);
    }

    boolean passed(Channel channel) {
        return !closed && passed.containsKey(channel);
    }

    /** Whether a guest of this name is in through this door now. */
    boolean guest(String nick) {
        for (Map.Entry<Channel, String> entry : passed.entrySet()) {
            if (entry.getValue().equals(nick) && entry.getKey().isOpen()) {
                return true;
            }
        }
        return false;
    }

    /** Lets a connection the gate passed in, unless {@link #MAX_PLAYERS} other guests are already. */
    private synchronized boolean let(Channel channel, String nick) {
        if (!Entry.STATUS.equals(nick) && !guest(nick) && guests().size() >= MAX_PLAYERS) {
            return false;
        }
        passed.put(channel, nick);
        if (!Entry.STATUS.equals(nick)) {
            Invite.GUESTS.put(channel, nick);
            if (channel.closeFuture().isDone()) {
                // Closed before it was put: its listener has run already.
                Invite.GUESTS.remove(channel);
            }
        }
        return true;
    }

    /** The nicks in through this door now. */
    List<String> guests() {
        List<String> nicks = new ArrayList<>();
        for (Map.Entry<Channel, String> entry : passed.entrySet()) {
            if (!Entry.STATUS.equals(entry.getValue()) && entry.getKey().isOpen()
                    && !nicks.contains(entry.getValue())) {
                nicks.add(entry.getValue());
            }
        }
        return nicks;
    }

    static int local(Channel channel) {
        SocketAddress address = channel == null ? null : channel.localAddress();
        return address instanceof InetSocketAddress ? ((InetSocketAddress) address).getPort() : -1;
    }

    /** On the server channel: puts a gate first on each connection, before the game's handlers. */
    private final class Acceptor extends ChannelInboundHandlerAdapter {
        @Override
        public void channelRead(ChannelHandlerContext ctx, Object message) {
            if (message instanceof Channel) {
                final Channel child = (Channel) message;
                child.pipeline().addFirst(GATE, new Gate());
                connections.put(child, System.currentTimeMillis());
                child.closeFuture().addListener(new ChannelFutureListener() {
                    @Override
                    public void operationComplete(ChannelFuture future) {
                        connections.remove(child);
                        passed.remove(child);
                        Invite.GUESTS.remove(child);
                    }
                });
            }
            ctx.fireChannelRead(message);
        }
    }

    /**
     * First on a connection: holds its bytes until the mark line, the handshake and the
     * Login Start are read and pass ({@link Entry}), then hands the game everything after the
     * line and steps aside. Anything else closes the connection; the game never sees a byte.
     */
    private final class Gate extends ChannelInboundHandlerAdapter {
        private final byte[] bytes = new byte[Entry.MAX_BYTES];
        private int length;
        private String nick;
        private int skip;

        @Override
        public void channelActive(ChannelHandlerContext ctx) throws Exception {
            if (closed || connections.size() > MAX_CONNECTIONS) {
                ctx.close();
                return;
            }
            super.channelActive(ctx);
        }

        @Override
        public void channelRead(ChannelHandlerContext ctx, Object message) {
            if (!(message instanceof ByteBuf)) {
                ReferenceCountUtil.release(message);
                ctx.close();
                return;
            }
            ByteBuf buffer = (ByteBuf) message;
            try {
                int count = buffer.readableBytes();
                if (closed || count > bytes.length - length) {
                    ctx.close();
                    return;
                }
                buffer.readBytes(bytes, length, count);
                length += count;
            } finally {
                buffer.release();
            }
            if (nick == null) {
                int[] end = new int[1];
                nick = Entry.line(bytes, length, terms, nonces, System.currentTimeMillis(), end);
                if (nick == null) {
                    if (end[0] == Entry.REFUSED) {
                        ctx.close();
                    }
                    return;
                }
                skip = end[0];
            }
            int verdict = Entry.game(bytes, skip, length, nick);
            if (verdict == Entry.MORE) {
                return;
            }
            if (verdict == Entry.REFUSED || closed || !let(ctx.channel(), nick)) {
                ctx.close();
                return;
            }
            ByteBuf rest = ctx.alloc().buffer(length - skip);
            rest.writeBytes(bytes, skip, length - skip);
            ctx.pipeline().remove(this);
            ctx.fireChannelRead(rest);
        }
    }
}
