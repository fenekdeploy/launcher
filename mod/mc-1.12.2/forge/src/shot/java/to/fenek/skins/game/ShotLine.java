package to.fenek.skins.game;

import to.fenek.skins.shot.Shots;
import java.io.File;
import net.minecraft.client.Minecraft;
import net.minecraft.util.text.ITextComponent;
import net.minecraft.util.text.Style;
import net.minecraft.util.text.TextComponentString;
import net.minecraft.util.text.TextComponentTranslation;
import net.minecraft.util.text.TextFormatting;
import net.minecraft.util.text.event.ClickEvent;
import net.minecraft.util.text.event.HoverEvent;

/**
 * [Copy] and [To a friend] after the game's "Saved screenshot" line ({@link Shots}) for
 * Minecraft 1.9.4 to 1.12.2 (MCP names): the chat hook passes each line it adds through
 * {@link #line}, the screen's click hook each clicked word's event through {@link #ours}. The
 * hooks give the game's objects as {@code Object}, so they name no class of the game's.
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
            if (!(message instanceof TextComponentTranslation)) {
                return message;
            }
            TextComponentTranslation translation = (TextComponentTranslation) message;
            Object[] args = translation.getFormatArgs();
            if (!Shots.KEY.equals(translation.getKey()) || args.length != 1 || !(args[0] instanceof ITextComponent)) {
                return message;
            }
            ClickEvent open = ((ITextComponent) args[0]).getStyle().getClickEvent();
            if (open == null || open.getAction() != ClickEvent.Action.OPEN_FILE || open.getValue() == null) {
                return message;
            }
            String path = open.getValue();
            Shots.Word[] words = Shots.words(new File(path).getName(), path,
                    Minecraft.getMinecraft().gameSettings.language);
            if (words == null) {
                return message;
            }
            boolean asMade = SafeLine.asMade(translation, (ITextComponent) args[0], new File(path).getName());
            for (Shots.Word word : words) {
                translation.appendSibling(new TextComponentString(" "));
                ITextComponent text = new TextComponentString(word.text);
                text.setStyle(new Style().setColor(TextFormatting.GREEN)
                        .setClickEvent(new ClickEvent(ClickEvent.Action.CHANGE_PAGE, Integer.toString(word.page)))
                        .setHoverEvent(new HoverEvent(HoverEvent.Action.SHOW_TEXT, new TextComponentString(word.hint))));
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
        return click.getAction() == ClickEvent.Action.CHANGE_PAGE && Shots.click(click.getValue(), ShotLine::say);
    }

    /** A grey line under it, on the game's thread. */
    private static void say(final String text) {
        final Sink into = sink;
        if (into != null) {
            Minecraft.getMinecraft().addScheduledTask(new Runnable() {
                @Override
                public void run() {
                    ITextComponent line = new TextComponentString(text);
                    line.setStyle(new Style().setColor(TextFormatting.GRAY));
                    into.add(line);
                }
            });
        }
    }
}
