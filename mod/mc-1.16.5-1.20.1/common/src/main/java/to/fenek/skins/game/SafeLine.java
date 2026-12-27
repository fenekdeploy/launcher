package to.fenek.skins.game;

import to.fenek.skins.parental.ChatGuard;
import to.fenek.skins.parental.PlayClock;
import com.google.gson.JsonObject;
import com.google.gson.JsonPrimitive;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.HoverEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.Style;

/**
 * Parental control in the game for Minecraft 1.14 to 1.20.1: the safe chat's changes
 * to each line the chat hook passes through {@link #system} or {@link #player}, and the play
 * clock's line above the hotbar and its quit. Both do nothing unless the launcher asked for
 * them.
 *
 * <p>One jar serves releases whose chat components changed twice (1.16, 1.19), so, as in
 * {@link ShotLine}, this calls only what all of them have: a translation's key and arguments
 * are found by type (its String and Object[] fields, on the line or on its contents from 1.19
 * on), and new lines are made from JSON by {@code Component.Serializer}.
 */
public final class SafeLine {
    /**
     * The line the hook of addMessage(Component) passed on (1.19.1 on) to the addMessage that a
     * player's line comes to directly: that one leaves this very line as it is. Kept as the line,
     * not a flag, so a line another mod stopped there never lets the next player's line through.
     */
    private static Component done;

    private static volatile Method fromJson;
    private static volatile Method toJson;

    /** The game's own screenshot line with its words ({@link ShotLine}): passed as it is. */
    private static Component kept;

    private SafeLine() {}

    /** The next line is the game's own screenshot line: the game's thread only. */
    static void keep(Component line) {
        kept = line;
    }

    /** Starts the play clock, if the launcher asked for it: called as the mod starts. */
    public static void start() {
        PlayClock.start(new PlayClock.Game() {
            @Override
            public String language() {
                return Minecraft.getInstance().options.languageCode;
            }

            @Override
            public void overlay(final String text) {
                final Minecraft mc = Minecraft.getInstance();
                mc.execute(() -> {
                    try {
                        Component line = json(text(text).toString());
                        if (line != null && mc.gui != null) {
                            mc.gui.setOverlayMessage(line, false);
                        }
                    } catch (RuntimeException | LinkageError | ReflectiveOperationException e) {
                        // No line above the hotbar, then; the launcher still ends the game.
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

    /** First thing in addMessage(Component): a line from the server or the game. The game's thread. */
    public static Component system(Component message) {
        Component out;
        if (message != null && message == kept) {
            // Its file's name and the two words are the game's and ours; its link opens the picture.
            kept = null;
            out = message;
        } else {
            out = filter(message, false);
        }
        done = out;
        return out;
    }

    /**
     * First thing in addMessage(Component, MessageSignature, GuiMessageTag) (1.19.1 on), where a
     * player's line comes directly and the others from addMessage(Component), already checked.
     */
    public static Component player(Component message) {
        Component checked = done;
        done = null;
        if (message != null && message == checked) {
            return message;
        }
        return filter(message, true);
    }

    /**
     * The line as it goes into the chat. {@code player} is true for a line a player sent, false
     * for one that may be the game's own text.
     */
    static Component filter(Component message, boolean player) {
        try {
            if (message == null || !ChatGuard.on()) {
                return message;
            }
            Minecraft mc = Minecraft.getInstance();
            String language = mc.options.languageCode;
            Translation translation = Translation.of(message);
            if (translation != null) {
                boolean said = translation.key != null && ChatGuard.chatKey(translation.key);
                if (said && message.getSiblings().isEmpty()) {
                    return words(message, translation, language);
                }
                if (!player && !said && translation.key != null && mc.getSingleplayerServer() != null
                        && message.getSiblings().isEmpty()) {
                    // The game's own text in the game's own world (a remote server writes such
                    // lines itself): a death, an advancement, a command's answer. A guest
                    // chooses its names, so each argument is checked as a chat line's are.
                    return words(message, translation, language);
                }
            }
            ChatGuard.Result result = checked(message, language);
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind == ChatGuard.Kind.CHANGED || unsafe(message, 0)) {
                Component line = json(text(result.text).toString());
                return line == null ? message : line;
            }
            return message;
        } catch (RuntimeException | LinkageError | ReflectiveOperationException e) {
            return message;
        }
    }

    /**
     * A line someone wrote, or the game's own line in its own world: each of the key's arguments
     * (a name, the words, an item's name) is checked, and only those that change or open a web
     * page are replaced.
     */
    private static Component words(Component message, Translation translation, String language)
            throws ReflectiveOperationException {
        Object[] args = translation.args;
        String[] replaced = new String[args.length];
        boolean any = false;
        String[] texts = new String[args.length];
        for (int i = 0; i < args.length; i++) {
            Object arg = args[i];
            ChatGuard.Result result = checked(arg, language);
            texts[i] = result.text;
            if (result.kind == ChatGuard.Kind.HIDDEN) {
                return hidden(result.text);
            }
            if (result.kind != ChatGuard.Kind.KEPT || (arg instanceof Component && unsafe((Component) arg, 0))) {
                replaced[i] = result.text;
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
            Component line = json(text(whole.text).toString());
            return line == null ? plain(message, language) : line;
        }
        if (!any) {
            // The key may be a map's own words, not the game's: the line is checked as it shows too.
            Component drawn = drawn(message, language);
            if (drawn != null) {
                return drawn;
            }
            if (!unsafe(message.getStyle())) {
                return message;
            }
        }
        // The rebuilt line has no style: the line's own web link and hover are not kept.
        StringBuilder json = new StringBuilder("{\"translate\":").append(new JsonPrimitive(translation.key))
                .append(",\"with\":[");
        for (int i = 0; i < args.length; i++) {
            if (i > 0) {
                json.append(',');
            }
            Object arg = args[i];
            if (replaced[i] != null) {
                json.append(text(replaced[i]));
            } else if (arg instanceof Component) {
                String made = serialized((Component) arg);
                if (made == null) {
                    return plain(message, language);
                }
                json.append(made);
            } else {
                json.append(new JsonPrimitive(String.valueOf(arg)));
            }
        }
        json.append("]}");
        Component line = json(json.toString());
        if (line == null) {
            return plain(message, language);
        }
        Component drawn = any ? drawn(line, language) : null;
        return drawn == null ? line : drawn;
    }

    /** What stands in for a line whose arguments passed but which must not show as it is; else null. */
    private static Component drawn(Component line, String language) throws ReflectiveOperationException {
        ChatGuard.Result result = checked(line, language);
        if (result.kind == ChatGuard.Kind.KEPT) {
            return null;
        }
        Component made = result.kind == ChatGuard.Kind.HIDDEN ? hidden(result.text) : json(text(result.text).toString());
        return made == null ? plain(line, language) : made;
    }

    /** The whole line as checked plain words when its parts could not be kept: never as sent. */
    private static Component plain(Component message, String language) throws ReflectiveOperationException {
        Component line = json(text(checked(message, language).text).toString());
        return line == null ? message : line;
    }

    /**
     * What the game draws of a part of a line: each of its pieces read on its own, as the game
     * reads them, so a colour sign at a piece's end never takes the next piece's first letter.
     */
    private static String shown(Object part, boolean eat) {
        if (!(part instanceof Component)) {
            return ChatGuard.piece(String.valueOf(part));
        }
        return shown((Component) part, 0, eat);
    }

    /**
     * A part checked both ways a colour sign may be read: piece by piece as above, and with every
     * sign taking the letter after it, as the game does inside a piece it draws whole. Where the
     * pieces of a translation cannot be told apart, the stronger of the two answers stands.
     */
    private static ChatGuard.Result checked(Object part, String language) {
        return ChatGuard.stronger(
                ChatGuard.check(shown(part, false), language), ChatGuard.check(shown(part, true), language));
    }

    /**
     * A part's own text and then each of its following parts, the way every release here names
     * them: its whole text ends with the texts of the parts that follow it.
     */
    private static String shown(Component part, int depth, boolean eat) {
        String all = part.getString();
        // A translation's own text holds its arguments, pieces of their own: a sign there is read alone.
        boolean codes = eat || !filled(part);
        List<Component> following = part.getSiblings();
        if (following.isEmpty() || depth > 32) {
            return ChatGuard.piece(all, codes);
        }
        StringBuilder tail = new StringBuilder();
        for (Component next : following) {
            tail.append(next.getString());
        }
        if (!all.endsWith(tail.toString())) {
            return ChatGuard.piece(all, eat);
        }
        StringBuilder b = new StringBuilder(ChatGuard.piece(all.substring(0, all.length() - tail.length()), codes));
        for (Component next : following) {
            b.append(shown(next, depth + 1, eat));
        }
        return b.toString();
    }

    /** Whether the part is a translation with arguments; when that cannot be told, it may be. */
    private static boolean filled(Component part) {
        try {
            Translation translation = Translation.of(part);
            return translation != null && translation.args.length > 0;
        } catch (IllegalAccessException | RuntimeException e) {
            return true;
        }
    }

    private static Component hidden(String text) throws ReflectiveOperationException {
        JsonObject line = text(text);
        line.addProperty("color", "gray");
        line.addProperty("italic", true);
        Component made = json(line.toString());
        if (made == null) {
            throw new IllegalStateException("no component from JSON");
        }
        return made;
    }

    /**
     * Whether any part of the line has a click, a hover or a shift-click text: what they carry
     * is never checked, so such a part is not kept.
     */
    private static boolean unsafe(Component component, int depth) throws IllegalAccessException {
        if (depth > 32) {
            return true;
        }
        if (unsafe(component.getStyle())) {
            return true;
        }
        Translation translation = Translation.of(component);
        if (translation != null) {
            for (Object arg : translation.args) {
                if (arg instanceof Component && unsafe((Component) arg, depth + 1)) {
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

    private static JsonObject text(String text) {
        JsonObject object = new JsonObject();
        object.addProperty("text", text);
        return object;
    }

    /** The component this JSON makes, through {@code Component.Serializer}. */
    private static Component json(String json) throws ReflectiveOperationException {
        Method method = fromJson;
        if (method == null) {
            method = serializer(String.class, Component.class);
            if (method == null) {
                return null;
            }
            fromJson = method;
        }
        Object made = method.invoke(null, json);
        return made instanceof Component ? (Component) made : null;
    }

    /** The component as JSON, through {@code Component.Serializer}. */
    private static String serialized(Component component) throws ReflectiveOperationException {
        Method method = toJson;
        if (method == null) {
            method = serializer(Component.class, String.class);
            if (method == null) {
                return null;
            }
            toJson = method;
        }
        Object made = method.invoke(null, component);
        return made instanceof String ? (String) made : null;
    }

    /** The one static method of {@code Component.Serializer} from {@code in} to {@code out}. */
    private static Method serializer(Class<?> in, Class<?> out) {
        for (Method each : Component.Serializer.class.getMethods()) {
            Class<?>[] params = each.getParameterTypes();
            if (Modifier.isStatic(each.getModifiers()) && params.length == 1 && params[0] == in
                    && out.isAssignableFrom(each.getReturnType())) {
                return each;
            }
        }
        return null;
    }

    /** A translation's key and arguments, found by type. */
    static final class Translation {
        final String key;
        final Object[] args;

        private Translation(String key, Object[] args) {
            this.key = key;
            this.args = args;
        }

        /** The line's translation, on the line itself (to 1.18) or on its contents (1.19 on); else null. */
        static Translation of(Object message) throws IllegalAccessException {
            Translation found = on(message);
            if (found != null) {
                return found;
            }
            for (Class<?> type = message.getClass(); type != null && type != Object.class; type = type.getSuperclass()) {
                for (Field field : type.getDeclaredFields()) {
                    if (Modifier.isStatic(field.getModifiers()) || field.getType().isPrimitive()
                            || field.getType() == String.class || List.class.isAssignableFrom(field.getType())
                            || field.getType() == Style.class || field.getType() == Object[].class) {
                        continue;
                    }
                    field.setAccessible(true);
                    Object value = field.get(message);
                    if (value != null && value != message && !(value instanceof Component)) {
                        found = on(value);
                        if (found != null) {
                            return found;
                        }
                    }
                }
            }
            return null;
        }

        /**
         * The holder's Object[] field and its String field that is a chat line's key (else its
         * first String, the key of 1.18 and before and of 1.19's contents, before the fallback).
         */
        private static Translation on(Object holder) throws IllegalAccessException {
            List<String> strings = new ArrayList<>();
            Object[] args = null;
            boolean array = false;
            for (Class<?> type = holder.getClass(); type != null && type != Object.class; type = type.getSuperclass()) {
                for (Field field : type.getDeclaredFields()) {
                    if (Modifier.isStatic(field.getModifiers())) {
                        continue;
                    }
                    if (field.getType() == String.class) {
                        field.setAccessible(true);
                        strings.add((String) field.get(holder));
                    } else if (field.getType() == Object[].class) {
                        field.setAccessible(true);
                        args = (Object[]) field.get(holder);
                        array = true;
                    }
                }
            }
            if (!array || args == null) {
                return null;
            }
            String key = strings.isEmpty() ? null : strings.get(0);
            for (String each : strings) {
                if (each != null && ChatGuard.chatKey(each)) {
                    key = each;
                }
            }
            return new Translation(key, args);
        }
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
