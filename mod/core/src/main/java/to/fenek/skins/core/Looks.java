package to.fenek.skins.core;

import java.util.Locale;

/**
 * The extras we draw on a player beside other mods: the waving cape, the glow and the
 * cosmetics. None of them is worth the player's game, so each is drawn through here: an error
 * in one, ours or of a mod that changed the same player, turns that part off until the game
 * closes and the game goes on with its own look. The launcher can start the game with parts
 * off ({@link #PROPERTY}).
 */
public final class Looks {
    /** The parts the launcher asks to leave out: a comma list of {@link Part} names, or {@code all}. */
    public static final String PROPERTY = "fenekskins.looks.off";

    /** What we draw on a player. */
    public enum Part { CAPE, GLOW, DECOR }

    /** One drawing. */
    public interface Draw {
        void run();
    }

    private static final boolean[] OFF = read(System.getProperty(PROPERTY));

    private Looks() {}

    static boolean[] read(String value) {
        boolean[] off = new boolean[Part.values().length];
        if (value != null) {
            for (String word : value.split(",")) {
                String name = word.trim().toUpperCase(Locale.ROOT);
                for (Part part : Part.values()) {
                    if (name.equals("ALL") || name.equals(part.name())) {
                        off[part.ordinal()] = true;
                    }
                }
            }
        }
        return off;
    }

    /** Whether this part is drawn. Read and changed on the render thread. */
    public static boolean on(Part part) {
        return !OFF[part.ordinal()];
    }

    /** Draws a part if it is on; false when it is off or this drawing failed. */
    public static boolean draw(Part part, Draw draw) {
        if (!on(part)) {
            return false;
        }
        try {
            draw.run();
            return true;
        } catch (RuntimeException | LinkageError e) {
            failed(part, e);
            return false;
        }
    }

    /** A drawing of this part failed: it is off until the game closes, said once in the log. */
    public static void failed(Part part, Throwable error) {
        if (on(part)) {
            OFF[part.ordinal()] = true;
            System.err.println("[fenekskins] off until the game closes, drawing failed: "
                    + part.name().toLowerCase(Locale.ROOT));
            // Not as a stack trace: a later crash would be read as ours by these lines.
            System.err.println("[fenekskins] " + error.getClass().getName());
            StackTraceElement[] trace = error.getStackTrace();
            for (int i = 0; i < Math.min(trace.length, 12); i++) {
                System.err.println("[fenekskins]   " + trace[i]);
            }
        }
    }
}
