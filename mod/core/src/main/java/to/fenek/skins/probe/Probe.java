package to.fenek.skins.probe;

import java.io.IOException;
import java.io.OutputStream;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.regex.Pattern;

/**
 * "Find the culprit": with {@code -Dfenekskins.probe=<file>} the launcher is
 * searching for the mod that crashes the game. When the title screen has been shown for a
 * few seconds with nothing loading over it, this writes {@code menu} to that file and
 * ends the game, so the launcher knows this set of mods reaches the menu.
 *
 * <p>The screen and the overlay are found by the types of the game's fields, never by
 * name, so the same code runs under every mapping: each game layer passes the classes. It
 * only reads; a field it cannot tell apart (none, or two of the same type) means no
 * answer, and the launcher asks the player instead. Nothing about the player is written.
 *
 * <p>"Find the culprit in this world": with {@code -Dfenekskins.probe.world=<s>}
 * as well, the launcher opens a copy of the world that crashes, and this writes
 * {@code world} once the game's own server has run {@code s} seconds of ticks in it, then
 * ends the game. Ticks, not time: a paused game does not count. A game layer that can tell
 * the server's ticks passes them through {@link #world}; without them there is no answer.
 * A game that cannot open a world from its command line (before 1.20) is told which with
 * {@code -Dfenekskins.probe.open=<folder>}: once the menu has stayed as above, the layer's
 * {@link Opener} opens it.
 */
public final class Probe {
    public static final String PROPERTY = "fenekskins.probe";
    /** The launcher's name for the file: {@code <instance>/runs/<run id>/probe}. */
    static final String FILE = "probe";
    static final String MENU = "menu";
    static final long POLL_MS = 250;
    /** The menu must stay this long: a crash right after it is still the crash. */
    static final long STEADY_MS = 3000;
    /** A probe never waits longer; the launcher stops the game well before. */
    static final long GIVE_UP_MS = 60L * 60 * 1000;
    /** Seconds of the world's ticks to play: the launcher's word, within these bounds. */
    public static final String WORLD_PROPERTY = "fenekskins.probe.world";
    /** The folder in {@code saves/} to open from the menu, before 1.20. */
    public static final String OPEN_PROPERTY = "fenekskins.probe.open";
    static final int OPEN_MAX = 64;
    static final String WORLD = "world";
    static final int WORLD_MIN = 10;
    static final int WORLD_MAX = 1800;
    static final int TICKS_PER_SECOND = 20;
    private static final Pattern RUN = Pattern.compile("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}");

    private static boolean started;
    private static Ticks ticks;
    private static Opener opener;
    private static End end = () -> Runtime.getRuntime().halt(0);

    /** The game object (the client), or {@code null} while it is not there yet. */
    public interface Game {
        Object client();
    }

    /** What the game shows, read through fields found once. */
    interface Look {
        /** Whether the menu is shown with nothing loading over it. */
        boolean onMenu() throws ReflectiveOperationException;
    }

    /** The game's own server's tick count, or a negative number while it has none. */
    public interface Ticks {
        long now();
    }

    /** Opens a saved world by its folder, from any thread, for games before 1.20. */
    public interface Opener {
        void open(String folder);
    }

    /** What ends the game at once, with exit code 0. */
    public interface End {
        void now();
    }

    private Probe() {}

    /**
     * How a game layer tells the server's ticks, for "Find the culprit in this world":
     * called before {@link #start}, by the layers that can.
     */
    public static synchronized void world(Ticks from) {
        if (!started) {
            ticks = from;
        }
    }

    /** Like {@link #world(Ticks)}, for a layer that also opens the world. */
    public static synchronized void world(Ticks from, Opener with) {
        if (!started) {
            ticks = from;
            opener = with;
        }
    }

    /**
     * Another way to end the game, for a loader that stops {@code Runtime.halt} in mods
     * (Forge up to 1.12.2 throws from it, and the game would stay open): called before
     * {@link #start}.
     */
    public static synchronized void endWith(End with) {
        if (!started) {
            end = with;
        }
    }

    /**
     * The world's folder to open, or {@code null} unless it is a plain name of the
     * launcher's own: small letters, digits and dashes.
     */
    static String folder(String value) {
        if (value == null || value.isEmpty() || value.length() > OPEN_MAX) {
            return null;
        }
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            if ((c < 'a' || c > 'z') && (c < '0' || c > '9') && c != '-') {
                return null;
            }
        }
        return value;
    }

    /** The seconds to play a world for, or 0 unless the value is plain digits in bounds. */
    static int worldSeconds(String value) {
        if (value == null || value.isEmpty() || value.length() > 4) {
            return 0;
        }
        for (int i = 0; i < value.length(); i++) {
            if (value.charAt(i) < '0' || value.charAt(i) > '9') {
                return 0;
            }
        }
        int seconds = Integer.parseInt(value);
        return seconds >= WORLD_MIN && seconds <= WORLD_MAX ? seconds : 0;
    }

    /**
     * Starts the probe when the launcher asked for one: called by each game layer when the
     * mod starts. {@code overlay} is {@code null} for releases that load before the first
     * screen (before 1.14); {@code menus} are the screens that count as the menu (the title
     * screen, and the first-start accessibility screen where the release has one).
     */
    public static synchronized void start(Game game, Class<?> screen, Class<?> overlay, Class<?>... menus) {
        if (started) {
            return;
        }
        started = true;
        Path out;
        try {
            out = target(System.getProperty(PROPERTY));
        } catch (RuntimeException e) {
            out = null;
        }
        if (out == null) {
            return;
        }
        final Path file = out;
        final End halt = end;
        int seconds;
        try {
            seconds = worldSeconds(System.getProperty(WORLD_PROPERTY));
        } catch (RuntimeException e) {
            seconds = 0;
        }
        if (seconds > 0) {
            // A world probe never answers for the menu.
            final Ticks from = ticks;
            if (from == null) {
                return;
            }
            final long need = (long) seconds * TICKS_PER_SECOND;
            final String world;
            try {
                world = folder(System.getProperty(OPEN_PROPERTY));
            } catch (RuntimeException e) {
                return;
            }
            final Opener with = opener;
            final Watch menu = world == null || with == null || game == null || screen == null || menus.length == 0
                ? null
                : new Watch(game, screen, overlay, menus);
            daemon(new Runnable() {
                @Override
                public void run() {
                    if (menu != null) {
                        if (!stays(menu, POLL_MS, STEADY_MS, GIVE_UP_MS)) {
                            return;
                        }
                        try {
                            with.open(world);
                        } catch (RuntimeException | LinkageError e) {
                            return;
                        }
                    }
                    played(from, file, halt, need, POLL_MS, GIVE_UP_MS);
                }
            });
            return;
        }
        if (game == null || screen == null || menus.length == 0) {
            return;
        }
        final Watch watch = new Watch(game, screen, overlay, menus);
        daemon(new Runnable() {
            @Override
            public void run() {
                watch(watch, file, halt, POLL_MS, STEADY_MS, GIVE_UP_MS);
            }
        });
    }

    private static final Map<List<Class<?>>, Field[]> HELD = new ConcurrentHashMap<List<Class<?>>, Field[]>();

    /**
     * What the client holds of exactly {@code type}: its own field, or a field of exactly one
     * object it holds (26.x keeps the screen in its GUI, 1.21.11 in the client), found the
     * way the probe finds the screen. {@code null} when it is empty, or when there is no
     * single such field. The touch controls' slots read the open screen this way.
     */
    public static Object held(Object client, Class<?> type) {
        if (client == null || type == null) {
            return null;
        }
        try {
            List<Class<?>> key = Arrays.<Class<?>>asList(client.getClass(), type);
            Field[] path = HELD.get(key);
            if (path == null) {
                path = Watch.path(client.getClass(), type);
                HELD.put(key, path);
            }
            Object value = client;
            for (Field field : path) {
                if (value == null) {
                    return null;
                }
                value = field.get(value);
            }
            return value;
        } catch (ReflectiveOperationException | RuntimeException e) {
            return null;
        }
    }

    private static void daemon(Runnable body) {
        Thread thread = new Thread(body, "Fenek Skins probe");
        thread.setDaemon(true);
        thread.setPriority(Thread.MIN_PRIORITY);
        thread.start();
    }

    /**
     * Polls the server's ticks until it has run {@code need} of them in one world, then
     * writes {@code world} and ends. A new server (a lower count) starts over.
     */
    static void played(Ticks ticks, Path file, End end, long need, long poll, long giveUp) {
        long began = System.nanoTime();
        long from = -1;
        while ((System.nanoTime() - began) / 1_000_000 < giveUp) {
            long now;
            try {
                now = ticks.now();
            } catch (RuntimeException | LinkageError e) {
                return;
            }
            if (now < 0) {
                from = -1;
            } else if (from < 0 || now < from) {
                from = now;
            } else if (now - from >= need) {
                if (write(file, WORLD)) {
                    end.now();
                }
                return;
            }
            try {
                Thread.sleep(poll);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return;
            }
        }
    }

    /**
     * The file to write, or {@code null} unless it is exactly the launcher's:
     * {@code <dir>/runs/<run id>/probe}, in a real folder, not a link, not there yet or a
     * plain file.
     */
    static Path target(String value) {
        return runFile(value, FILE);
    }

    /**
     * The file {@code name} of a run, or {@code null} unless {@code value} is exactly
     * {@code <dir>/runs/<run id>/<name>}, in a real folder, not a link, not there yet or a
     * plain file. The touch controls' file takes the same rule.
     */
    public static Path runFile(String value, String file) {
        if (value == null || value.isEmpty() || value.length() > 4096 || value.indexOf('\0') >= 0) {
            return null;
        }
        Path path = Paths.get(value);
        if (!path.isAbsolute() || !path.equals(path.normalize())) {
            return null;
        }
        Path name = path.getFileName();
        Path run = path.getParent();
        Path runs = run == null ? null : run.getParent();
        if (name == null || !file.equals(name.toString()) || runs == null || runs.getFileName() == null
            || !"runs".equals(runs.getFileName().toString()) || run.getFileName() == null
            || !RUN.matcher(run.getFileName().toString()).matches()) {
            return null;
        }
        if (!Files.isDirectory(run, LinkOption.NOFOLLOW_LINKS)) {
            return null;
        }
        if (Files.exists(path, LinkOption.NOFOLLOW_LINKS) && !Files.isRegularFile(path, LinkOption.NOFOLLOW_LINKS)) {
            return null;
        }
        return path;
    }

    /** Waits until the menu has stayed for {@code steady} ms, then writes and ends. */
    static void watch(Look look, Path file, End end, long poll, long steady, long giveUp) {
        if (stays(look, poll, steady, giveUp) && write(file)) {
            end.now();
        }
    }

    /** Polls until the menu has stayed for {@code steady} ms; {@code false} when it cannot tell. */
    static boolean stays(Look look, long poll, long steady, long giveUp) {
        long began = System.nanoTime();
        long since = -1;
        while ((System.nanoTime() - began) / 1_000_000 < giveUp) {
            boolean menu;
            try {
                menu = look.onMenu();
            } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
                return false;
            }
            long now = System.nanoTime();
            if (!menu) {
                since = -1;
            } else if (since < 0) {
                since = now;
            } else if ((now - since) / 1_000_000 >= steady) {
                return true;
            }
            try {
                Thread.sleep(poll);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return false;
            }
        }
        return false;
    }

    /** Writes {@code menu} through a file beside it, moved in place at once. */
    static boolean write(Path file) {
        return write(file, MENU);
    }

    /** Writes {@code word} through a file beside it, moved in place at once. */
    static boolean write(Path file, String word) {
        Path dir = file.getParent();
        Path part = dir.resolve(FILE + ".part");
        try {
            Files.deleteIfExists(part);
            try (OutputStream out = Files.newOutputStream(part, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)) {
                out.write(word.getBytes(StandardCharsets.US_ASCII));
            }
            try {
                Files.move(part, file, StandardCopyOption.ATOMIC_MOVE, StandardCopyOption.REPLACE_EXISTING);
            } catch (IOException e) {
                Files.move(part, file, StandardCopyOption.REPLACE_EXISTING);
            }
            return true;
        } catch (IOException | RuntimeException e) {
            try {
                Files.deleteIfExists(part);
            } catch (IOException | RuntimeException ignored) {
                // Nothing more to do: the launcher asks the player.
            }
            return false;
        }
    }

    /**
     * The client's screen and overlay, each found once by its declared type: a field of the
     * client itself, or else of exactly one object the client holds (26.x keeps them in
     * its GUI).
     */
    static final class Watch implements Look {
        private final Game game;
        private final Class<?> screen;
        private final Class<?> overlay;
        private final Class<?>[] menus;
        private Field[] screenPath;
        private Field[] overlayPath;

        Watch(Game game, Class<?> screen, Class<?> overlay, Class<?>[] menus) {
            this.game = game;
            this.screen = screen;
            this.overlay = overlay;
            this.menus = menus.clone();
        }

        @Override
        public boolean onMenu() throws ReflectiveOperationException {
            Object client = game.client();
            if (client == null) {
                return false;
            }
            if (screenPath == null) {
                screenPath = path(client.getClass(), screen);
                overlayPath = overlay == null ? new Field[0] : path(client.getClass(), overlay);
            }
            Object shown = read(client, screenPath);
            if (shown == null || !menu(shown.getClass())) {
                return false;
            }
            return overlay == null || read(client, overlayPath) == null;
        }

        private boolean menu(Class<?> type) {
            for (Class<?> menu : menus) {
                if (menu != null && menu == type) {
                    return true;
                }
            }
            return false;
        }

        private static Object read(Object from, Field[] path) throws IllegalAccessException {
            Object value = from;
            for (Field field : path) {
                if (value == null) {
                    return null;
                }
                value = field.get(value);
            }
            return value;
        }

        /** The one path to a field of exactly {@code type}; throws when there is none or two. */
        static Field[] path(Class<?> owner, Class<?> type) throws NoSuchFieldException {
            List<Field> direct = typed(owner, type);
            if (direct.size() == 1) {
                return new Field[] {direct.get(0)};
            }
            if (direct.size() > 1) {
                throw new NoSuchFieldException("two fields of one type");
            }
            List<Field[]> found = new ArrayList<>();
            for (Field holder : fields(owner)) {
                Class<?> held = holder.getType();
                if (held.isPrimitive() || held.isArray() || held.getName().startsWith("java.")) {
                    continue;
                }
                for (Field inner : typed(held, type)) {
                    found.add(new Field[] {holder, inner});
                }
            }
            if (found.size() != 1) {
                throw new NoSuchFieldException("no single field");
            }
            return found.get(0);
        }

        private static List<Field> typed(Class<?> owner, Class<?> type) {
            List<Field> out = new ArrayList<>();
            for (Field field : fields(owner)) {
                if (field.getType() == type) {
                    out.add(field);
                }
            }
            return out;
        }

        /** Instance fields of the class and its superclasses, made readable. */
        private static List<Field> fields(Class<?> type) {
            List<Field> out = new ArrayList<>();
            for (Class<?> c = type; c != null && c != Object.class; c = c.getSuperclass()) {
                for (Field field : c.getDeclaredFields()) {
                    if (Modifier.isStatic(field.getModifiers())) {
                        continue;
                    }
                    try {
                        field.setAccessible(true);
                    } catch (RuntimeException e) {
                        continue;
                    }
                    out.add(field);
                }
            }
            return out;
        }
    }
}
