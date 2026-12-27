package to.fenek.skins.agent;

import com.mojang.authlib.GameProfile;
import java.net.SocketAddress;
import to.fenek.skins.game.DoorHooks;
import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.game.TickHooks;
import net.minecraft.client.gui.GuiNewChat;
import net.minecraft.util.IChatComponent;
import net.minecraft.event.ClickEvent;
import net.minecraft.util.ChatStyle;
import net.minecraft.client.gui.GuiChat;
import net.minecraft.client.Minecraft;
import net.minecraft.network.NetworkSystem;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.integrated.IntegratedServer;
import net.minecraft.server.management.ServerConfigurationManager;
import net.minecraft.server.network.NetHandlerLoginServer;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.util.ResourceLocation;

/**
 * What the rewritten getters of {@code AbstractClientPlayer} call, for Minecraft 1.7.10
 * (the player holds its skin, no slim model) with no loader (MCP names, remapped to the
 * release's own). Fenek Skins starts the first time a skin is asked for: by then the
 * game knows its folder.
 */
public final class AgentHooks {
    private static volatile boolean started;

    private AgentHooks() {}

    public static ResourceLocation skin(ResourceLocation vanilla, AbstractClientPlayer player) {
        start();
        return FenekSkins.skin(vanilla, player);
    }

    public static ResourceLocation cape(ResourceLocation vanilla, AbstractClientPlayer player) {
        start();
        return FenekSkins.cape(vanilla, player);
    }

    public static boolean hasCape(boolean vanilla, AbstractClientPlayer player) {
        start();
        return FenekSkins.hasCape(vanilla, player);
    }

    /**
     * First thing in {@code GuiNewChat.printChatMessage}: the line goes through the safe chat
     * and the screenshot line gets its words.
     */
    public static IChatComponent shot(IChatComponent message, final GuiNewChat chat) {
        // The words first: the game's own screenshot line then passes the safe chat as it is.
        Object shown = ShotLine.line(message, new ShotLine.Sink() {
            @Override
            public void add(Object line) {
                chat.printChatMessage((IChatComponent) line);
            }
        });
        return (IChatComponent) SafeLine.filter(shown);
    }

    /**
     * First thing in {@code GuiNewChat.printChatMessageWithOptionalDeletion}: the game writes
     * the answer to a Tab press there itself, so it goes through the safe chat too. A line
     * that came through {@link #shot} passes unchanged.
     */
    public static IChatComponent printed(IChatComponent message, GuiNewChat chat, int number) {
        return (IChatComponent) SafeLine.filter(message);
    }

    /** After each click-event getter in {@code GuiChat}: a click on one of the words is the launcher's. */
    public static ClickEvent clicked(ClickEvent event, GuiChat screen) {
        return ShotLine.ours(event) ? null : event;
    }

    /** The invite door's hooks: see {@link DoorHooks}. */
    public static SocketAddress local(SocketAddress address, NetworkSystem listener) {
        return DoorHooks.local(address, listener);
    }

    public static boolean auth(boolean online, NetHandlerLoginServer login) {
        return DoorHooks.auth(online, login);
    }

    public static boolean published(boolean published, IntegratedServer server) {
        return DoorHooks.published(published, server);
    }

    public static boolean op(boolean op, ServerConfigurationManager players, GameProfile profile) {
        return DoorHooks.op(op, players, profile);
    }

    public static void stopping(NetworkSystem listener) {
        DoorHooks.stopping(listener);
    }

    /** The pair is in {@code TickTargets}: the method is protected. */
    public static void ticked(IntegratedServer server) {
        TickHooks.ticked(server);
    }

    /** Never called: {@link Agent} reads which getter each hook follows from here. */
    static void targets(AbstractClientPlayer player, GuiNewChat chat, IChatComponent message, ChatStyle style, GuiChat screen,
            MinecraftServer server, NetHandlerLoginServer login, NetworkSystem listener, IntegratedServer world,
            ServerConfigurationManager players, GameProfile profile) {
        skin(player.getLocationSkin(), player);
        cape(player.getLocationCape(), player);
        hasCape(player.hasCape(), player);
        chat.printChatMessage(message);
        shot(message, chat);
        chat.printChatMessageWithOptionalDeletion(message, 0);
        printed(message, chat, 0);
        clicked(style.getChatClickEvent(), screen);
        auth(server.isServerInOnlineMode(), login);
        local(listener.addLocalEndpoint(), listener);
        published(world.getPublic(), world);
        op(players.canSendCommands(profile), players, profile);
        listener.terminateEndpoints();
        stopping(listener);
    }

    private static void start() {
        if (!started) {
            begin();
        }
    }

    private static synchronized void begin() {
        Minecraft game = Minecraft.getMinecraft();
        if (started || game == null) {
            return;
        }
        String version = AgentHooks.class.getPackage().getImplementationVersion();
        FenekSkins.start(game.mcDataDir.toPath(), version == null ? "dev" : version);
        started = true;
    }
}
