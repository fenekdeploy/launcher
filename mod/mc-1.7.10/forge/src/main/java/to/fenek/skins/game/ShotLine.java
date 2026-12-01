package to.fenek.skins.game;

import to.fenek.skins.shot.Shots;
import java.io.File;
import net.minecraft.client.Minecraft;
import net.minecraft.util.IChatComponent;
import net.minecraft.util.ChatStyle;
import net.minecraft.util.ChatComponentText;
import net.minecraft.util.ChatComponentTranslation;
import net.minecraft.util.EnumChatFormatting;
import net.minecraft.event.ClickEvent;
import net.minecraft.event.HoverEvent;

/**
 * [Copy] and [To a friend] after the game's "Saved screenshot" line ({@link Shots}) for
 * Minecraft 1.7.10 (MCP names): the chat hook passes each line it adds through {@link #line},
 * the chat screen's click hook each clicked word's event through {@link #ours}. 1.7.10 has no
 * page-change event, so a word suggests its page number: what a click would type into the chat
 * should no hook take it. The hooks give the game's objects as {@code Object}.
 */
public final class ShotLine {
    /** How a line goes into the chat: the method the chat hook rewrote. */
    public interface Sink {
        void add(Object line);
    }

    private static volatile Sink sink;

    private ShotLine() {}

    /** The line as it goes into the chat: the screenshot's own with the two words after it. */
    public static Object line(Object message, Sink into) {
        try {
            sink = into;
            if (!(message instanceof ChatComponentTranslation)) {
                return message;
            }
            ChatComponentTranslation translation = (ChatComponentTranslation) message;
            Object[] args = translation.getFormatArgs();
            if (!Shots.KEY.equals(translation.getKey()) || args.length != 1 || !(args[0] instanceof IChatComponent)) {
                return message;
            }
            ClickEvent open = ((IChatComponent) args[0]).getChatStyle().getChatClickEvent();
            if (open == null || open.getAction() != ClickEvent.Action.OPEN_FILE || open.getValue() == null) {
                return message;
            }
            String path = open.getValue();
            Shots.Word[] words = Shots.words(new File(path).getName(), path,
                    Minecraft.getMinecraft().gameSettings.language);
            if (words == null) {
                return message;
            }
            boolean asMade = SafeLine.asMade(translation, (IChatComponent) args[0], new File(path).getName());
            for (Shots.Word word : words) {
                translation.appendSibling(new ChatComponentText(" "));
                IChatComponent text = new ChatComponentText(word.text);
                text.setChatStyle(new ChatStyle().setColor(EnumChatFormatting.GREEN)
                        .setChatClickEvent(new ClickEvent(ClickEvent.Action.SUGGEST_COMMAND, Integer.toString(word.page)))
                        .setChatHoverEvent(new HoverEvent(HoverEvent.Action.SHOW_TEXT, new ChatComponentText(word.hint))));
                translation.appendSibling(text);
            }
            if (asMade) {
                SafeLine.keep(message);
            }
            return message;
        } catch (RuntimeException | LinkageError e) {
            return message;
        }
    }

    /** Whether the player clicked one of the words: then the game does nothing more with it. */
    public static boolean ours(Object event) {
        if (!(event instanceof ClickEvent)) {
            return false;
        }
        ClickEvent click = (ClickEvent) event;
        return click.getAction() == ClickEvent.Action.SUGGEST_COMMAND && Shots.click(click.getValue(), ShotLine::say);
    }

    /** A grey line under it, on the game's thread. */
    private static void say(final String text) {
        final Sink into = sink;
        if (into != null) {
            Minecraft.getMinecraft().func_152344_a(new Runnable() {
                @Override
                public void run() {
                    IChatComponent line = new ChatComponentText(text);
                    line.setChatStyle(new ChatStyle().setColor(EnumChatFormatting.GRAY));
                    into.add(line);
                }
            });
        }
    }
}
