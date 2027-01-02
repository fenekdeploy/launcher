package to.fenek.skins.game;

import to.fenek.skins.invite.Menu;
import to.fenek.skins.touch.Cover;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.gui.GuiButton;
import net.minecraft.client.gui.GuiScreen;

/**
 * "Invite friends" in the pause menu and on the "Open to LAN" screen ({@link Menu}) for 1.7.10
 * to 1.13.2; {@code menu/} has the one for 1.14 on, laid out alike. The end of each screen's
 * {@code initGui()} calls in here. A button's place is in fields these releases name in two
 * ways, so they are found by where a button made with known numbers keeps them.
 */
public final class InviteMenu {
    /** The game's menu rows: a button's height, and with the gap under it. */
    private static final int HEIGHT = 20;
    private static final int ROW = 24;
    /** The pause menu's own wide buttons are 200 wide. */
    private static final int WIDE = 150;
    private static final int LAN_WIDTH = 310;
    /** An id none of the two screens knows: they do nothing with a press on it. */
    static final int ID = 0x46454e;
    /** The place of a button, found once: x, y, width and height. */
    private static volatile Field[] place;

    private InviteMenu() {}

    /** The pause menu is laid out: the button goes over "Save and Quit", which moves a row down. */
    public static void pause(GuiScreen screen) {
        try {
            if (!Menu.shown(Menu.PAUSE)) {
                return;
            }
            List<GuiButton> buttons = buttons(screen);
            GuiButton last = null;
            for (GuiButton button : buttons) {
                if (at(button, 2) >= WIDE && (last == null || at(button, 1) > at(last, 1))) {
                    last = button;
                }
            }
            if (last == null) {
                return;
            }
            int x = at(last, 0);
            int y = at(last, 1);
            int width = at(last, 2);
            if (y + ROW + HEIGHT > screen.height) {
                return;
            }
            for (GuiButton button : buttons) {
                int top = at(button, 1);
                // What another mod put beside or under that button goes down with it.
                if (top + at(button, 3) > y && top < y + 2 * ROW && at(button, 0) < x + width + ROW
                        && at(button, 0) + at(button, 2) > x - ROW) {
                    place()[1].setInt(button, top + ROW);
                }
            }
            put(screen, last, new InviteButton(Menu.PAUSE, x, y, width, HEIGHT));
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            failed(e);
        }
    }

    /** The "Open to LAN" screen is laid out: the button goes over its two at the bottom. */
    public static void lan(GuiScreen screen) {
        try {
            if (!Menu.shown(Menu.LAN)) {
                return;
            }
            int x = screen.width / 2 - LAN_WIDTH / 2;
            int y = screen.height - 54;
            GuiButton under = null;
            for (GuiButton button : buttons(screen)) {
                int top = at(button, 1);
                if (top + at(button, 3) > y && top < y + HEIGHT && at(button, 0) < x + LAN_WIDTH
                        && at(button, 0) + at(button, 2) > x) {
                    // Something is there already.
                    return;
                }
                if (under == null && top >= y + HEIGHT) {
                    under = button;
                }
            }
            if (under != null) {
                put(screen, under, new InviteButton(Menu.LAN, x, y, LAN_WIDTH, HEIGHT));
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            failed(e);
        }
    }

    private static void failed(Throwable e) {
        System.err.println("Fenek Skins: no invite button (" + e.getClass().getSimpleName() + ")");
    }

    private static int at(GuiButton button, int which) throws ReflectiveOperationException {
        return place()[which].getInt(button);
    }

    private static Field[] place() throws ReflectiveOperationException {
        Field[] known = place;
        if (known != null) {
            return known;
        }
        int[] numbers = {1013, 1019, 1021, 1031};
        GuiButton probe = new InviteButton(Menu.PAUSE, numbers[0], numbers[1], numbers[2], numbers[3]);
        Field[] found = new Field[numbers.length];
        for (Field field : GuiButton.class.getDeclaredFields()) {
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

    /** The screen's lists: its buttons, and in 1.13.2 what takes the clicks too. */
    private static List<List<Object>> lists(GuiScreen screen) throws ReflectiveOperationException {
        List<List<Object>> lists = new ArrayList<>();
        for (Field field : GuiScreen.class.getDeclaredFields()) {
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

    private static List<GuiButton> buttons(GuiScreen screen) throws ReflectiveOperationException {
        List<GuiButton> buttons = new ArrayList<>();
        for (List<Object> list : lists(screen)) {
            for (Object each : list) {
                if (each instanceof GuiButton && !buttons.contains(each)) {
                    buttons.add((GuiButton) each);
                }
            }
        }
        return buttons;
    }

    /** The first button of a screen gets other words. */
    static void rename(GuiScreen screen, String text) throws ReflectiveOperationException {
        for (GuiButton button : buttons(screen)) {
            button.displayString = text;
            return;
        }
    }

    /** The buttons a menu shows, for the phone's own keys to step aside ({@link Cover}). */
    static void parts(GuiScreen screen, List<Cover.Part> into) throws ReflectiveOperationException {
        for (final GuiButton button : buttons(screen)) {
            if (!button.visible) {
                continue;
            }
            final int left = at(button, 0);
            final int top = at(button, 1);
            final int right = left + at(button, 2);
            final int bottom = top + at(button, 3);
            into.add(new Cover.Part() {
                @Override
                public Object at(double x, double y) {
                    return x >= left && y >= top && x < right && y < bottom ? button : null;
                }
            });
        }
    }

    /** The button goes into each list that holds {@code next}, right before it. */
    private static void put(GuiScreen screen, GuiButton next, GuiButton button) throws ReflectiveOperationException {
        for (List<Object> list : lists(screen)) {
            int index = list.indexOf(next);
            if (index >= 0) {
                list.add(index, button);
            }
        }
    }
}
