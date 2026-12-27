package to.fenek.skins.game;

import to.fenek.skins.shot.Shots;
import net.minecraft.client.gui.GuiNewChat;
import net.minecraft.util.IChatComponent;

/**
 * What the coremod's rewrites of the chat and of the screen call for the screenshot words
 * ({@link ShotLine}), with the game's objects as {@code Object}: the coremod names no class of
 * the layer's but this one. Both classes mark their rewrite in their static initializer
 * ({@link #hook}), and the words come only with both marked.
 */
public final class ShotHooks {
    private static volatile boolean chat;
    private static volatile boolean click;

    private ShotHooks() {}

    /** From a rewritten class's static initializer: {@code chat} or {@code click}. */
    public static void hook(String kind) {
        if ("chat".equals(kind)) {
            chat = true;
        } else if ("click".equals(kind)) {
            click = true;
        }
    }

    /**
     * First thing in {@code GuiNewChat.printChatMessage}: the line goes through the safe chat
     * and the screenshot line gets its words.
     */
    public static Object shot(Object message, Object into) {
        if (chat && !click && into != null) {
            // The chat screen's class loads only when a player first opens the chat, and with
            // it the coremod's click rewrite: loaded now, before the first screenshot line.
            try {
                Class.forName("net.minecraft.client.gui.GuiChat", true, into.getClass().getClassLoader());
            } catch (ClassNotFoundException | LinkageError | RuntimeException e) {
                // No clicks rewritten: the line stays as it is.
            }
        }
        if (chat && click && into instanceof GuiNewChat) {
            Shots.hooked();
            final GuiNewChat target = (GuiNewChat) into;
            message = ShotLine.line(message, new ShotLine.Sink() {
                @Override
                public void add(Object line) {
                    target.printChatMessage((IChatComponent) line);
                }
            });
        }
        // The safe chat after the words, whatever their hooks: the game's own screenshot
        // line passes it as it is.
        return SafeLine.filter(message);
    }

    /**
     * First thing in {@code GuiNewChat.printChatMessageWithOptionalDeletion}: the game writes
     * the answer to a Tab press there itself, so it goes through the safe chat too. A line
     * that came through {@link #shot} passes unchanged.
     */
    public static Object printed(Object message, Object into) {
        return SafeLine.filter(message);
    }

    /** After each click-event getter in the screen: a click on one of the words is the launcher's, the screen sees none. */
    public static Object clicked(Object event, Object screen) {
        return ShotLine.ours(event) ? null : event;
    }
}
