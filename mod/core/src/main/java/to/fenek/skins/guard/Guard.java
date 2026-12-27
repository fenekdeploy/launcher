package to.fenek.skins.guard;

import java.io.IOException;
import java.io.OutputStream;
import java.lang.ref.WeakReference;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.WeakHashMap;
import java.util.concurrent.ConcurrentHashMap;

/**
 * "Stop the broken thing": when a mod's entity, block entity or
 * item throws from its tick, the game layer's hook asks {@link #stop} instead of letting
 * the world crash, and from then on skips that thing's tick. Nothing is written to the
 * world: a stopped thing only stops ticking in memory, so the world is as it was once the
 * guard is off.
 *
 * <p>On only with {@code -Dfenekskins.guard=<file>}, which the launcher passes after the
 * player pressed "Stop the broken creature" for the installation (and copied the world
 * first). What was stopped goes to that file as JSON lines, one per kind of thing (a broken
 * creature is often every creature of its kind) with how many and where the first was, at
 * most {@link #MOST} of them, for the launcher to show after the game; the launcher reads
 * it with the bounds of a crash report.
 *
 * <p>Plain Java 8 with no game classes: the game layers give it plain words.
 */
public final class Guard {
    /** The system property naming the file of what was stopped. */
    public static final String PROPERTY = "fenekskins.guard";
    /** Most kinds of thing stopped and written: past it a broken thing crashes the game again. */
    public static final int MOST = 64;
    /** Most things stopped in all, so the memory they take stays small. */
    public static final int MOST_THINGS = 4096;
    /** Longest word kept (ids, dimensions, the error). */
    static final int MAX_TEXT = 160;

    /** What kind of thing. */
    public enum Kind {
        ENTITY, BLOCK, ITEM;

        String word() {
            return name().toLowerCase(Locale.ROOT);
        }
    }

    private static volatile Guard instance;

    private final Path file;
    /** Asked for every entity each tick: no lock to read. */
    private final Set<Object> keys = ConcurrentHashMap.newKeySet();
    /** The places of stopped block entities, each with the id of what was stopped there. */
    private final Map<Place, String> blocks = new ConcurrentHashMap<>();
    /** Item stacks, held weakly: a stack thrown away is forgotten with it. */
    private final Set<Object> items = Collections.newSetFromMap(new WeakHashMap<Object, Boolean>());
    /** Whether any item was stopped, so a tick without one takes no lock. */
    private volatile boolean anyItem;
    /** Whether any block entity was stopped, so a tick without one makes no key. */
    private volatile boolean anyBlock;
    /** One per kind of thing, in the order first stopped. */
    private final Map<String, Line> lines = new LinkedHashMap<>();
    private int things;
    private boolean hooked;

    /** The first of a kind of thing stopped, and how many of that kind were. */
    private static final class Line {
        final String start;
        final long at = System.currentTimeMillis() / 1000L;
        int count;

        Line(String start) {
            this.start = start;
        }
    }

    Guard(Path file) {
        this.file = file;
    }

    /** The guard of this game, or null when it is off. */
    public static Guard get() {
        Guard guard = instance;
        if (guard == null) {
            synchronized (Guard.class) {
                guard = instance;
                if (guard == null) {
                    guard = from(System.getProperty(PROPERTY));
                    instance = guard == null ? OFF : guard;
                }
            }
        }
        return guard == OFF ? null : guard;
    }

    /** The guard is off: a marker so the property is read once. */
    private static final Guard OFF = new Guard(null);

    static Guard from(String raw) {
        if (raw == null || raw.isEmpty() || raw.length() > 4096 || raw.indexOf('\0') >= 0) {
            return null;
        }
        try {
            Path path = Paths.get(raw);
            return path.isAbsolute() && path.getFileName() != null ? new Guard(path) : null;
        } catch (RuntimeException e) {
            return null;
        }
    }

    /** Whether the guard is on in this game. */
    public static boolean on() {
        return get() != null;
    }

    /** Whether the entity with this UUID was stopped. */
    public boolean stopped(Object key) {
        return key != null && !keys.isEmpty() && keys.contains(key);
    }

    /**
     * Whether a block entity was stopped at this place: the game's own object of the
     * dimension, which a world opened later has anew, and the position as a number. Asked
     * for every block entity each tick; one stopped is then checked by {@link #sameBlock}.
     */
    public boolean stoppedBlock(Object level, long pos) {
        return anyBlock && level != null && blocks.containsKey(new Place(level, pos));
    }

    /**
     * Whether what stands at a stopped place is still what was stopped there, by its id:
     * another block put in its place ticks again.
     */
    public boolean sameBlock(Object level, long pos, String id) {
        Place place = new Place(level, pos);
        String was = blocks.get(place);
        if (was == null || was.equals(String.valueOf(id))) {
            return was != null;
        }
        blocks.remove(place);
        return false;
    }

    /** The key a block entity is stopped by, for {@link #stop}. */
    public static Object place(Object level, long pos) {
        return new Place(level, pos);
    }

    /** A place in one opened world, which it does not keep in memory once closed. */
    private static final class Place {
        final WeakReference<Object> level;
        final long pos;
        private final int hash;

        Place(Object level, long pos) {
            this.level = new WeakReference<>(level);
            this.pos = pos;
            this.hash = Long.hashCode(pos) * 31 + System.identityHashCode(level);
        }

        @Override
        public boolean equals(Object other) {
            if (!(other instanceof Place)) {
                return false;
            }
            Place place = (Place) other;
            Object mine = level.get();
            return this == place || pos == place.pos && mine != null && mine == place.level.get();
        }

        @Override
        public int hashCode() {
            return hash;
        }
    }

    /** Whether this item stack was stopped. */
    public boolean stoppedItem(Object stack) {
        if (!anyItem || stack == null) {
            return false;
        }
        synchronized (this) {
            return items.contains(stack);
        }
    }

    /**
     * Stops a thing whose tick threw: false when the guard is full, and the game layer
     * then lets the error crash the game as without the guard.
     *
     * @param key   the entity's UUID or the block entity's {@link #place}; for an item the stack
     * @param id    its registry id ({@code alexsmobs:crow})
     * @param dimension the dimension it is in ({@code minecraft:the_nether}), or null
     */
    public synchronized boolean stop(Kind kind, Object key, String id, String dimension, double x, double y, double z,
            Throwable error) {
        if (key == null || things >= MOST_THINGS) {
            return false;
        }
        String name = kind.word() + " " + quote(id);
        Line line = lines.get(name);
        if (line == null && lines.size() >= MOST) {
            return false;
        }
        boolean added = kind == Kind.ITEM ? items.add(key)
                : key instanceof Place ? blocks.put((Place) key, String.valueOf(id)) == null : keys.add(key);
        if (!added) {
            return true;
        }
        if (kind == Kind.ITEM) {
            anyItem = true;
        } else if (key instanceof Place) {
            anyBlock = true;
        }
        things++;
        if (line == null) {
            line = new Line(start(kind, id, dimension, x, y, z, error));
            lines.put(name, line);
        }
        line.count++;
        // Every new kind at once, then at 2, 4, 8… of a kind: a herd stopped in one tick
        // does not write the file a hundred times. The last count goes at the game's end.
        if ((line.count & (line.count - 1)) == 0) {
            write();
        }
        if (!hooked) {
            hooked = true;
            try {
                Runtime.getRuntime().addShutdownHook(new Thread(new Runnable() {
                    @Override
                    public void run() {
                        synchronized (Guard.this) {
                            write();
                        }
                    }
                }, "Fenek Skins guard"));
            } catch (RuntimeException e) {
                // Shutting down already: the file has what was written so far.
            }
        }
        return true;
    }

    /**
     * Whether a thing that threw this may be stopped: the game is out of memory or broken
     * itself on a virtual machine error, which stopping one thing does not help; a stack
     * overflow is a mod's loop and may be.
     */
    public static boolean stoppable(Throwable error) {
        return error != null && (!(error instanceof VirtualMachineError) || error instanceof StackOverflowError);
    }

    /** Throws the error on as it came, checked or not, for a hook that may not declare it. */
    public static RuntimeException rethrow(Throwable error) {
        return Guard.<RuntimeException>sneaky(error);
    }

    @SuppressWarnings("unchecked")
    private static <E extends Throwable> RuntimeException sneaky(Throwable error) throws E {
        throw (E) error;
    }

    /**
     * The dimension's id from a resource key as words ({@code ResourceKey[minecraft:dimension
     * / minecraft:the_nether]}), which every release since 1.16 writes alike while the
     * method naming the id changed.
     */
    public static String dimension(Object key) {
        String text = String.valueOf(key);
        int slash = text.lastIndexOf(" / ");
        int end = text.endsWith("]") ? text.length() - 1 : text.length();
        return slash >= 0 && slash + 3 <= end ? text.substring(slash + 3, end) : text;
    }

    /**
     * An item's id from its text key ({@code item.minecraft.clock}, {@code block.mod.chest}),
     * which every release names alike while its registry moved.
     */
    public static String idOf(String descriptionId) {
        String text = String.valueOf(descriptionId);
        int first = text.indexOf('.');
        int second = first < 0 ? -1 : text.indexOf('.', first + 1);
        return second < 0 || second + 1 >= text.length() ? text
            : text.substring(first + 1, second) + ":" + text.substring(second + 1);
    }

    /**
     * An id from the names games before 1.13 give ({@code Pig}, {@code minecraft:chest},
     * {@code alexsmobs.Crow}, {@code item.clock}, {@code tile.stone}) in the registry's form:
     * lower case, a mod's {@code modid.Name} as {@code modid:name}, an item's or a block's
     * text key without its {@code item.} or {@code tile.}, anything else as {@code _}.
     */
    public static String legacyId(String name) {
        String text = name == null ? "" : name;
        if (text.startsWith("item.") || text.startsWith("tile.")) {
            text = text.substring(5);
        }
        if (text.indexOf(':') < 0) {
            int dot = text.indexOf('.');
            if (dot > 0 && dot + 1 < text.length()) {
                text = text.substring(0, dot) + ":" + text.substring(dot + 1);
            }
        }
        StringBuilder out = new StringBuilder(Math.min(text.length(), MAX_TEXT));
        boolean colon = false;
        for (int i = 0; i < text.length() && out.length() < MAX_TEXT; i++) {
            char c = Character.toLowerCase(text.charAt(i));
            if (c == ':' && !colon && out.length() > 0) {
                colon = true;
                out.append(c);
            } else if ((c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '_' || c == '-' || c == '.' || c == '/') {
                out.append(c);
            } else {
                out.append('_');
            }
        }
        return out.length() == 0 ? "unknown" : out.toString();
    }

    /** The dimension's id from its number, as games before 1.13 name a dimension. */
    public static String legacyDimension(int id) {
        switch (id) {
            case 0:
                return "minecraft:overworld";
            case -1:
                return "minecraft:the_nether";
            case 1:
                return "minecraft:the_end";
            default:
                return "dimension_" + (id < 0 ? "m" + (-(long) id) : String.valueOf(id));
        }
    }

    /** A block's position as one number, as 1.8 to 1.12 pack it ({@code BlockPos.toLong}). */
    public static long legacyPlace(int x, int y, int z) {
        return ((long) x & 0x3FFFFFFL) << 38 | ((long) y & 0xFFFL) << 26 | ((long) z & 0x3FFFFFFL);
    }

    /** How many things were stopped. */
    public synchronized int count() {
        return things;
    }

    /** The file's lines as now. */
    synchronized List<String> lines() {
        List<String> out = new ArrayList<>(lines.size());
        for (Line line : lines.values()) {
            out.add(line.start + ",\"count\":" + line.count + ",\"at\":" + line.at + "}");
        }
        return out;
    }

    /** A line's words up to its count: what the first thing of its kind was and where. */
    static String start(Kind kind, String id, String dimension, double x, double y, double z, Throwable error) {
        StringBuilder out = new StringBuilder(256);
        out.append("{\"kind\":\"").append(kind.word()).append('"');
        out.append(",\"id\":").append(quote(id));
        if (dimension != null) {
            out.append(",\"dimension\":").append(quote(dimension));
        }
        out.append(",\"x\":").append(coordinate(x));
        out.append(",\"y\":").append(coordinate(y));
        out.append(",\"z\":").append(coordinate(z));
        out.append(",\"error\":").append(quote(cause(error)));
        return out.toString();
    }

    /**
     * The class of the error at the bottom of the chain: the game wraps a mod's error in
     * its own crash, and the mod's is the one that says something. A class name only,
     * never the message, which may hold anything.
     */
    public static String cause(Throwable error) {
        Throwable at = error;
        for (int depth = 0; at != null && at.getCause() != null && at.getCause() != at && depth < 16; depth++) {
            at = at.getCause();
        }
        return at == null ? "" : at.getClass().getName();
    }

    /** A whole block number, bounded: no NaN or infinity in the file. */
    static long coordinate(double v) {
        if (Double.isNaN(v)) {
            return 0;
        }
        return (long) Math.max(-30_000_000d, Math.min(30_000_000d, Math.floor(v)));
    }

    /** A JSON string of the plain word: no control or direction characters, bounded. */
    static String quote(String raw) {
        String text = raw == null ? "" : raw;
        StringBuilder out = new StringBuilder(Math.min(text.length(), MAX_TEXT) + 2).append('"');
        int kept = 0;
        for (int i = 0; i < text.length() && kept < MAX_TEXT; i++) {
            char c = text.charAt(i);
            if (Character.isISOControl(c) || isDirectionMark(c) || Character.isSurrogate(c)) {
                continue;
            }
            if (c == '"' || c == '\\') {
                out.append('\\');
            }
            out.append(c);
            kept++;
        }
        return out.append('"').toString();
    }

    static boolean isDirectionMark(char c) {
        return (c >= '‎' && c <= '‏') || (c >= '‪' && c <= '‮')
                || (c >= '⁦' && c <= '⁩') || c == '؜';
    }

    /** The whole file again, through a temporary one: never half written. */
    private void write() {
        Path dir = file.getParent();
        if (dir == null) {
            return;
        }
        Path temp = null;
        try {
            Files.createDirectories(dir);
            temp = Files.createTempFile(dir, "guard", ".tmp");
            try (OutputStream out = Files.newOutputStream(temp)) {
                for (String line : lines()) {
                    out.write(line.getBytes(StandardCharsets.UTF_8));
                    out.write('\n');
                }
            }
            try {
                Files.move(temp, file, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
            } catch (IOException e) {
                Files.move(temp, file, StandardCopyOption.REPLACE_EXISTING);
            }
            temp = null;
        } catch (IOException | RuntimeException e) {
            // The thing stays stopped; only the launcher's note of it is missing.
        } finally {
            if (temp != null) {
                try {
                    Files.deleteIfExists(temp);
                } catch (IOException | RuntimeException e) {
                    // Left for the launcher, which takes only the file it named.
                }
            }
        }
    }
}
