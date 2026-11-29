package to.fenek.skins.game;

import to.fenek.skins.parental.ChatGuard;
import to.fenek.skins.parental.PlayClock;
import net.minecraft.ChatFormatting;
import net.minecraft.client.Minecraft;
import net.minecraft.client.multiplayer.ClientPacketListener;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.MutableComponent;
import net.minecraft.network.chat.Style;
import net.minecraft.network.chat.contents.TranslatableContents;
import net.minecraft.network.protocol.game.ClientboundSetActionBarTextPacket;

/**
 * Parental control in the game for Minecraft 1.21.9 and 1.21.10: the safe chat's changes to each
 * line the chat hook passes through {@link #filter}, and the play clock's line above the
 * hotbar and its quit. Both do nothing unless the launcher asked for them.
 */
public final class SafeLine {
    /** Set by the hook of addMessage(Component), whose line is the server's or the game's. */
    private static boolean system;

    /** The game's own screenshot line with its words ({@link ShotLine}): passed as it is. */
    private static Component kept;

    private SafeLine() {}

    /** The next line is the game's own screenshot line: the game's thread only. */
    static void keep(Component line) {
        kept = line;
    }

    /** The next line comes from addMessage(Component): the game's thread only. */
    public static void systemNext() {
        system = true;
    }

    /** Whether the line now being added was a player's: the game's thread only. */
    public static boolean takePlayer() {
        boolean was = system;
        system = false;
        return !was;
    }

    /** Starts the play clock, if the launcher asked for it: called as the mod starts. */
    public static void start() {
        PlayClock.start(new PlayClock.Game() {
            @Override
            public String language() {
                return Minecraft.getInstance().options.languageCode;
            }

            @Override
            public void overlay(String text) {
                Minecraft mc = Minecraft.getInstance();
                mc.execute(() -> {
                    // The packet a server sends for /title actionbar: the same in every release here.
                    ClientPacketListener connection = mc.getConnection();
                    if (connection != null) {
                        new ClientboundSetActionBarTextPacket(Component.literal(text)).handle(connection);
                    }
                });
            }

            @Override
            public void quit() {
                Minecraft mc = Minecraft.getInstance();
                mc.execute(mc::stop);
            }
        });
    }

    /**
     * The line as it goes into the chat. {@code player} is true for a line a player sent
     * (signed or not), false for the server's own lines.
     */
    public static Component filter(Component message, boolean player) {
        try {
            if (message == null || !ChatGuard.on()) {
                return message;
            }
            if (message == kept) {
                // Its file's name and the two words are the game's and ours; its link opens the picture.
                kept = null;
                return message;
            }
            Minecraft mc = Minecraft.getInstance();
            String language = mc.options.languageCode;
            if (message.getContents() instanceof TranslatableContents translatable) {
                if (ChatGuard.chatKey(translatable.getKey()) && message.getSiblings().isEmpty()) {
                    return words(message, translatable, language);
                }
                if (!player && !ChatGuard.chatKey(translatable.getKey()) && mc.getSingleplayerServer() != null
                        && message.getSiblings().isEmpty()) {
                    // The game's own text in the game's own world (a remote server writes such
                    // lines itself): a death, an advancement, a command's answer. Its key is the
                    // game's, but a guest chooses its names, so each argument is checked
                    // as a chat line's are.
                    return words(message, translatable, language);
                }
            }
            ChatGuard.Result result = ChatGuard.check(message.getString(), language);
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind == ChatGuard.Kind.CHANGED || unsafe(message)) {
                return Component.literal(result.text);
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
    private static Component words(Component message, TranslatableContents translatable, String language) {
        Object[] args = translatable.getArgs();
        Object[] changed = args.clone();
        boolean any = false;
        String[] texts = new String[args.length];
        for (int i = 0; i < args.length; i++) {
            Object arg = args[i];
            texts[i] = arg instanceof Component c ? c.getString() : String.valueOf(arg);
            ChatGuard.Result result = ChatGuard.check(texts[i], language);
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind != ChatGuard.Kind.KEPT || (arg instanceof Component w && unsafe(w))) {
                changed[i] = Component.literal(result.text);
                any = true;
            }
        }
        // Words split between the arguments are read together too.
        ChatGuard.Result whole = ChatGuard.check(String.join(" ", texts), language);
        if (whole.kind == ChatGuard.Kind.HIDDEN) {
            return hidden(whole.text);
        }
        if (whole.kind == ChatGuard.Kind.CHANGED && !any) {
            return Component.literal(whole.text);
        }
        if (!any && !unsafe(message.getStyle())) {
            return message;
        }
        // The line's own click, hover and shift-click text, a server's choice, are never kept.
        MutableComponent line = Component.translatable(translatable.getKey(), changed);
        Style style = message.getStyle() == null ? Style.EMPTY : message.getStyle();
        return line.setStyle(style.withClickEvent(null).withHoverEvent(null).withInsertion(null));
    }

    private static Component hidden(String text) {
        return Component.literal(text).withStyle(ChatFormatting.GRAY, ChatFormatting.ITALIC);
    }

    /**
     * Whether any part of the line has a click, a hover or a shift-click text: what they carry
     * is never checked, so such a part is not kept.
     */
    private static boolean unsafe(Component component) {
        return unsafe(component, 0);
    }

    private static boolean unsafe(Component component, int depth) {
        if (depth > 32) {
            return true;
        }
        Style style = component.getStyle();
        if (unsafe(style)) {
            return true;
        }
        if (component.getContents() instanceof TranslatableContents translatable) {
            for (Object arg : translatable.getArgs()) {
                if (arg instanceof Component c && unsafe(c, depth + 1)) {
                    return true;
                }
            }
        }
        for (Component sibling : component.getSiblings()) {
            if (unsafe(sibling, depth + 1)) {
                return true;
            }
        }
        return false;
    }

    /** Whether this part has its own click, hover or shift-click text. */
    private static boolean unsafe(Style style) {
        return style != null
                && (style.getClickEvent() != null || style.getHoverEvent() != null || style.getInsertion() != null);
    }
}
