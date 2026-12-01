package to.fenek.skins.agent;

import to.fenek.skins.game.InviteHost;
import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.invite.Invite;
import com.mojang.authlib.GameProfile;
import java.net.SocketAddress;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.ChatComponent;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.multiplayer.PlayerInfo;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.Style;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.network.ServerConnectionListener;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import net.minecraft.server.players.PlayerList;

/**
 * What the rewritten getters of {@code PlayerInfo}, the invite door's server methods
 * and the chat's screenshot words call, for Minecraft 1.14 to 1.20.1.
 * With no loader there is no entry point, so Fenek Skins starts the first time
 * a skin is asked for: by then the game knows its folder.
 */
public final class AgentHooks {
    private static final InviteHost HOST = new InviteHost(false, Invite.AUTH, Invite.PUBLISHED, Invite.OP);
    private static volatile boolean started;

    private AgentHooks() {}

    public static ResourceLocation skin(ResourceLocation vanilla, PlayerInfo info) {
        start();
        return FenekSkins.skin(vanilla, info);
    }

    public static ResourceLocation cape(ResourceLocation vanilla, PlayerInfo info) {
        start();
        return FenekSkins.cape(vanilla, info);
    }

    public static ResourceLocation elytra(ResourceLocation vanilla, PlayerInfo info) {
        start();
        return FenekSkins.cape(vanilla, info);
    }

    public static String model(String vanilla, PlayerInfo info) {
        start();
        return FenekSkins.model(vanilla, info);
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

    public static boolean op(boolean op, PlayerList players, GameProfile profile) {
        return Invite.op(op, profile.getName());
    }

    /**
     * First thing in {@code ChatComponent.addMessage}: the line goes through the safe chat
     * and the screenshot line gets its words.
     */
    public static Component shot(Component message, ChatComponent chat) {
        // The words first: the game's own screenshot line then passes the safe chat as it is.
        return SafeLine.system(ShotLine.line(message, chat::addMessage));
    }

    /**
     * After each {@code Style.getClickEvent()} in {@code Screen} (its click handling, by style
     * from 1.16, by component before): a click on one of the words is the launcher's, and the
     * screen sees no event.
     */
    public static ClickEvent clicked(ClickEvent event, Screen screen) {
        return ShotLine.ours(event) ? null : event;
    }

    /**
     * Never called: {@link Agent} reads which method each hook follows from here. A guest's
     * rights all come from {@code isOp} in these releases, so it is the one rights hook.
     */
    static void targets(PlayerInfo info, ServerConnectionListener listener, MinecraftServer server,
            ServerLoginPacketListenerImpl login, IntegratedServer integrated, PlayerList players, GameProfile profile,
            ChatComponent chat, Component message, Style style, Screen screen) {
        skin(info.getSkinLocation(), info);
        cape(info.getCapeLocation(), info);
        elytra(info.getElytraLocation(), info);
        model(info.getModelName(), info);
        local(listener.startMemoryChannel(), listener);
        auth(server.usesAuthentication(), login);
        published(integrated.isPublished(), integrated);
        op(players.isOp(profile), players, profile);
        chat.addMessage(message);
        shot(message, chat);
        clicked(style.getClickEvent(), screen);
    }

    private static void start() {
        if (!started) {
            begin();
        }
    }

    private static synchronized void begin() {
        Minecraft game = Minecraft.getInstance();
        if (started || game == null) {
            return;
        }
        String version = AgentHooks.class.getPackage().getImplementationVersion();
        FenekSkins.start(game.gameDirectory.toPath(), version == null ? "dev" : version);
        started = true;
    }
}
