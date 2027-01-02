package to.fenek.skins.game;

import to.fenek.skins.parental.ChatGuard;
import to.fenek.skins.parental.PlayClock;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import net.minecraft.client.Minecraft;
import net.minecraft.util.text.ITextComponent;
import net.minecraft.util.text.Style;
import net.minecraft.util.text.TextComponentString;
import net.minecraft.util.text.TextComponentTranslation;
import net.minecraft.util.text.TextFormatting;
import net.minecraft.util.text.event.ClickEvent;
import net.minecraft.util.text.event.HoverEvent;

/**
 * Parental control in the game for Minecraft 1.9.4 to 1.12.2 (MCP names): the safe chat's
 * changes to each line the chat hook passes through {@link #filter}, and the play clock's line
 * above the hotbar and its quit. Both do nothing unless the launcher asked for them. The hooks
 * give the game's objects as {@code Object}, so they name no class of the game's.
 */
public final class SafeLine {
    /** The game's own screenshot line with its words ({@link ShotLine}): passed as it is. */
    private static Object kept;

    private SafeLine() {}

    /** The next line is the game's own screenshot line: the game's thread only. */
    static void keep(Object line) {
        kept = line;
    }

    /**
     * Whether the screenshot line is as the game makes it, with nothing a server added: no other
     * parts, no hover or shift-click text, and the file's own name as its text.
     */
    static boolean asMade(ITextComponent line, ITextComponent file, String name) {
        return line.getSiblings().isEmpty() && file.getSiblings().isEmpty() && name.equals(file.getUnformattedText())
                && !unsafe(line.getStyle()) && file.getStyle().getHoverEvent() == null && file.getStyle().getInsertion() == null;
    }

    /** Starts the play clock, if the launcher asked for it: called as the mod starts. */
    public static void start() {
        PlayClock.start(new PlayClock.Game() {
            @Override
            public String language() {
                return Minecraft.getMinecraft().gameSettings.language;
            }

            @Override
            public void overlay(final String text) {
                later(new Runnable() {
                    @Override
                    public void run() {
                        Object gui = Minecraft.getMinecraft().ingameGUI;
                        if (gui != null) {
                            showAbove(gui, text);
                        }
                    }
                });
            }

            @Override
            public void quit() {
                later(new Runnable() {
                    @Override
                    public void run() {
                        Minecraft.getMinecraft().shutdown();
                    }
                });
            }
        });
    }

    /** Runs this on the game's own thread. */
    static void later(Runnable task) {
        Minecraft.getMinecraft().addScheduledTask(task);
    }

    /**
     * The line above the hotbar, by the game GUI's one method that takes a String and a
     * boolean: its name is not the same in every release this layer is built for.
     */
    private static void showAbove(Object gui, String text) {
        try {
            for (Method method : gui.getClass().getMethods()) {
                Class<?>[] params = method.getParameterTypes();
                if (!Modifier.isStatic(method.getModifiers()) && method.getReturnType() == void.class
                        && params.length == 2 && params[0] == String.class && params[1] == boolean.class) {
                    method.invoke(gui, text, false);
                    return;
                }
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            // No line above the hotbar, then; the launcher still ends the game.
        }
    }

    /** The line as it goes into the chat. */
    public static Object filter(Object message) {
        try {
            if (!(message instanceof ITextComponent) || !ChatGuard.on()) {
                return message;
            }
            if (message == kept) {
                // Its file's name and the two words are the game's and ours; its link opens the picture.
                kept = null;
                return message;
            }
            ITextComponent line = (ITextComponent) message;
            Minecraft mc = Minecraft.getMinecraft();
            String language = mc.gameSettings.language;
            if (line instanceof TextComponentTranslation) {
                TextComponentTranslation translation = (TextComponentTranslation) line;
                boolean said = ChatGuard.chatKey(translation.getKey());
                if (said && line.getSiblings().isEmpty()) {
                    return words(line, translation, language);
                }
                if (!said && mc.getIntegratedServer() != null && line.getSiblings().isEmpty()) {
                    // The game's own text in the game's own world (a remote server writes such
                    // lines itself): a death, an advancement, a command's answer. A guest
                    // chooses its names, so each argument is checked as a chat line's are.
                    return words(line, translation, language);
                }
            }
            ChatGuard.Result result = ChatGuard.check(shown(line), language);
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind == ChatGuard.Kind.CHANGED || unsafe(line, 0)) {
                return new TextComponentString(result.text);
            }
            return message;
        } catch (RuntimeException | LinkageError e) {
            // A line that cannot be read cannot be checked: the game may still draw a part of it.
            return ChatGuard.on() ? hidden("\u2026") : message;
        }
    }

    /**
     * A line someone wrote, or the game's own line in its own world: each of the key's arguments
     * (a name, the words, an item's name) is checked, and only those that change or open a web
     * page are replaced.
     */
    private static Object words(ITextComponent message, TextComponentTranslation translation, String language) {
        Object[] args = translation.getFormatArgs();
        Object[] changed = args.clone();
        boolean any = false;
        String[] texts = new String[args.length];
        for (int i = 0; i < args.length; i++) {
            Object arg = args[i];
            String text = shown(arg);
            ChatGuard.Result result = ChatGuard.check(text, language);
            texts[i] = result.text;
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind != ChatGuard.Kind.KEPT || (arg instanceof ITextComponent && unsafe((ITextComponent) arg, 0))) {
                changed[i] = new TextComponentString(result.text);
                any = true;
            }
        }
        // Words split between the arguments are read together too, as they stand after their own
        // check: whatever still changes there was split between them.
        ChatGuard.Result whole = ChatGuard.check(String.join(" ", texts), language);
        if (whole.kind == ChatGuard.Kind.HIDDEN) {
            return hidden(whole.text);
        }
        if (whole.kind == ChatGuard.Kind.CHANGED) {
            return new TextComponentString(whole.text);
        }
        // The rebuilt line has no style: the line's own web link and hover are not kept.
        ITextComponent line = new TextComponentTranslation(translation.getKey(), changed);
        // The key may be a map's own words, not the game's: the line is checked as it shows too.
        ChatGuard.Result drawn = ChatGuard.check(shown(any ? line : message), language);
        if (drawn.kind == ChatGuard.Kind.HIDDEN) {
            return hidden(drawn.text);
        }
        if (drawn.kind == ChatGuard.Kind.CHANGED) {
            return new TextComponentString(drawn.text);
        }
        if (!any && !unsafe(message.getStyle())) {
            return message;
        }
        return line;
    }

    /**
     * What the game draws of a part of a line: each of its pieces read on its own, as the game
     * reads them, so a colour sign at a piece's end never takes the next piece's first letter.
     */
    private static String shown(Object part) {
        if (!(part instanceof ITextComponent)) {
            return ChatGuard.piece(String.valueOf(part));
        }
        StringBuilder b = new StringBuilder();
        for (Object piece : (ITextComponent) part) {
            b.append(ChatGuard.closedPiece(((ITextComponent) piece).getUnformattedComponentText()));
        }
        return b.toString();
    }

    private static Object hidden(String text) {
        ITextComponent line = new TextComponentString(text);
        line.setStyle(new Style().setColor(TextFormatting.GRAY).setItalic(true));
        return line;
    }

    /**
     * Whether any part of the line has a click, a hover or a shift-click text: what they carry
     * is never checked, so such a part is not kept.
     */
    private static boolean unsafe(ITextComponent component, int depth) {
        if (depth > 32) {
            return true;
        }
        if (unsafe(component.getStyle())) {
            return true;
        }
        if (component instanceof TextComponentTranslation) {
            for (Object arg : ((TextComponentTranslation) component).getFormatArgs()) {
                if (arg instanceof ITextComponent && unsafe((ITextComponent) arg, depth + 1)) {
                    return true;
                }
            }
        }
        for (Object sibling : component.getSiblings()) {
            if (sibling instanceof ITextComponent && unsafe((ITextComponent) sibling, depth + 1)) {
                return true;
            }
        }
        return false;
    }

    /** Whether this part has its own click, hover or shift-click text. */
    private static boolean unsafe(Style style) {
        if (style == null) {
            return false;
        }
        ClickEvent click = style.getClickEvent();
        HoverEvent hover = style.getHoverEvent();
        return click != null || hover != null || style.getInsertion() != null;
    }

    /** Plain words as this release's component. */
    static Object words(String text) {
        return new TextComponentString(text);
    }

    /** The game's language, as its options keep it. */
    static String lang() {
        return Minecraft.getMinecraft().gameSettings.language;
    }
}
