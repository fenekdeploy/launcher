package to.fenek.skins.agent;

import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import net.minecraft.client.gui.GuiNewChat;
import net.minecraft.util.IChatComponent;
import net.minecraft.event.ClickEvent;
import net.minecraft.util.ChatStyle;
import net.minecraft.client.gui.GuiChat;
import net.minecraft.client.Minecraft;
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

    /** After each click-event getter in {@code GuiChat}: a click on one of the words is the launcher's. */
    public static ClickEvent clicked(ClickEvent event, GuiChat screen) {
        return ShotLine.ours(event) ? null : event;
    }

    /** Never called: {@link Agent} reads which getter each hook follows from here. */
    static void targets(AbstractClientPlayer player, GuiNewChat chat, IChatComponent message, ChatStyle style, GuiChat screen) {
        skin(player.getLocationSkin(), player);
        cape(player.getLocationCape(), player);
        hasCape(player.hasCape(), player);
        chat.printChatMessage(message);
        shot(message, chat);
        clicked(style.getChatClickEvent(), screen);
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
