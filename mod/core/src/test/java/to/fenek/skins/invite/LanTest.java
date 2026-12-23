package to.fenek.skins.invite;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.mojang.authlib.GameProfile;
import io.netty.channel.ChannelInboundHandlerAdapter;
import io.netty.channel.embedded.EmbeddedChannel;
import java.io.IOException;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.NetworkInterface;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Collections;
import java.util.UUID;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class LanTest {
    private static final String ACCOUNT = "0f0e0d0c-0b0a-4908-8706-050403020100";

    @TempDir
    Path game;

    @AfterEach
    void off() {
        System.clearProperty(Lan.PROPERTY);
    }

    /** A login from this address, as 1.20.2 and later keep it. */
    static final class Login {
        final EmbeddedChannel connection;
        final String requested;
        final String serverId = "";

        Login(String from, String nick) {
            final SocketAddress address = from == null ? null : at(from);
            connection = new EmbeddedChannel(new ChannelInboundHandlerAdapter()) {
                @Override
                public SocketAddress remoteAddress() {
                    return address;
                }

                @Override
                public SocketAddress localAddress() {
                    return at("192.168.1.10");
                }
            };
            requested = nick;
        }
    }

    static final class OldLogin {
        final GameProfile profile = new GameProfile("Friend");
    }

    private static SocketAddress at(String address) {
        try {
            return new InetSocketAddress(InetAddress.getByName(address), 50_000);
        } catch (IOException e) {
            throw new AssertionError(e);
        }
    }

    private static boolean checked(String from, String nick) {
        return checked(new Login(from, nick), "Host", "New World");
    }

    private static boolean checked(Object login, String host, String folder) {
        return !Lan.open(login, Reflect.channel(login), host, folder);
    }

    @Test
    void aGuestOnTheSameNetworkNeedsNoAccountOnceAsked() {
        assertTrue(checked("192.168.1.20", "Friend"), "off unless the launcher asks");
        System.setProperty(Lan.PROPERTY, "on");
        assertFalse(checked("192.168.1.20", "Friend"));
    }

    @Test
    void everyoneElseIsStillChecked() {
        System.setProperty(Lan.PROPERTY, "on");
        assertTrue(checked("8.8.8.8", "Friend"));
        assertTrue(checked("127.0.0.1", "Friend"), "a tunnel's program connects from here");
        assertTrue(checked(null, "Friend"));
        assertTrue(checked("192.168.1.10", "Friend"), "the address the world itself answers on");
        assertTrue(checked("192.168.1.20", "Host"));
        assertTrue(checked("192.168.1.20", "hOST"), "the game compares the host's nick without case");
        assertTrue(checked("192.168.1.20", "../x"));
        assertTrue(checked("192.168.1.20", null));
        assertTrue(checked(new Login("192.168.1.20", "Friend"), null, "New World"));
        assertTrue(checked(new Login("192.168.1.20", "Friend"), "Host", ".."));
        assertTrue(checked(new Object(), "Host", "New World"));
    }

    @Test
    void onlyTheLocalNetworkIsNear() {
        for (String near : new String[] {"10.0.0.2", "172.16.4.4", "172.31.0.9", "192.168.0.1", "169.254.7.7",
            "fe80::1", "fd12:3456::1", "::ffff:192.168.0.5"}) {
            assertTrue(Lan.near(at(near)), near);
        }
        for (String far : new String[] {"172.32.0.1", "100.64.0.1", "25.1.1.1", "8.8.8.8", "127.0.0.1", "0.0.0.0",
            "::1", "2001:db8::1", "::ffff:8.8.8.8", "224.0.2.60"}) {
            assertFalse(Lan.near(at(far)), far);
        }
        assertFalse(Lan.near(InetSocketAddress.createUnresolved("192.168.0.1", 1)));
        assertFalse(Lan.near(null));
    }

    @Test
    void aNickThatPlayedHereWithAnAccountIsStillChecked() throws IOException {
        names("[{\"name\":\"Friend\",\"uuid\":\"" + ACCOUNT + "\",\"expiresOn\":\"2027-01-01 00:00:00 +0000\"},"
                + "{\"name\":\"Other\",\"uuid\":\"" + UUID.nameUUIDFromBytes("OfflinePlayer:Other".getBytes(StandardCharsets.UTF_8))
                + "\"}]");
        assertTrue(Lan.allowed("Friend", "Host", game, "New World"), "known, but never in this world");
        for (String players : new String[] {"playerdata", "players/data"}) {
            Path kept = game.resolve("saves/New World").resolve(players);
            Files.createDirectories(kept);
            Files.write(kept.resolve(ACCOUNT + ".dat"), new byte[] {1});
            assertFalse(Lan.allowed("Friend", "Host", game, "New World"), players);
            assertFalse(Lan.allowed("friend", "Host", game, "New World"), players);
            assertTrue(Lan.allowed("Other", "Host", game, "New World"), "an offline player stays one");
            assertTrue(Lan.allowed("Friend", "Host", game, "Another"));
            Files.delete(kept.resolve(ACCOUNT + ".dat"));
        }
    }

    @Test
    void aListOfNamesThatDoesNotReadKeepsTheCheck() throws IOException {
        Path list = game.resolve(Lan.NAMES);
        assertTrue(Lan.accounts("Friend", list).isEmpty(), "no list yet");
        assertTrue(Lan.allowed("Friend", "Host", game, "New World"));
        for (String text : new String[] {"", "{}", "[", "[1]", "[] []", "[{\"name\":[],\"uuid\":1}]",
            "[{\"name\":\"Friend\",\"uuid\":\"../../x\"}]", "[{\"name\":\"Friend\"}]",
            "[{\"name\":\"Friend\",\"uuid\":\"" + ACCOUNT + "\"},{\"name\":"}) {
            names(text);
            assertNull(Lan.accounts("Friend", list), text);
            assertFalse(Lan.allowed("Friend", "Host", game, "New World"), text);
        }
        for (String text : new String[] {"[]", "[{\"uuid\":\"" + ACCOUNT + "\"}]",
            "[{\"name\":\"Other\",\"uuid\":\"x\"}]"}) {
            names(text);
            assertTrue(Lan.allowed("Friend", "Host", game, "New World"), text);
        }
        Files.write(list, new byte[Lan.MAX_NAMES + 1]);
        assertFalse(Lan.allowed("Friend", "Host", game, "New World"), "too big");
        Files.delete(list);
        Files.createDirectory(list);
        assertFalse(Lan.allowed("Friend", "Host", game, "New World"), "a folder");
        Files.delete(list);
        Files.createSymbolicLink(list, game.resolve("nowhere"));
        assertFalse(Lan.allowed("Friend", "Host", game, "New World"), "a link");
    }

    @Test
    void theAccountStaysKnownAfterTheNickCameInWithoutOne() throws IOException {
        // As the game keeps the list: a line for each UUID, the newest first.
        names("[{\"name\":\"Friend\",\"uuid\":\""
                + UUID.nameUUIDFromBytes("OfflinePlayer:Friend".getBytes(StandardCharsets.UTF_8))
                + "\"},{\"name\":\"Friend\",\"uuid\":\"" + ACCOUNT + "\"}]");
        assertEquals(1, Lan.accounts("Friend", game.resolve(Lan.NAMES)).size());
    }

    /** A tunnel's program told to connect to this computer's network address comes from it. */
    @Test
    void thisComputersOwnAddressesAreNotNear() throws IOException {
        for (NetworkInterface face : Collections.list(NetworkInterface.getNetworkInterfaces())) {
            for (InetAddress own : Collections.list(face.getInetAddresses())) {
                assertFalse(Lan.near(new InetSocketAddress(own, 50_000)), "own");
            }
        }
    }

    @Test
    void theNickIsFoundWhereverTheReleaseKeepsIt() {
        assertEquals("Friend", Reflect.nick(new Login("10.0.0.2", "Friend")));
        assertEquals("Friend", Reflect.nick(new OldLogin()));
        assertNull(Reflect.nick(new Object()));
    }

    private void names(String text) throws IOException {
        Files.write(game.resolve(Lan.NAMES), text.getBytes(StandardCharsets.UTF_8));
    }
}
