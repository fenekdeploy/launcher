package to.fenek.skins.agent;

import com.mojang.authlib.GameProfile;
import java.net.SocketAddress;
import to.fenek.skins.game.DoorHooks;
import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import net.minecraft.client.gui.GuiNewChat;
import net.minecraft.util.text.ITextComponent;
import net.minecraft.util.text.event.ClickEvent;
import net.minecraft.util.text.Style;
import net.minecraft.client.gui.GuiScreen;
import net.minecraft.client.Minecraft;
import net.minecraft.network.NetworkSystem;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.integrated.IntegratedServer;
import net.minecraft.server.management.PlayerList;
import net.minecraft.server.network.NetHandlerLoginServer;
import net.minecraft.client.network.NetworkPlayerInfo;
import net.minecraft.util.ResourceLocation;

/**
 * What the rewritten getters of {@code NetworkPlayerInfo} call, for Minecraft 1.9.4 to
 * 1.11.2 with no loader (MCP names, remapped to the release's own). Fenek Skins
 * starts the first time a skin is asked for: by then the game knows its folder.
 */
public final class AgentHooks {
    private static volatile boolean started;

    private AgentHooks() {}

    public static ResourceLocation skin(ResourceLocation vanilla, NetworkPlayerInfo info) {
        start();
        return FenekSkins.skin(vanilla, info);
    }

    public static ResourceLocation cape(ResourceLocation vanilla, NetworkPlayerInfo info) {
        start();
        return FenekSkins.cape(vanilla, info);
    }

    public static ResourceLocation elytra(ResourceLocation vanilla, NetworkPlayerInfo info) {
        start();
        return FenekSkins.cape(vanilla, info);
    }

    public static String model(String vanilla, NetworkPlayerInfo info) {
        start();
        return FenekSkins.model(vanilla, info);
    }

    /**
     * First thing in {@code GuiNewChat.printChatMessage}: the line goes through the safe chat
     * and the screenshot line gets its words.
     */
    public static ITextComponent shot(ITextComponent message, final GuiNewChat chat) {
        // The words first: the game's own screenshot line then passes the safe chat as it is.
        Object shown = ShotLine.line(message, new ShotLine.Sink() {
            @Override
            public void add(Object line) {
                chat.printChatMessage((ITextComponent) line);
            }
        });
        return (ITextComponent) SafeLine.filter(shown);
    }

    /**
     * First thing in {@code GuiNewChat.printChatMessageWithOptionalDeletion}: the game writes
     * the answer to a Tab press there itself, so it goes through the safe chat too. A line
     * that came through {@link #shot} passes unchanged.
     */
    public static ITextComponent printed(ITextComponent message, GuiNewChat chat, int number) {
        return (ITextComponent) SafeLine.filter(message);
    }

    /** After each click-event getter in {@code GuiScreen}: a click on one of the words is the launcher's. */
    public static ClickEvent clicked(ClickEvent event, GuiScreen screen) {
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

    public static boolean op(boolean op, PlayerList players, GameProfile profile) {
        return DoorHooks.op(op, players, profile);
    }

    public static void stopping(NetworkSystem listener) {
        DoorHooks.stopping(listener);
    }

    /** Never called: {@link Agent} reads which getter each hook follows from here. */
    static void targets(NetworkPlayerInfo info, GuiNewChat chat, ITextComponent message, Style style, GuiScreen screen,
            MinecraftServer server, NetHandlerLoginServer login, NetworkSystem listener, IntegratedServer world,
            PlayerList players, GameProfile profile) {
        skin(info.getLocationSkin(), info);
        cape(info.getLocationCape(), info);
        elytra(info.getLocationElytra(), info);
        model(info.getSkinType(), info);
        chat.printChatMessage(message);
        shot(message, chat);
        chat.printChatMessageWithOptionalDeletion(message, 0);
        printed(message, chat, 0);
        clicked(style.getClickEvent(), screen);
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
