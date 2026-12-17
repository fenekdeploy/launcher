package to.fenek.skins.agent;

import to.fenek.skins.game.InviteHost;
import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.RestartScreen;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.invite.Invite;
import java.net.SocketAddress;
import net.minecraft.client.GuiMessageTag;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.ChatComponent;
import net.minecraft.client.gui.screens.ChatScreen;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.MessageSignature;
import net.minecraft.network.chat.Style;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.network.ServerConnectionListener;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import net.minecraft.server.players.NameAndId;
import net.minecraft.server.players.PlayerList;
import net.minecraft.world.entity.player.PlayerSkin;

/**
 * What the rewritten {@code PlayerInfo.getSkin()} and the invite door's server methods
 * call, for Minecraft 1.21.9 to 1.21.11. With no loader there is no entry point, so
 * Fenek Skins starts the first time a skin is asked for: by then the game knows its
 * folder.
 */
public final class AgentHooks {
    private static final InviteHost HOST = new InviteHost(false, Invite.AUTH, Invite.PUBLISHED, Invite.OP);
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

    public static boolean published(boolean published, IntegratedServer server) {
        return Invite.published(published);
    }

    public static boolean op(boolean op, PlayerList players, NameAndId profile) {
        return Invite.op(op, profile.name());
    }

    /** The screenshot line, with [Copy] and [To a friend] after it. */
    public static Component shot(Component message, ChatComponent chat) {
        return ShotLine.line(message, chat::addMessage);
    }

    /** The safe chat: every line, a player's or the server's, on its way in. */
    public static Component safe(Component message, ChatComponent chat, MessageSignature signature, GuiMessageTag tag) {
        return SafeLine.filter(message, tag != GuiMessageTag.system() && tag != GuiMessageTag.systemSinglePlayer());
    }

    /** A clicked word's event: none for the game when it is one of those words. */
    public static ClickEvent clicked(ClickEvent event, Screen screen) {
        return drop(event);
    }

    /** In 1.21.11 the chat screen handles a clicked word itself. */
    public static ClickEvent clicked(ClickEvent event, ChatScreen screen) {
        return drop(event);
    }

    private static ClickEvent drop(ClickEvent event) {
        return event != null && ShotLine.ours(event) ? null : event;
    }

    /**
     * Never called: {@link Agent} reads which method each hook follows from here. A guest's
     * rights all come from {@code isOp} in these releases (the integrated server has no
     * rights of its own for guests), so it is the one rights hook.
     */
    static void targets(PlayerInfo info, ServerConnectionListener listener, MinecraftServer server,
            ServerLoginPacketListenerImpl login, IntegratedServer integrated, PlayerList players, NameAndId profile,
            ChatComponent chat, Component message, Style style, Screen screen, ChatScreen chatScreen,
            MessageSignature signature, GuiMessageTag tag, Minecraft game) {
        skin(info.getSkin(), info);
        local(listener.startMemoryChannel(), listener);
        auth(server.usesAuthentication(), login);
        published(integrated.isPublished(), integrated);
        op(players.isOp(profile), players, profile);
        chat.addMessage(message);
        shot(message, chat);
        chat.addMessage(message, signature, tag);
        safe(message, chat, signature, tag);
        clicked(style.getClickEvent(), screen);
        game.setScreen(screen);
        restart(screen, game);
        clicked(style.getClickEvent(), chatScreen);
    }

    /** The screen the game sets, or "The world is restarting…" in place of a lost room. */
    public static Screen restart(Screen next, Minecraft game) {
        // The first screen starts the mod too: the play clock and the phone's buttons work in
        // the menus, before any skin is asked for.
        if (!started) {
            start();
        }
        return RestartScreen.instead(game, next);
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
