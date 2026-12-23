package to.fenek.skins.game;

import to.fenek.skins.invite.Menu;
import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.gui.components.ScrollableLayout;
import net.minecraft.client.gui.layouts.GridLayout;
import net.minecraft.client.gui.layouts.HeaderAndFooterLayout;
import net.minecraft.client.gui.layouts.Layout;
import net.minecraft.client.gui.layouts.LayoutElement;
import net.minecraft.client.gui.screens.Screen;

/**
 * "Invite a friend over the internet" on the screen that opens a world to LAN, in 26.x. Up to
 * 26.2 that screen has room over its two buttons at the bottom, as before ({@link InviteMenu}).
 * From 26.3 the switch is in "World Options", a list that scrolls: the button is the last row of
 * its last part, "Multiplayer", and scrolls with it.
 */
public final class LanMenu {
    /** The list's rows have two columns; a button over both is as wide as the game's own. */
    private static final int COLUMNS = 2;
    private static final int HEIGHT = 20;
    private static final int GAP = 5;

    private LanMenu() {}

    /** The screen is laid out. */
    public static void show(Screen screen) {
        try {
            ScrollableLayout area = held(screen, ScrollableLayout.class);
            if (area == null) {
                HeaderAndFooterLayout layout = held(screen, HeaderAndFooterLayout.class);
                if (layout == null) {
                    InviteMenu.lan(screen);
                } else {
                    // 26.2 draws a line over its bottom part: the button stays clear of it.
                    InviteMenu.lan(screen, layout.getFooterHeight() + GAP + HEIGHT);
                }
            } else if (Menu.shown(Menu.LAN)) {
                GridLayout network = network(held(area, Layout.class));
                if (network != null) {
                    network.addChild(InviteMenu.wide(Menu.LAN), rows(network), 0, 1, COLUMNS);
                    Method again = screen.getClass().getDeclaredMethod("repositionElements");
                    again.setAccessible(true);
                    again.invoke(screen);
                }
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            InviteMenu.failed(e);
        }
    }

    /** The list's second part; null in a world of another's, which has only the first. */
    private static GridLayout network(Layout list) {
        List<GridLayout> parts = new ArrayList<>();
        if (list != null) {
            list.visitChildren(part -> {
                if (part instanceof GridLayout grid) {
                    parts.add(grid);
                }
            });
        }
        return parts.size() < 2 ? null : parts.get(parts.size() - 1);
    }

    /** The rows taken: a heading over both columns, then two to a row. */
    private static int rows(GridLayout part) {
        List<LayoutElement> held = new ArrayList<>();
        part.visitChildren(held::add);
        return 1 + (held.size() - 1 + COLUMNS - 1) / COLUMNS;
    }

    /** What an object holds of a type, by the field's own type; null when it has no such field. */
    private static <T> T held(Object owner, Class<T> type) throws ReflectiveOperationException {
        for (Field field : owner.getClass().getDeclaredFields()) {
            if (field.getType() == type) {
                field.setAccessible(true);
                return type.cast(field.get(owner));
            }
        }
        return null;
    }
}
