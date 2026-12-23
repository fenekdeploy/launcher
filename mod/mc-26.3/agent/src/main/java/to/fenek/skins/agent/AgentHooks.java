package to.fenek.skins.agent;

import to.fenek.skins.game.Across;
import to.fenek.skins.game.InviteHost;
import to.fenek.skins.game.InviteMenu;
import to.fenek.skins.game.LanMenu;
import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.DecorLayer;
import to.fenek.skins.game.GlowLayer;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.Model;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.rendertype.RenderType;
import to.fenek.skins.game.RestartScreen;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.game.WavyCape;
import to.fenek.skins.invite.Invite;
import java.net.SocketAddress;
import net.minecraft.client.Minecraft;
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

    /**
     * The screen the game sets, or "The world is restarting…" in place of a lost room;
     * {@code owner} is the {@code Minecraft} or {@code Gui} that sets it.
     */
    public static Screen restart(Screen next, Object owner) {
        // The first screen starts the mod too: the play clock and the phone's buttons work in
        // the menus, before any skin is asked for.
        if (!started) {
            start();
        }
        return RestartScreen.instead(Minecraft.getInstance(), next);
    }

    /** The pause menu is laid out: "Invite friends" goes in ({@link InviteMenu}). */
    public static void pauseMenu(Screen screen) {
        InviteMenu.pause(screen);
    }

    /** The screen that opens a world to LAN is laid out ({@link LanMenu}). */
    public static void lanMenu(Screen screen) {
        LanMenu.show(screen);
    }

    /** The cosmetics layer for a player renderer being made. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static RenderLayer decorLayer(Object renderer) {
        return new DecorLayer((RenderLayerParent) renderer);
    }

    /** The glow layer for a player renderer being made. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static RenderLayer glowLayer(Object renderer) {
        return new GlowLayer((RenderLayerParent) renderer);
    }

    /** A cape drawn waving ({@link WavyCape}), then again in its glow. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void cape(SubmitNodeCollector collector, Model model, Object state, PoseStack pose, RenderType type,
            int light, int overlay, int outline) {
        if (!(state instanceof AvatarRenderState avatar)
                || !WavyCape.submit(collector, model, avatar, pose, type, light, overlay, outline)) {
            collector.submitModel(model, state, pose, type, light, overlay, outline);
        }
        if (state instanceof AvatarRenderState avatar) {
            GlowLayer.cape(collector, model, avatar, pose, outline);
        }
    }

    /** The same in 26.1 and 26.2, whose call has a crumbling overlay ({@code crumbling}) after it. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void capeWithCrumbling(SubmitNodeCollector collector, Model model, Object state, PoseStack pose,
            RenderType type, int light, int overlay, int outline, Object crumbling) {
        if (!(state instanceof AvatarRenderState avatar)
                || !WavyCape.submit(collector, model, avatar, pose, type, light, overlay, outline)) {
            Across.submitModel(collector, model, state, pose, type, light, overlay, outline, crumbling);
        }
        if (state instanceof AvatarRenderState avatar) {
            GlowLayer.cape(collector, model, avatar, pose, outline);
        }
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
