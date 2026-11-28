package to.fenek.skins.agent;

import to.fenek.skins.game.InviteHost;
import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.RestartScreen;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.invite.Invite;
import java.net.SocketAddress;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Gui;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.gui.components.ChatComponent;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.server.network.ServerConnectionListener;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.players.NameAndId;
import net.minecraft.world.entity.player.PlayerSkin;

/**
 * What the rewritten game methods call. With no loader there is no entry point, so Launcher
 * Skins starts the first time a skin is asked for: by then the game knows its folder. The
 * invite door starts with the first single-player world.
 */
public final class AgentHooks {
    private static final InviteHost HOST = new InviteHost(false, Invite.AUTH, Invite.PUBLISHED, Invite.OP,
            Invite.PERMISSIONS);
    private static volatile boolean started;

    private AgentHooks() {}

    public static PlayerSkin skin(PlayerSkin vanilla, PlayerInfo info) {
        if (!started) {
            start();
        }
        return FenekSkins.skin(info.getProfile(), vanilla);
    }

    public static SocketAddress local(SocketAddress address, ServerConnectionListener listener) {
        return Invite.local(address, listener, HOST);
    }

    public static boolean auth(boolean online, ServerLoginPacketListenerImpl login) {
        return Invite.auth(online, login);
    }

    public static boolean published(boolean published) {
        return Invite.published(published);
    }

    public static LevelBasedPermissionSet permissions(LevelBasedPermissionSet rights, NameAndId profile) {
        // ALL is level 0, what every player has.
        return Invite.guest(profile.name()) ? LevelBasedPermissionSet.ALL : rights;
    }

    public static boolean op(boolean op, NameAndId profile) {
        return Invite.op(op, profile.name());
    }

    /** The screenshot line, with [Copy] and [To a friend] after it. */
    public static Component shot(Component message, ChatComponent chat) {
        return ShotLine.line(message, chat::addClientSystemMessage);
    }

    /** The safe chat: a line of the server's on its way in. */
    public static Component safeServer(Component message, ChatComponent chat) {
        return SafeLine.filter(message, false);
    }

    /** The safe chat: a player's line on its way in. */
    public static Component safePlayer(Component message, ChatComponent chat) {
        return SafeLine.filter(message, true);
    }

    /** A clicked word's event: none for the game when it is one of those words. */
    public static ClickEvent clicked(ClickEvent event) {
        return event != null && ShotLine.ours(event) ? null : event;
    }

    /** The screen the game sets, or "The world is restarting…" in place of a lost room. */
    public static Screen restart(Screen next, Gui gui) {
        return RestartScreen.instead(Minecraft.getInstance(), next);
    }

    private static synchronized void start() {
        Minecraft game = Minecraft.getInstance();
        if (started || game == null) {
            return;
        }
        String version = AgentHooks.class.getPackage().getImplementationVersion();
        FenekSkins.start(game.gameDirectory.toPath(), version == null ? "dev" : version);
        started = true;
    }
}
