package to.fenek.skins.touch;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;

/**
 * Where an open container's slots are on the screen, so the arrow in the menus on a
 * phone stops in a slot's middle. The slots' corners inside the container's picture are
 * public in every release; where that picture starts is kept in the container screen's own
 * fields ({@code leftPos}, {@code topPos}), which have other names in every release and
 * loader, and on Android come in no fixed order. So they are found by what they hold: the
 * picture's size ({@code imageWidth}, {@code imageHeight}, at least {@link #LEAST_IMAGE}),
 * its top centred on the screen, and its left centred or moved right by the recipe book.
 * Only one such set of fields is believed; with none or two the arrow moves freely.
 */
public final class Slots {
    /** The most slots said; a big modded chest has a few hundred. */
    static final int MOST = 400;
    /** The smallest container picture: the hopper's is 176 by 133. */
    static final int LEAST_IMAGE = 100;
    /** The most fields looked at; the container screen has about twenty. */
    static final int MOST_FIELDS = 40;
    /** How far the open recipe book moves the picture right (vanilla's 77). */
    static final int BOOK = 77;

    private Slots() {}

    /**
     * The line {@code "width height x y x y ..."}: the menus' size and each active slot's
     * top left corner on the screen, in the menus' own units; {@code null} when the
     * picture's place is not known for sure or anything is out of bounds.
     */
    static String line(Object container, Class<?> base, int[] gui, int[] local) {
        if (container == null || base == null || gui == null || gui.length != 2 || local == null
            || local.length % 2 != 0 || !base.isInstance(container)) {
            return null;
        }
        int width = gui[0];
        int height = gui[1];
        if (width < 1 || height < 1 || width > 100000 || height > 100000) {
            return null;
        }
        int[] origin = origin(container, base, width, height);
        if (origin == null) {
            return null;
        }
        StringBuilder out = new StringBuilder();
        out.append(width).append(' ').append(height);
        int said = 0;
        for (int i = 0; i + 1 < local.length && said < MOST; i += 2) {
            long x = (long) origin[0] + local[i];
            long y = (long) origin[1] + local[i + 1];
            if (x < 0 || y < 0 || x > width || y > height) {
                continue;
            }
            out.append(' ').append(x).append(' ').append(y);
            said++;
        }
        return said == 0 ? null : out.toString();
    }

    /** The picture's top left corner, or {@code null} unless exactly one set of fields fits. */
    static int[] origin(Object container, Class<?> base, int width, int height) {
        List<Integer> values = new ArrayList<Integer>();
        Field[] fields;
        try {
            fields = base.getDeclaredFields();
        } catch (SecurityException e) {
            return null;
        }
        for (Field field : fields) {
            if (field.getType() != int.class || Modifier.isStatic(field.getModifiers())) {
                continue;
            }
            if (values.size() >= MOST_FIELDS) {
                return null;
            }
            try {
                field.setAccessible(true);
                values.add(field.getInt(container));
            } catch (RuntimeException | IllegalAccessException e) {
                return null;
            }
        }
        return origin(values, width, height);
    }

    /** {@link #origin(Object, Class, int, int)} over the fields' values alone. */
    static int[] origin(List<Integer> values, int width, int height) {
        int[] found = null;
        int n = values.size();
        for (int w = 0; w < n; w++) {
            int imageWidth = values.get(w);
            if (imageWidth < LEAST_IMAGE || imageWidth > width) {
                continue;
            }
            for (int h = 0; h < n; h++) {
                int imageHeight = values.get(h);
                if (h == w || imageHeight < LEAST_IMAGE || imageHeight > height) {
                    continue;
                }
                int top = (height - imageHeight) / 2;
                int centred = (width - imageWidth) / 2;
                for (int l = 0; l < n; l++) {
                    int left = values.get(l);
                    if (l == w || l == h || (left != centred && left != centred + BOOK)) {
                        continue;
                    }
                    for (int t = 0; t < n; t++) {
                        if (t == w || t == h || t == l || values.get(t) != top) {
                            continue;
                        }
                        int[] here = {left, top};
                        if (found != null && (found[0] != here[0] || found[1] != here[1])) {
                            return null;
                        }
                        found = here;
                    }
                }
            }
        }
        return found;
    }
}
