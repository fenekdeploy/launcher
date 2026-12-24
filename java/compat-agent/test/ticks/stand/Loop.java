package stand;

import java.io.IOException;
import java.lang.reflect.Field;
import java.net.URL;
import java.net.URLClassLoader;

/** Stands in for the game's frame: the loop that catches the world up, as the game has it. */
public final class Loop {
    /** Starts {@link Frame} from a loader with only the JDK above it. */
    public static void main(String[] args) throws IOException, ReflectiveOperationException {
        if (args.length > 1) {
            // A mod that puts its own properties in place of the game's.
            java.util.Properties own = new java.util.Properties();
            for (String name : System.getProperties().stringPropertyNames()) {
                own.setProperty(name, System.getProperty(name));
            }
            System.setProperties(own);
        }
        URL here = Loop.class.getProtectionDomain().getCodeSource().getLocation();
        try (URLClassLoader alone = new URLClassLoader(new URL[] {here}, null)) {
            alone.loadClass("stand.Loop$Lookalike").getMethod("play").invoke(null);
            alone.loadClass("stand.Loop$Frame")
                    .getMethod("play", long.class)
                    .invoke(null, args.length > 0 ? 60L : 0L);
        }
        // Any code of the game can take this object: it must not hold the agent's powers.
        Object hook = null;
        try {
            hook = ClassLoader.getSystemClassLoader().loadClass("to.fenek.compat.CatchUp")
                    .getMethod("steps").invoke(null);
        } catch (ClassNotFoundException e) {
            // Without the agent.
        }
        // The game's properties stay texts, which Properties.store needs.
        System.getProperties().store(new java.io.ByteArrayOutputStream(), "");
        if (hook != null) {
            for (Field field : hook.getClass().getDeclaredFields()) {
                System.out.println("hook holds " + field.getType().getName());
            }
        }
    }

    /** The same sequence of another {@code min}, loaded before the game's: not the loop. */
    public static final class Lookalike {
        static int min(int most, int due) {
            return due;
        }

        public static void play() {
            String counter = "clientTick";
            int due = 12;
            int steps = 0;
            for (int i = 0; i < min(10, due); i++) {
                steps += counter.length() / 10;
            }
            System.out.println("lookalike " + steps);
        }
    }

    public static final class Frame {
        private static final int CUT = 6;

        static int steps;

        static void frame(int due, long wait) throws InterruptedException {
            String counter = "clientTick";
            for (int i = 0; i < Math.min(10, due); i++) {
                if (counter.isEmpty()) {
                    return;
                }
                steps++;
                Thread.sleep(wait);
                if (due == CUT) {
                    // A mod that leaves the loop after a step.
                    return;
                }
            }
        }

        public static void play(long wait) throws InterruptedException {
            frame(1, wait);
            frame(7, wait);
            frame(30, wait);
            System.out.println("steps " + steps);
            steps = 0;
            frame(CUT, 0);
            // The time between two frames is no step's.
            Thread.sleep(2 * wait);
            frame(CUT, wait);
            frame(4, 0);
            System.out.println("after a cut " + steps);
        }
    }
}
