package to.fenek.skins.game;

import to.fenek.skins.invite.Menu;
import java.lang.reflect.Constructor;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.components.AbstractWidget;
import net.minecraft.client.gui.components.Button;
import net.minecraft.client.gui.screens.Screen;

/**
 * "Invite friends" in the pause menu and on the "Open to LAN" screen ({@link Menu}), for every
 * release from 1.14 on. The end of each screen's {@code init()} calls in here.
 *
 * <p>One source for all of them, and one jar runs on several, so a button is made, put in and
 * moved by what the classes hold, never by a name that changed: its builder or its
 * constructor by their parameters, the screen's lists by what is in them, and a button's place
 * by the fields where a button made with known numbers keeps them.
 */
public final class InviteMenu {
    /** The game's menu rows: a button's height, and with the gap under it. */
    private static final int HEIGHT = 20;
    private static final int ROW = 24;
    /** The pause menu's own wide buttons are 204 wide; an icon beside them is not one. */
    private static final int WIDE = 150;
    private static final int LAN_WIDTH = 308;
    /** The place of a button, found once: x, y, width and height. */
    private static volatile Field[] place;

    private InviteMenu() {}

    /** The pause menu is laid out: the button goes over "Save and Quit", which moves a row down. */
    public static void pause(Screen screen) {
        try {
            if (!Menu.shown(Menu.PAUSE)) {
                return;
            }
            List<AbstractWidget> widgets = widgets(screen);
            AbstractWidget last = null;
            for (AbstractWidget widget : widgets) {
                if (widget instanceof Button && at(widget, 2) >= WIDE && (last == null || at(widget, 1) > at(last, 1))) {
                    last = widget;
                }
            }
            // Without its menu (F3 + Esc) the screen has no buttons.
            if (last == null) {
                return;
            }
            int x = at(last, 0);
            int y = at(last, 1);
            int width = at(last, 2);
            if (y + ROW + HEIGHT > screen.height) {
                return;
            }
            for (AbstractWidget widget : widgets) {
                int top = at(widget, 1);
                // What another mod put beside or under that button goes down with it.
                if (top + at(widget, 3) > y && top < y + 2 * ROW && at(widget, 0) < x + width + ROW
                        && at(widget, 0) + at(widget, 2) > x - ROW) {
                    place()[1].setInt(widget, top + ROW);
                }
            }
            put(screen, last, button(Menu.PAUSE, x, y, width));
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            failed(e);
        }
    }

    /** The "Open to LAN" screen is laid out: the button goes over its two at the bottom. */
    public static void lan(Screen screen) {
        lan(screen, 54);
    }

    /** The same for a screen whose bottom part is another height: the button's top is this far from the end. */
    static void lan(Screen screen, int fromEnd) {
        try {
            if (!Menu.shown(Menu.LAN)) {
                return;
            }
            int x = screen.width / 2 - LAN_WIDTH / 2;
            int y = screen.height - fromEnd;
            AbstractWidget under = null;
            for (AbstractWidget widget : widgets(screen)) {
                int top = at(widget, 1);
                if (top + at(widget, 3) > y && top < y + HEIGHT && at(widget, 0) < x + LAN_WIDTH
                        && at(widget, 0) + at(widget, 2) > x) {
                    // Something is there already.
                    return;
                }
                if (under == null && top >= y + HEIGHT) {
                    under = widget;
                }
            }
            if (under != null) {
                put(screen, under, button(Menu.LAN, x, y, LAN_WIDTH));
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            failed(e);
        }
    }

    /** The button of the "Open to LAN" screen for a layout that gives it its place (26.3 on). */
    static Button wide(String which) throws ReflectiveOperationException {
        return button(which, 0, 0, LAN_WIDTH);
    }

    static void failed(Throwable e) {
        System.err.println("Fenek Skins: no invite button (" + e.getClass().getSimpleName() + ")");
    }

    private static Button button(String which, int x, int y, int width) throws ReflectiveOperationException {
        final String lang = Minecraft.getInstance().options.languageCode;
        return make(Menu.text(which, lang), x, y, width, HEIGHT,
                button -> Menu.press(lang, text -> Minecraft.getInstance().execute(() -> say(button, text))));
    }

    /** A button's new words: the one method of a button that takes only them. */
    private static void say(Button button, String text) {
        try {
            for (Method method : AbstractWidget.class.getDeclaredMethods()) {
                Class<?>[] params = method.getParameterTypes();
                if (!Modifier.isStatic(method.getModifiers()) && method.getReturnType() == void.class
                        && params.length == 1 && words(params[0])) {
                    method.setAccessible(true);
                    method.invoke(button, title(params[0], text));
                    return;
                }
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            failed(e);
        }
    }

    /** The first button of a screen gets other words. */
    static void rename(Screen screen, String text) throws ReflectiveOperationException {
        for (AbstractWidget widget : widgets(screen)) {
            if (widget instanceof Button) {
                say((Button) widget, text);
                return;
            }
        }
    }

    /** Whether a button's words are given as this: text before 1.16, a component from then on. */
    private static boolean words(Class<?> type) {
        return type == String.class || type == net.minecraft.network.chat.Component.class;
    }

    private static Object title(Class<?> type, String text) throws ReflectiveOperationException {
        return type == String.class ? text : ShotLine.component(text);
    }

    /** A button: through its builder where there is one (1.19.3 on), else its constructor. */
    private static Button make(String text, int x, int y, int width, int height, Button.OnPress press)
            throws ReflectiveOperationException {
        for (Method method : Button.class.getDeclaredMethods()) {
            Class<?>[] params = method.getParameterTypes();
            if (!Modifier.isStatic(method.getModifiers()) || params.length != 2 || !words(params[0])
                    || params[1] != Button.OnPress.class) {
                continue;
            }
            Object builder = method.invoke(null, title(params[0], text), press);
            Class<?> type = method.getReturnType();
            for (Method bounds : type.getDeclaredMethods()) {
                Class<?>[] four = bounds.getParameterTypes();
                if (four.length == 4 && four[0] == int.class && four[1] == int.class && four[2] == int.class
                        && four[3] == int.class && bounds.getReturnType() == type) {
                    bounds.invoke(builder, x, y, width, height);
                    for (Method build : type.getDeclaredMethods()) {
                        if (build.getParameterTypes().length == 0 && build.getReturnType() == Button.class) {
                            return (Button) build.invoke(builder);
                        }
                    }
                }
            }
        }
        for (Constructor<?> made : Button.class.getConstructors()) {
            Class<?>[] params = made.getParameterTypes();
            if (params.length == 6 && words(params[4]) && params[5] == Button.OnPress.class) {
                return (Button) made.newInstance(x, y, width, height, title(params[4], text), press);
            }
        }
        throw new NoSuchMethodException("button");
    }

    private static int at(AbstractWidget widget, int which) throws ReflectiveOperationException {
        return place()[which].getInt(widget);
    }

    private static Field[] place() throws ReflectiveOperationException {
        Field[] known = place;
        if (known != null) {
            return known;
        }
        int[] numbers = {1013, 1019, 1021, 1031};
        Button probe = make("", numbers[0], numbers[1], numbers[2], numbers[3], button -> { });
        Field[] found = new Field[numbers.length];
        for (Field field : AbstractWidget.class.getDeclaredFields()) {
            if (Modifier.isStatic(field.getModifiers()) || field.getType() != int.class) {
                continue;
            }
            field.setAccessible(true);
            for (int i = 0; i < numbers.length; i++) {
                if (field.getInt(probe) == numbers[i]) {
                    found[i] = field;
                }
            }
        }
        for (Field field : found) {
            if (field == null) {
                throw new NoSuchFieldException("place");
            }
        }
        place = found;
        return found;
    }

    /** The screen's lists: what takes clicks, what is drawn, and from 1.17 what is narrated. */
    private static List<List<Object>> lists(Screen screen) throws ReflectiveOperationException {
        List<List<Object>> lists = new ArrayList<>();
        for (Field field : Screen.class.getDeclaredFields()) {
            if (Modifier.isStatic(field.getModifiers()) || !List.class.isAssignableFrom(field.getType())) {
                continue;
            }
            field.setAccessible(true);
            @SuppressWarnings("unchecked")
            List<Object> list = (List<Object>) field.get(screen);
            if (list != null) {
                lists.add(list);
            }
        }
        return lists;
    }

    private static List<AbstractWidget> widgets(Screen screen) throws ReflectiveOperationException {
        List<AbstractWidget> widgets = new ArrayList<>();
        for (List<Object> list : lists(screen)) {
            for (Object each : list) {
                if (each instanceof AbstractWidget && index(widgets, each) < 0) {
                    widgets.add((AbstractWidget) each);
                }
            }
        }
        return widgets;
    }

    /** The button goes into each list that holds {@code next}, right before it: Tab goes top to bottom. */
    private static void put(Screen screen, AbstractWidget next, Button button) throws ReflectiveOperationException {
        for (List<Object> list : lists(screen)) {
            int index = index(list, next);
            if (index >= 0) {
                list.add(index, button);
            }
        }
    }

    private static int index(List<?> list, Object one) {
        for (int i = 0; i < list.size(); i++) {
            if (list.get(i) == one) {
                return i;
            }
        }
        return -1;
    }
}
