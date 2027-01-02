package to.fenek.skins.touch;

import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.Arrays;
import java.util.Collections;
import java.util.IdentityHashMap;
import java.util.List;
import java.util.Optional;
import java.util.Set;

/**
 * Where the open menu's buttons, fields and rows are on the screen, so the phone's own keys
 * step aside only when a menu reaches them. Any mod's menu made of the game's own parts is
 * read the same way as the game's: the menu is asked, point by point, whether something of it
 * is there.
 *
 * <p>The parts are found by the shape of the game's two interfaces, never by a method's name,
 * which changes with the release and the loader: a holder has one method that gives a list and one
 * that gives what is at a point, a part has one that takes a point and answers yes or no.
 */
public final class Cover {
    /** The points' distance in the menus' own units: a button is 20 high. */
    static final int STEP = 8;
    /** The most points in a row; a wide screen with a small interface gets a bigger step. */
    static final int MOST_ACROSS = 80;
    /** The most parts of a menu asked; a list counts as one, however long. */
    static final int MOST_PARTS = 200;
    /** A mod's menu with fewer parts than this draws the rest by itself, out of our sight. */
    static final int LEAST_PARTS = 3;
    /** Said in place of the rows when a menu's places cannot be known. */
    static final String UNKNOWN = "?";

    private Cover() {}

    /** A part of the menu, or a list of them. Older releases answer from their buttons. */
    public interface Part {
        /** What can be pressed at a point (a button, a row of a list), or {@code null}. */
        Object at(double x, double y);
    }

    /**
     * The line {@code "width height step row row ..."}: the menus' size, the points' distance
     * and for each row of points (the first at half a step) its bits, a hexadecimal digit for
     * four points, the leftmost point the highest bit. {@code "width height ?"} for a mod's
     * menu that draws itself; {@code null} when the size makes no sense.
     */
    static String line(List<Part> parts, int[] gui, boolean foreign) {
        if (parts == null || gui == null || gui.length != 2 || gui[0] < 1 || gui[1] < 1
            || gui[0] > 100000 || gui[1] > 100000) {
            return null;
        }
        int width = gui[0];
        int height = gui[1];
        int longest = Math.max(width, height);
        int step = Math.max(STEP, (longest + MOST_ACROSS - 1) / MOST_ACROSS);
        int across = Math.max(1, width / step);
        int down = Math.max(1, height / step);
        int count = Math.min(parts.size(), MOST_PARTS);
        Set<Object> shown = Collections.newSetFromMap(new IdentityHashMap<Object, Boolean>());
        StringBuilder rows = new StringBuilder();
        for (int row = 0; row < down; row++) {
            double y = row * step + step / 2.0;
            rows.append(' ');
            int digit = 0;
            for (int col = 0; col < across; col++) {
                double x = col * step + step / 2.0;
                boolean there = false;
                for (int i = 0; i < count && !(there && shown.size() >= LEAST_PARTS); i++) {
                    Object one = parts.get(i).at(x, y);
                    if (one != null) {
                        there = true;
                        shown.add(one);
                    }
                }
                digit = digit << 1 | (there ? 1 : 0);
                if (col % 4 == 3) {
                    rows.append(Character.forDigit(digit, 16));
                    digit = 0;
                }
            }
            if (across % 4 != 0) {
                rows.append(Character.forDigit(digit << 4 - across % 4, 16));
            }
        }
        String size = width + " " + height + " ";
        return foreign && shown.size() < LEAST_PARTS ? size + UNKNOWN : size + step + rows;
    }

    /**
     * Whether a menu is a mod's: its class is in a package that is not the game's. The game's
     * own classes have no package where their names are scrambled.
     */
    static boolean foreign(Object screen) {
        String name = screen.getClass().getName();
        return name.indexOf('.') > 0 && !name.startsWith("net.minecraft.") && !name.startsWith("com.mojang.");
    }

    /**
     * Adds the parts of {@code screen}. A part that holds others (a list) counts by those, as
     * the game's lists reach over the whole width and their rows do not.
     *
     * @param part the game's interface of whatever takes a click
     * @param holder the game's interface of whatever holds such parts
     */
    public static void read(Object screen, Class<?> part, Class<?> holder, List<Part> into) {
        Method list = only(holder, List.class);
        final Method within = only(holder, Optional.class, double.class, double.class);
        final Method over = only(part, boolean.class, double.class, double.class);
        if (list == null || within == null || over == null) {
            throw new LinkageError("the menus' parts have another shape");
        }
        Object held = ask(list, screen);
        if (held == null) {
            return;
        }
        // Copied, as the game may change it meanwhile.
        for (final Object child : ((List<?>) held).toArray()) {
            if (into.size() >= MOST_PARTS) {
                return;
            }
            if (holder.isInstance(child)) {
                into.add(new Part() {
                    @Override
                    public Object at(double x, double y) {
                        Object row = ask(within, child, x, y);
                        return row == null ? null : ((Optional<?>) row).orElse(null);
                    }
                });
            } else if (part.isInstance(child)) {
                into.add(new Part() {
                    @Override
                    public Object at(double x, double y) {
                        return Boolean.TRUE.equals(ask(over, child, x, y)) ? child : null;
                    }
                });
            }
        }
    }

    private static Object ask(Method method, Object of, Object... with) {
        try {
            return method.invoke(of, with);
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
        } catch (InvocationTargetException e) {
            throw new IllegalStateException(e.getCause());
        }
    }

    /** The one method of an interface with this shape, or {@code null}. */
    private static Method only(Class<?> of, Class<?> gives, Class<?>... takes) {
        Method found = null;
        for (Method method : of.getMethods()) {
            if (method.getReturnType() != gives || Modifier.isStatic(method.getModifiers())
                || method.isBridge() || !Arrays.equals(method.getParameterTypes(), takes)) {
                continue;
            }
            if (found != null) {
                return null;
            }
            found = method;
        }
        return found;
    }
}
