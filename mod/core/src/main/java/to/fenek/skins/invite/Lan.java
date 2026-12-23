package to.fenek.skins.invite;

import com.google.gson.stream.JsonReader;
import com.google.gson.stream.JsonToken;
import io.netty.channel.Channel;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.io.InputStreamReader;
import java.net.Inet4Address;
import java.net.Inet6Address;
import java.net.InetAddress;
import java.net.InetSocketAddress;
import java.net.NetworkInterface;
import java.net.SocketAddress;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.HashSet;
import java.util.Set;
import java.util.UUID;

/**
 * The game's own "Open to LAN" without Mojang's check: a guest on the same network
 * comes in without a Microsoft account, whatever launcher they play with. Off unless the
 * launcher asks ({@code -Dfenekskins.lan=on}). The check stays for:
 *
 * <ul>
 *   <li>a guest from anywhere but the local network: a tunnel or a forwarded port puts the
 *       world on the internet, where a nick proves nothing (a tunnel's program connects from
 *       this computer, so every address of its own, loopback included, counts as outside);
 *   <li>the host's own nick, which the game gives the host's rights;
 *   <li>a nick that played in this world with a Microsoft account: its things are kept under
 *       the account's UUID, and only its owner gets them.
 * </ul>
 */
public final class Lan {
    static final String PROPERTY = "fenekskins.lan";
    static final String NAMES = "usercache.json";
    static final int MAX_NAMES = 1024 * 1024;
    /** Where a world keeps its players: until 1.21.11, and from 26.1 on. */
    private static final String[][] PLAYERS = {{"playerdata"}, {"players", "data"}};

    private Lan() {}

    /** Whether the launcher asked for this at all. */
    public static boolean on() {
        return "on".equals(System.getProperty(PROPERTY));
    }

    /** Whether this login, which the game would check with Mojang, comes in without it. */
    static boolean open(Object login, Channel channel, String host, String folder) {
        if (!on() || channel == null) {
            return false;
        }
        try {
            // The game runs in its own folder, where it keeps saves and the names it met.
            return near(channel.remoteAddress())
                    && !same(channel.remoteAddress(), channel.localAddress())
                    && allowed(Reflect.nick(login), host, Paths.get(""), folder);
        } catch (RuntimeException e) {
            return false;
        }
    }

    /** An address of the local network itself: private or link-local, never this computer's loopback. */
    static boolean near(SocketAddress address) {
        InetAddress from = address instanceof InetSocketAddress ? ((InetSocketAddress) address).getAddress() : null;
        if (from instanceof Inet4Address) {
            return (from.isSiteLocalAddress() || from.isLinkLocalAddress()) && !own(from);
        }
        // fc00::/7, the private addresses of IPv6, which Java does not name.
        return from instanceof Inet6Address
                && (from.isLinkLocalAddress() || (from.getAddress()[0] & 0xfe) == 0xfc)
                && !own(from);
    }

    /**
     * Whether the address is this computer's: a tunnel's program told to connect to
     * 192.168.x.x rather than 127.0.0.1 comes from that same address. Unknown counts as own.
     */
    private static boolean own(InetAddress address) {
        try {
            return NetworkInterface.getByInetAddress(address) != null;
        } catch (IOException | RuntimeException e) {
            return true;
        }
    }

    /** Whether both ends are one computer, also where a phone hides its own addresses from an app. */
    private static boolean same(SocketAddress guest, SocketAddress here) {
        return here instanceof InetSocketAddress
                && ((InetSocketAddress) guest).getAddress().equals(((InetSocketAddress) here).getAddress());
    }

    static boolean allowed(String nick, String hostNick, Path game, String folder) {
        return Invite.hostNick(nick) && Invite.hostNick(hostNick) && !nick.equalsIgnoreCase(hostNick)
                && Request.folder(folder) && !licensedHere(nick, game, folder);
    }

    /** Whether this world keeps, or may keep, a player of this nick who came in with a Microsoft account. */
    private static boolean licensedHere(String nick, Path game, String folder) {
        Set<UUID> accounts = accounts(nick, game.resolve(NAMES));
        if (accounts == null) {
            return true;
        }
        for (UUID id : accounts) {
            for (String[] players : PLAYERS) {
                Path kept = game.resolve("saves").resolve(folder);
                for (String part : players) {
                    kept = kept.resolve(part);
                }
                if (!Files.notExists(kept.resolve(id + ".dat"))) {
                    return true;
                }
            }
        }
        return false;
    }

    /**
     * The Microsoft accounts the game met under this nick: random UUIDs, where an offline one is
     * made of the nick. Empty without a list; null for a list that is there but can't be read
     * to its end, which may have named the nick.
     */
    static Set<UUID> accounts(String nick, Path names) {
        Set<UUID> found = new HashSet<>();
        if (Files.notExists(names, LinkOption.NOFOLLOW_LINKS)) {
            return found;
        }
        byte[] text = Invite.read(names, MAX_NAMES);
        if (text == null) {
            return null;
        }
        try (JsonReader json = new JsonReader(
                new InputStreamReader(new ByteArrayInputStream(text), StandardCharsets.UTF_8))) {
            json.beginArray();
            while (json.hasNext()) {
                String name = null;
                String id = null;
                json.beginObject();
                while (json.hasNext()) {
                    String key = json.nextName();
                    if ("name".equals(key)) {
                        name = json.nextString();
                    } else if ("uuid".equals(key)) {
                        id = json.nextString();
                    } else {
                        json.skipValue();
                    }
                }
                json.endObject();
                if (nick.equalsIgnoreCase(name)) {
                    // One without a UUID that reads makes the whole list unreadable: it may be the account's.
                    UUID uuid = UUID.fromString(String.valueOf(id));
                    if (uuid.version() == 4) {
                        found.add(uuid);
                    }
                }
            }
            json.endArray();
            return json.peek() == JsonToken.END_DOCUMENT ? found : null;
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }
}
