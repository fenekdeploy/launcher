package to.fenek.skins.game;

import to.fenek.skins.invite.Invite;
import com.mojang.authlib.GameProfile;
import java.net.SocketAddress;
import net.minecraft.client.gui.GuiScreen;

/**
 * What the invite door's server methods and the two menus call on 1.7.10 to
 * 1.13.2: {@code InviteTransformer} rewrites the calls in on Forge 1.7.10 to 1.12.2,
 * {@code fenekskins-invite.js} on Forge 1.13.2, and the agents' {@code AgentHooks} pass theirs on.
 * The game's own objects come as {@code Object}, so what rewrites them names no class but the
 * one it changes.
 */
public final class DoorHooks {
    private DoorHooks() {}

    /** After {@code NetworkSystem.addLocalEndpoint}: the single-player world's in-memory connection. */
    public static SocketAddress local(SocketAddress address, Object listener) {
        try {
            return Invite.local(address, listener, InviteHost.HOST);
        } catch (LinkageError e) {
            // The game layer does not link in this release: the world opens, without a door.
            return address;
        }
    }

    /** In place of {@code isServerInOnlineMode} in {@code NetHandlerLoginServer.processLoginStart}. */
    public static boolean auth(boolean online, Object login) {
        return Invite.auth(online, login);
    }

    /** After {@code IntegratedServer.getPublic}. */
    public static boolean published(boolean published, Object server) {
        return Invite.published(published);
    }

    /** After the player list's {@code canSendCommands}, the one path to a player's rights in these releases. */
    public static boolean op(boolean op, Object players, GameProfile profile) {
        return Invite.op(op, profile == null ? null : profile.getName());
    }

    /** After {@code NetworkSystem.terminateEndpoints}, the first thing a stopping server does. */
    public static void stopping(Object listener) {
        try {
            InviteHost.stopping(Invite.owner(listener));
        } catch (RuntimeException | LinkageError e) {
            // Nothing was held where the game layer does not link.
        }
    }

    /** The end of the pause menu's {@code initGui}: "Invite friends" goes in. */
    public static void pauseMenu(Object screen) {
        try {
            InviteMenu.pause((GuiScreen) screen);
        } catch (LinkageError e) {
            // The menu as the game made it.
        }
    }

    /** The end of the "Open to LAN" screen's {@code initGui}. */
    public static void lanMenu(Object screen) {
        try {
            InviteMenu.lan((GuiScreen) screen);
        } catch (LinkageError e) {
            // The screen as the game made it.
        }
    }
}
