package to.fenek.compat;

import java.io.IOException;
import java.io.InputStream;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.lang.reflect.Method;
import java.net.InetSocketAddress;
import java.nio.channels.SocketChannel;
import java.nio.charset.StandardCharsets;
import java.security.GeneralSecurityException;
import java.security.MessageDigest;
import java.security.ProtectionDomain;
import java.util.HashMap;
import java.util.Iterator;
import java.util.Map;
import java.util.concurrent.Executor;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.function.Consumer;
import javax.crypto.Mac;
import javax.crypto.spec.SecretKeySpec;

/**
 * The gate of a hosted world's server. The server listens on
 * 127.0.0.1, which every user of the computer shares, and knows players by nick alone, so
 * it must let in only what the launcher sends it: its tunnel's guests, the host's own game
 * through the launcher's door and the launcher's status pings. Each of those connections
 * starts with one line only the launcher can make (the mark line of
 * {@code src-tauri/src/worlds/solo/mark.rs}), signed with this start's key:
 * {@code lnch1 <nick|*> <expires_ms> <nonce, 32 hex> <mac, 64 hex>\n}.
 *
 * <p>The game's network is Netty in every release and with every loader, under its own
 * unchanged names: each accepted connection passes through
 * {@code ServerBootstrap$ServerBootstrapAcceptor.channelRead} before the game's handlers
 * are put on it. That method is renamed and a new one in its place hands the connection
 * here, through an entry in the system properties that holds only JDK types, so it is
 * reached from whatever class loader or module the game's Netty is in. A connection to the
 * world's port then waits, outside Netty, until its line is read and checked (at most five
 * seconds, 160 bytes); one that passes goes on to the game as it came, the line taken off,
 * and any other is closed before the game reads a byte. Connections to other ports (a
 * server mod's own) are let through at once.
 *
 * <p>Its option is {@code world=<port>}; the key comes in the environment variable
 * {@link #KEY_VARIABLE} (64 hex digits), which other users of the computer cannot read.
 * Without a key every connection to the port is refused. It prints fixed words only.
 */
final class WorldGate implements ClassFileTransformer, Consumer<Object[]> {
    static final String OPTION = "world=";
    static final String KEY_VARIABLE = "LAUNCHER_WORLD_KEY";
    /** What the launcher waits for in the server's output before it lets anyone in. */
    static final String ON = "[launcher-compat] world gate on";

    static final String FAILED = "[launcher-compat] world gate not on: ";

    static final String WORD = "lnch1";
    static final int MAX_LINE = 160;
    static final long GATE_MS = 5_000;
    static final long MAX_AHEAD_MS = 60_000;
    /** Connections waiting at the gate at once; any more are closed. */
    static final int MAX_WAITING = 16;

    static final String ACCEPTOR = "io/netty/bootstrap/ServerBootstrap$ServerBootstrapAcceptor";
    static final String READ = "channelRead";
    static final String READ_DESCRIPTOR = "(Lio/netty/channel/ChannelHandlerContext;Ljava/lang/Object;)V";
    static final String RENAMED = "launcher$channelRead";
    /** The system property the new method reads its hand-off from. */
    static final String HOOK = "launcher.worldGate";

    private final int port;
    private final byte[] key;
    private final Nonces nonces = new Nonces();
    private final AtomicInteger waiting = new AtomicInteger();
    private volatile boolean on;

    private WorldGate(int port, byte[] key) {
        this.port = port;
        this.key = key;
    }

    static void install(String option, Instrumentation inst) {
        int port = -1;
        try {
            port = Integer.parseInt(option);
        } catch (NumberFormatException e) {
            // Below.
        }
        if (port < 1 || port > 65535) {
            System.out.println(FAILED + "no port");
            return;
        }
        byte[] key = unhex(System.getenv(KEY_VARIABLE), 64);
        if (key == null) {
            // The gate still goes on, and refuses every connection to the port.
            System.out.println(FAILED + "no key");
        }
        WorldGate gate = new WorldGate(port, key);
        System.getProperties().put(HOOK, gate);
        inst.addTransformer(gate);
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (!ACCEPTOR.equals(name) || redefined != null) {
            return null;
        }
        try {
            byte[] out = rewrite(bytes);
            if (out == null) {
                System.out.println(FAILED + "no acceptor");
                return null;
            }
            on = true;
            if (key != null) {
                System.out.println(ON);
            }
            return out;
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread acceptor");
            return null;
        }
    }

    /**
     * The acceptor with its {@code channelRead} renamed and a new one in its place:
     * {@code ((Consumer) System.getProperties().get(HOOK)).accept(new Object[] {this, ctx,
     * msg})}. It has no branch, so it needs no stack map.
     */
    static byte[] rewrite(byte[] bytes) throws IOException {
        ClassFile c = new ClassFile(bytes);
        ClassFile.Method read = c.method(READ, READ_DESCRIPTOR);
        if (read == null || c.method(RENAMED, READ_DESCRIPTOR) != null || c.codeOf(read) < 0) {
            return null;
        }
        read.name = c.addUtf8(RENAMED);
        int system = c.addClass("java/lang/System");
        int properties = c.addMethodRef(system, "getProperties", "()Ljava/util/Properties;", false);
        int hook = c.addString(HOOK);
        int get = c.addMethodRef(c.addClass("java/util/Hashtable"), "get",
                "(Ljava/lang/Object;)Ljava/lang/Object;", false);
        int consumer = c.addClass("java/util/function/Consumer");
        int accept = c.addMethodRef(consumer, "accept", "(Ljava/lang/Object;)V", true);
        int object = c.addClass("java/lang/Object");
        java.io.ByteArrayOutputStream code = new java.io.ByteArrayOutputStream();
        op(code, 0xB8, properties);
        op(code, 0x13, hook);
        op(code, 0xB6, get);
        op(code, 0xC0, consumer);
        code.write(0x06); // iconst_3
        op(code, 0xBD, object);
        for (int i = 0; i < 3; i++) {
            code.write(0x59); // dup
            code.write(0x03 + i); // iconst_i
            code.write(0x2A + i); // aload_i
            code.write(0x53); // aastore
        }
        code.write(0xB9);
        code.write(accept >> 8);
        code.write(accept);
        code.write(2);
        code.write(0);
        code.write(0xB1);
        ClassFile.Method gate = new ClassFile.Method();
        gate.access = read.access;
        gate.name = c.addUtf8(READ);
        gate.descriptor = c.addUtf8(READ_DESCRIPTOR);
        gate.attributeNames.add(new int[] {c.addUtf8("Code")});
        gate.attributes.add(ClassFile.codeAttribute(7, 3, code.toByteArray()));
        c.methods.add(gate);
        return c.bytes();
    }

    private static void op(java.io.ByteArrayOutputStream code, int opcode, int index) {
        code.write(opcode);
        code.write(index >> 8);
        code.write(index);
    }

    /** From the new {@code channelRead}: the acceptor, its context and the new connection. */
    @Override
    public void accept(Object[] call) {
        Object acceptor = call[0];
        Object context = call[1];
        Object child = call[2];
        if (!gated(child)) {
            pass(acceptor, context, child);
            return;
        }
        SocketChannel socket = socketOf(child);
        if (socket == null || key == null || !on) {
            close(child);
            return;
        }
        if (waiting.incrementAndGet() > MAX_WAITING) {
            waiting.decrementAndGet();
            close(child);
            return;
        }
        Thread thread = new Thread(() -> {
            try {
                if (marked(socket)) {
                    socket.configureBlocking(false);
                    Executor loop = (Executor) call(context, "io.netty.channel.ChannelHandlerContext", "executor");
                    loop.execute(() -> pass(acceptor, context, child));
                    return;
                }
            } catch (IOException | RuntimeException e) {
                // Closed below.
            } finally {
                waiting.decrementAndGet();
            }
            close(child);
        }, "launcher-world-gate");
        thread.setDaemon(true);
        thread.start();
    }

    /** Whether the connection came to the world's own port. */
    private boolean gated(Object child) {
        try {
            Object local = call(child, "io.netty.channel.Channel", "localAddress");
            // An address that cannot be read is gated: the gate refuses rather than guesses.
            return !(local instanceof InetSocketAddress) || ((InetSocketAddress) local).getPort() == port;
        } catch (RuntimeException e) {
            return true;
        }
    }

    /** Reads the mark line off the connection, blocking up to {@link #GATE_MS}. */
    private boolean marked(SocketChannel socket) throws IOException {
        long until = System.currentTimeMillis() + GATE_MS;
        socket.configureBlocking(true);
        InputStream in = socket.socket().getInputStream();
        byte[] line = new byte[MAX_LINE];
        int length = 0;
        while (true) {
            long left = until - System.currentTimeMillis();
            if (left <= 0) {
                return false;
            }
            socket.socket().setSoTimeout((int) Math.max(1, left));
            int b = in.read();
            if (b < 0) {
                return false;
            }
            if (b == '\n') {
                return check(new String(line, 0, length, StandardCharsets.US_ASCII), key, nonces,
                        System.currentTimeMillis());
            }
            if (b < 0x20 || b > 0x7e || length == MAX_LINE) {
                return false;
            }
            line[length++] = (byte) b;
            // Anything that does not start as a mark is refused at once.
            if (length <= WORD.length() + 1 && (WORD + " ").charAt(length - 1) != b) {
                return false;
            }
        }
    }

    /** Whether {@code text} (without its newline) is a good mark under {@code key}. */
    static boolean check(String text, byte[] key, Nonces nonces, long now) {
        if (key == null) {
            return false;
        }
        String[] words = text.split(" ", -1);
        if (words.length != 5 || !WORD.equals(words[0])) {
            return false;
        }
        String nick = words[1];
        if (!"*".equals(nick) && !nick(nick)) {
            return false;
        }
        if (!digits(words[2], 15) || unhex(words[3], 32) == null || unhex(words[4], 64) == null) {
            return false;
        }
        long expires = Long.parseLong(words[2]);
        if (expires <= now || expires > now + MAX_AHEAD_MS) {
            return false;
        }
        byte[] signed = (WORD + " " + nick + " " + words[2] + " " + words[3])
                .getBytes(StandardCharsets.US_ASCII);
        byte[] mac;
        try {
            Mac hmac = Mac.getInstance("HmacSHA256");
            hmac.init(new SecretKeySpec(key, "HmacSHA256"));
            mac = hmac.doFinal(signed);
        } catch (GeneralSecurityException e) {
            return false;
        }
        return MessageDigest.isEqual(mac, unhex(words[4], 64)) && nonces.take(words[3], expires, now);
    }

    /** A Minecraft nick: 1 to 16 letters, digits and underscores. */
    static boolean nick(String text) {
        if (text.isEmpty() || text.length() > 16) {
            return false;
        }
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_')) {
                return false;
            }
        }
        return true;
    }

    private static boolean digits(String text, int most) {
        if (text.isEmpty() || text.length() > most) {
            return false;
        }
        for (int i = 0; i < text.length(); i++) {
            if (text.charAt(i) < '0' || text.charAt(i) > '9') {
                return false;
            }
        }
        return true;
    }

    /** Lowercase hex of exactly {@code length} digits, else {@code null}. */
    static byte[] unhex(String text, int length) {
        if (text == null || text.length() != length) {
            return null;
        }
        byte[] out = new byte[length / 2];
        for (int i = 0; i < length; i++) {
            char c = text.charAt(i);
            int v = c >= '0' && c <= '9' ? c - '0' : c >= 'a' && c <= 'f' ? c - 'a' + 10 : -1;
            if (v < 0) {
                return null;
            }
            out[i / 2] = (byte) (out[i / 2] << 4 | v);
        }
        return out;
    }

    /** Nonces already taken, until their mark expires; a full table refuses, never forgets early. */
    static final class Nonces {
        static final int MAX = 1024;
        private final Map<String, Long> seen = new HashMap<>();

        synchronized boolean take(String nonce, long expires, long now) {
            for (Iterator<Long> it = seen.values().iterator(); it.hasNext();) {
                if (it.next() <= now) {
                    it.remove();
                }
            }
            if (seen.containsKey(nonce) || seen.size() >= MAX) {
                return false;
            }
            seen.put(nonce, expires);
            return true;
        }
    }

    /** The original {@code channelRead}: the game takes the connection. */
    private static void pass(Object acceptor, Object context, Object child) {
        try {
            Method read = null;
            for (Method m : acceptor.getClass().getDeclaredMethods()) {
                if (m.getName().equals(RENAMED) && m.getParameterCount() == 2) {
                    read = m;
                }
            }
            if (read == null) {
                close(child);
                return;
            }
            read.setAccessible(true);
            read.invoke(acceptor, context, child);
        } catch (ReflectiveOperationException | RuntimeException e) {
            close(child);
        }
    }

    /** The connection's socket, for Netty's NIO transport; {@code null} for any other. */
    private static SocketChannel socketOf(Object child) {
        for (Class<?> c = child.getClass(); c != null; c = c.getSuperclass()) {
            try {
                Method m = c.getDeclaredMethod("javaChannel");
                m.setAccessible(true);
                Object socket = m.invoke(child);
                return socket instanceof SocketChannel ? (SocketChannel) socket : null;
            } catch (NoSuchMethodException e) {
                // On to the superclass.
            } catch (ReflectiveOperationException | RuntimeException e) {
                return null;
            }
        }
        return null;
    }

    /** Closes a connection Netty has not taken yet, as the acceptor does on a failure. */
    private static void close(Object child) {
        try {
            Object unsafe = call(child, "io.netty.channel.Channel", "unsafe");
            call(unsafe, "io.netty.channel.Channel$Unsafe", "closeForcibly");
        } catch (RuntimeException e) {
            SocketChannel socket = socketOf(child);
            if (socket != null) {
                try {
                    socket.close();
                } catch (IOException ignored) {
                    // Nothing more to do.
                }
            }
        }
    }

    /**
     * Calls the no-argument method {@code name} of the public interface {@code type} on
     * {@code target}: a public interface's method needs no access the module may not give.
     */
    static Object call(Object target, String type, String name) {
        Class<?> owner = find(target.getClass(), type);
        if (owner == null) {
            throw new IllegalStateException("no " + name);
        }
        try {
            return owner.getMethod(name).invoke(target);
        } catch (ReflectiveOperationException e) {
            throw new IllegalStateException(name, e);
        }
    }

    private static Class<?> find(Class<?> c, String type) {
        for (; c != null; c = c.getSuperclass()) {
            if (c.getName().equals(type)) {
                return c;
            }
            for (Class<?> i : c.getInterfaces()) {
                Class<?> found = find(i, type);
                if (found != null) {
                    return found;
                }
            }
        }
        return null;
    }
}
