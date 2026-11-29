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
    private SafeLine() {}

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

    private static void later(Runnable task) {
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
                    // lines itself): a death, an advancement, a command's answer. Its key is the
                    // game's, but a guest chooses its names, so each argument is checked
                    // as a chat line's are.
                    return words(line, translation, language);
                }
            }
            ChatGuard.Result result = ChatGuard.check(line.getUnformattedText(), language);
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind == ChatGuard.Kind.CHANGED || unsafe(line, 0)) {
                return new TextComponentString(result.text);
            }
            return message;
        } catch (RuntimeException | LinkageError e) {
            return message;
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
            String text = arg instanceof ITextComponent ? ((ITextComponent) arg).getUnformattedText() : String.valueOf(arg);
            texts[i] = text;
            ChatGuard.Result result = ChatGuard.check(text, language);
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind != ChatGuard.Kind.KEPT || (arg instanceof ITextComponent && unsafe((ITextComponent) arg, 0))) {
                changed[i] = new TextComponentString(result.text);
                any = true;
            }
        }
        // Words split between the arguments are read together too.
        ChatGuard.Result whole = ChatGuard.check(String.join(" ", texts), language);
        if (whole.kind == ChatGuard.Kind.HIDDEN) {
            return hidden(whole.text);
        }
        if (whole.kind == ChatGuard.Kind.CHANGED && !any) {
            return new TextComponentString(whole.text);
        }
        if (!any && !unsafe(message.getStyle())) {
            return message;
        }
        // The rebuilt line has no style: the line's own web link and hover are not kept.
        return new TextComponentTranslation(translation.getKey(), changed);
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
}
