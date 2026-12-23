package to.fenek.skins.game;

import to.fenek.skins.shot.Shots;
import net.minecraft.ChatFormatting;
import net.minecraft.client.Minecraft;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.HoverEvent;
import net.minecraft.network.chat.MutableComponent;
import net.minecraft.network.chat.Style;
import net.minecraft.network.chat.contents.TranslatableContents;

/**
 * [Copy] and [To a friend] after the game's "Saved screenshot" line ({@link Shots}), for
 * Minecraft 1.21.9 and 1.21.10: the chat hook passes each line it adds through {@link #line},
 * the chat screen's click hook each clicked word's event through {@link #ours}.
 */
public final class ShotLine {
    /** How a line goes into the chat: the method the chat hook rewrote, in this release's names. */
    public interface Sink {
        void add(Component line);
    }

    private static volatile Sink sink;

    private ShotLine() {}

    /** The line as it goes into the chat: the screenshot's own with the two words after it. */
    public static Component line(Component message, Sink into) {
        try {
            sink = into;
            if (!(message.getContents() instanceof TranslatableContents translatable)
                    || !Shots.KEY.equals(translatable.getKey()) || translatable.getArgs().length != 1
                    || !(translatable.getArgs()[0] instanceof Component file)
                    || !(file.getStyle().getClickEvent() instanceof ClickEvent.OpenFile open)) {
                return message;
            }
            Shots.Word[] words = Shots.words(file.getString(), open.path(), Minecraft.getInstance().options.languageCode);
            if (words == null) {
                return message;
            }
            // The game's line as the game makes it, and nothing a server added to it.
            Style own = message.getStyle();
            boolean asMade = message.getSiblings().isEmpty() && file.getSiblings().isEmpty()
                    && own.getClickEvent() == null && own.getHoverEvent() == null && own.getInsertion() == null
                    && file.getStyle().getHoverEvent() == null && file.getStyle().getInsertion() == null;
            MutableComponent line = message.copy();
            for (Shots.Word word : words) {
                line.append(" ").append(Component.literal(word.text).withStyle(Style.EMPTY.withColor(ChatFormatting.GREEN)
                        .withClickEvent(new ClickEvent.ChangePage(word.page))
                        .withHoverEvent(new HoverEvent.ShowText(Component.literal(word.hint)))));
            }
            if (asMade) {
                SafeLine.keep(line);
            }
            return line;
        } catch (RuntimeException | LinkageError e) {
            return message;
        }
    }

    /** Whether the player clicked one of the words: then the game does nothing more with it. */
    public static boolean ours(ClickEvent event) {
        return event instanceof ClickEvent.ChangePage page && Shots.click(Integer.toString(page.page()), ShotLine::say);
    }

    /** A grey line under it, on the game's thread. */
    private static void say(String text) {
        Sink into = sink;
        if (into != null) {
            Minecraft.getInstance().execute(() -> into.add(Component.literal(text).withStyle(ChatFormatting.GRAY)));
        }
    }

    /** Plain text as a component. */
    static Component component(String text) {
        return Component.literal(text);
    }
}
