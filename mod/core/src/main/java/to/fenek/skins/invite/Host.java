package to.fenek.skins.invite;

import java.io.IOException;
import java.net.InetAddress;

/**
 * What a release's game layer does for {@link Invite}: a few calls on the game's integrated
 * server, which every method gets as an {@code Object} and casts. Called from the invite
 * thread unless it says otherwise.
 */
public interface Host {
    /** Whether the server has loaded its world and is still running. */
    boolean ready(Object server);

    /** The world's folder in {@code saves}. */
    String folder(Object server);

    /** The world's name, as the game shows it. */
    String name(Object server);

    /** The nick of the player whose world it is. */
    String host(Object server);

    /**
     * Whether the world is open to the network ("Open to LAN") with a game mode for
     * new players other than the world's own: guests would get it too, so the door stays shut ({@code lan}).
     */
    boolean lanMode(Object server);

    /** Opens the game's own listener on {@code address:port}, as "Open to LAN" does. */
    void listen(Object server, InetAddress address, int port) throws IOException;

    /** Saves the players and every level, flushed to disk, on the server's thread, then runs {@code done}. */
    void save(Object server, Runnable done);

    /** Turns the world's saving off ({@code /save-off}) or back on, on the server's thread. */
    void hold(Object server, boolean hold);

    /**
     * Whether every hook the door needs is in the game. Always with Mixin, which stops the
     * game rather than leave one out; an agent or a coremod says so per hook
     * ({@link Invite#hook(String)}), and without them all the door stays shut.
     */
    boolean hooked();
}
