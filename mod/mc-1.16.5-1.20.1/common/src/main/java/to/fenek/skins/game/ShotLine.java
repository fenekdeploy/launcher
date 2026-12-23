package to.fenek.skins.game;

import to.fenek.skins.shot.Shots;
import com.google.gson.JsonArray;
import com.google.gson.JsonObject;
import java.io.File;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.ClickEvent;
import net.minecraft.network.chat.Component;
import net.minecraft.network.chat.Style;

/**
 * [Copy] and [To a friend] after the game's "Saved screenshot" line ({@link Shots}) for
 * Minecraft 1.14 to 1.20.1: the chat hook passes each line it adds through {@link #line}, the
 * screen's click hook each clicked word's event through {@link #ours}.
 *
 * <p>The layer is built against each of these releases, whose chat components changed twice
 * (1.16, 1.19), so this calls only what all of them have. The rest is found by type, never by
 * name: the translation's key (its one String field equal to {@link Shots#KEY}) and arguments
 * (its Object[] field), on the line or on its contents (1.19 on); the words are made from JSON
 * by the one static String-taking method of {@code Component.Serializer} that gives a component.
 */
public final class ShotLine {
    /** How a line goes into the chat: the method the chat hook rewrote, in this release's names. */
    public interface Sink {
        void add(Component line);
    }

    private static volatile Sink sink;
    private static volatile Method fromJson;
    private static volatile Boolean clickable;

    private ShotLine() {}

    /** The line as it goes into the chat: the screenshot's own with the two words after it. */
    public static Component line(Component message, Sink into) {
        try {
            sink = into;
            Object[] args = translation(message);
            if (args == null || args.length != 1 || !(args[0] instanceof Component)) {
                return message;
            }
            Style style = ((Component) args[0]).getStyle();
            ClickEvent open = style == null ? null : style.getClickEvent();
            if (open == null || open.getAction() != ClickEvent.Action.OPEN_FILE || open.getValue() == null) {
                return message;
            }
            String path = open.getValue();
            Shots.Word[] words = Shots.words(new File(path).getName(), path, Minecraft.getInstance().options.languageCode);
            if (words == null) {
                return message;
            }
            // The game's line as the game makes it, and nothing a server added to it.
            Component file = (Component) args[0];
            Style own = message.getStyle();
            boolean asMade = message.getSiblings().isEmpty() && file.getSiblings().isEmpty()
                    && new File(path).getName().equals(file.getString())
                    && (own == null || (own.getClickEvent() == null && own.getHoverEvent() == null && own.getInsertion() == null))
                    && style.getHoverEvent() == null && style.getInsertion() == null;
            JsonObject line = text("");
            JsonArray extra = new JsonArray();
            for (Shots.Word word : words) {
                extra.add(text(" "));
                JsonObject one = text(word.text);
                one.addProperty("color", "green");
                JsonObject click = new JsonObject();
                click.addProperty("action", "change_page");
                click.addProperty("value", Integer.toString(word.page));
                one.add("clickEvent", click);
                JsonObject hover = new JsonObject();
                hover.addProperty("action", "show_text");
                hover.add("value", text(word.hint));
                one.add("hoverEvent", hover);
                extra.add(one);
            }
            line.add("extra", extra);
            Component made = json(line);
            if (made == null) {
                return message;
            }
            List<Component> siblings = message.getSiblings();
            siblings.add(made);
            if (asMade) {
                SafeLine.keep(message);
            }
            return message;
        } catch (RuntimeException | LinkageError | ReflectiveOperationException e) {
            return message;
        }
    }

    /**
     * Whether this release's screen takes a click by its style (1.16 on), which the Mixin's
     * click hook needs; before, a Mixin jar gets no words.
     */
    public static boolean clickable() {
        Boolean known = clickable;
        if (known == null) {
            boolean found = false;
            try {
                for (Method method : Screen.class.getMethods()) {
                    Class<?>[] params = method.getParameterTypes();
                    found |= params.length == 1 && params[0] == Style.class && method.getReturnType() == boolean.class;
                }
            } catch (RuntimeException | LinkageError e) {
                found = false;
            }
            clickable = known = found;
        }
        return known;
    }

    /** Whether the player clicked one of the words: then the game does nothing more with it. */
    public static boolean ours(ClickEvent event) {
        return event != null && event.getAction() == ClickEvent.Action.CHANGE_PAGE
                && Shots.click(event.getValue(), ShotLine::say);
    }

    /** A grey line under it, on the game's thread. */
    private static void say(String text) {
        Sink into = sink;
        if (into == null) {
            return;
        }
        Minecraft.getInstance().execute(() -> {
            JsonObject line = text(text);
            line.addProperty("color", "gray");
            try {
                Component made = json(line);
                if (made != null) {
                    into.add(made);
                }
            } catch (RuntimeException | LinkageError | ReflectiveOperationException e) {
                // No grey line, then.
            }
        });
    }

    /** Plain text as a component. */
    static Component component(String text) throws ReflectiveOperationException {
        return json(text(text));
    }

    private static JsonObject text(String text) {
        JsonObject object = new JsonObject();
        object.addProperty("text", text);
        return object;
    }

    /** The component this JSON makes, through {@code Component.Serializer}. */
    private static Component json(JsonObject json) throws ReflectiveOperationException {
        Method method = fromJson;
        if (method == null) {
            for (Method each : Component.Serializer.class.getMethods()) {
                Class<?>[] params = each.getParameterTypes();
                if (Modifier.isStatic(each.getModifiers()) && params.length == 1 && params[0] == String.class
                        && Component.class.isAssignableFrom(each.getReturnType())) {
                    method = each;
                    break;
                }
            }
            if (method == null) {
                return null;
            }
            fromJson = method;
        }
        Object made = method.invoke(null, json.toString());
        return made instanceof Component ? (Component) made : null;
    }

    /** The arguments of the line's translation when its key is the screenshot line's, else null. */
    private static Object[] translation(Object message) throws IllegalAccessException {
        Object[] args = argsIfShot(message);
        if (args != null) {
            return args;
        }
        // 1.19 on: the translation is the component's contents.
        for (Class<?> type = message.getClass(); type != null && type != Object.class; type = type.getSuperclass()) {
            for (Field field : type.getDeclaredFields()) {
                if (Modifier.isStatic(field.getModifiers()) || field.getType().isPrimitive()
                        || field.getType() == String.class || List.class.isAssignableFrom(field.getType())
                        || field.getType() == Style.class) {
                    continue;
                }
                field.setAccessible(true);
                Object value = field.get(message);
                if (value != null && value != message) {
                    args = argsIfShot(value);
                    if (args != null) {
                        return args;
                    }
                }
            }
        }
        return null;
    }

    private static Object[] argsIfShot(Object holder) throws IllegalAccessException {
        boolean key = false;
        Object[] args = null;
        for (Class<?> type = holder.getClass(); type != null && type != Object.class; type = type.getSuperclass()) {
            for (Field field : type.getDeclaredFields()) {
                if (Modifier.isStatic(field.getModifiers())) {
                    continue;
                }
                if (field.getType() == String.class) {
                    field.setAccessible(true);
                    key |= Shots.KEY.equals(field.get(holder));
                } else if (field.getType() == Object[].class) {
                    field.setAccessible(true);
                    args = (Object[]) field.get(holder);
                }
            }
        }
        return key ? args : null;
    }
}
