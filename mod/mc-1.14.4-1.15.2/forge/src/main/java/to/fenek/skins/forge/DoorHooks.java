package to.fenek.skins.forge;

import to.fenek.skins.game.InviteHost;
import to.fenek.skins.game.InviteMenu;
import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.invite.Invite;
import to.fenek.skins.shot.Shots;
import com.mojang.authlib.GameProfile;
import java.net.SocketAddress;
import net.minecraft.client.gui.components.ChatComponent;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;

/**
 * What the invite door's server methods call on Forge 1.14.2 to 1.16.4, which has no
 * Mixin: the coremod {@code fenekskins-invite-door.js} rewrites the calls in. The game's
 * own objects come as {@code Object}, so the coremod names no class but the game's targets.
 * Each class the coremod rewrote marks its hook in its static initializer, and the door opens
 * only with all three marked. The screenshot words' two hooks ({@code fenekskins-shot.js})
 * are called and marked the same way.
 */
public final class DoorHooks {
    private static volatile boolean chat;
    private static volatile boolean click;

    private DoorHooks() {}

    /** From the static initializers the screenshot words' coremod rewrote: {@code chat} or {@code click}. */
    public static void shotHook(String kind) {
        if ("chat".equals(kind)) {
            chat = true;
        } else if ("click".equals(kind)) {
            click = true;
        }
    }

    /**
     * First thing in {@code NewChatGui.printChatMessage}: the line goes through the safe chat
     * and the screenshot line gets its words.
     */
    public static Component shot(Component message, Object into) {
        // The words first: the game's own screenshot line then passes the safe chat as it is.
        try {
            if (chat && click && into instanceof ChatComponent) {
                Shots.hooked();
                ChatComponent target = (ChatComponent) into;
                message = ShotLine.line(message, target::addMessage);
            }
        } catch (LinkageError e) {
            // No words, then; the line still goes through the safe chat.
        }
        try {
            return SafeLine.system(message);
        } catch (LinkageError e) {
            return message;
        }
    }

    /** After each {@code Style.getClickEvent()} in {@code Screen}: a click on one of the words is the launcher's. */
    public static ClickEvent clicked(ClickEvent event, Object screen) {
        try {
            return ShotLine.ours(event) ? null : event;
        } catch (LinkageError e) {
            return event;
        }
    }

    /** The end of the pause menu's {@code init}: "Invite friends" goes in. */
    public static void pauseMenu(Object screen) {
        try {
            InviteMenu.pause((Screen) screen);
        } catch (LinkageError e) {
            // The menu as the game made it.
        }
    }

    /** The end of the "Open to LAN" screen's {@code init}. */
    public static void lanMenu(Object screen) {
        try {
            InviteMenu.lan((Screen) screen);
        } catch (LinkageError e) {
            // The screen as the game made it.
        }
    }

    /** After {@code NetworkSystem.addLocalEndpoint}: the single-player world's in-memory connection. */
    public static SocketAddress local(SocketAddress address, Object listener) {
        try {
            return Invite.local(address, listener, Client.HOST);
        } catch (LinkageError e) {
            // The game layer does not link in this release: the world opens, without a door.
            return address;
        }
    }

    /** In place of {@code isServerInOnlineMode} in {@code ServerLoginNetHandler.processLoginStart}. */
    public static boolean auth(boolean online, Object login) {
        return Invite.auth(online, login);
    }

    /** After {@code IntegratedServer.getPublic}. */
    public static boolean published(boolean published, Object server) {
        return Invite.published(published);
    }

    /** After {@code PlayerList.canSendCommands}, the one path to a player's rights in these releases. */
    public static boolean op(boolean op, Object players, GameProfile profile) {
        return Invite.op(op, profile == null ? null : profile.getName());
    }

    /** Made on the first single-player world only: a dedicated server never loads the client's classes. */
    private static final class Client {
        static final InviteHost HOST = new InviteHost(false, Invite.AUTH, Invite.PUBLISHED, Invite.OP);
    }
}
