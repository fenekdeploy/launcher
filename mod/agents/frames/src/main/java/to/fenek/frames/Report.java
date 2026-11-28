package to.fenek.frames;

import java.io.File;
import java.io.FileOutputStream;
import java.io.OutputStream;
import java.lang.instrument.Instrumentation;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.nio.charset.Charset;
import java.nio.file.Files;
import java.nio.file.StandardCopyOption;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * Reads the counts from the counted classes every few seconds and writes them, after a
 * warm-up (the loading screens), to the launcher's file: {@code {"version":1,"seconds":S,
 * "step":100000,"bins":[[i,n],...]}} with only the bins that have frames. Several times a
 * second it asks the next frame to look whether the player plays ({@link Look}, on the
 * game's own thread): only then do frames count, and S is the seconds played.
 */
final class Report implements Runnable {
    static final int VERSION = 1;
    /** The first minute after the first frame is loading, not play. */
    static final long WARM_UP_NANOS = 60_000_000_000L;
    static final long EVERY_MILLIS = 10_000L;
    /** How often it looks whether the player plays. */
    static final long LOOK_MILLIS = 250L;
    static final int MAX_PATH = 1024;

    private final Instrumentation instrumentation;
    private final File out;
    private final List<long[]> found = new ArrayList<long[]>();
    private final List<Class<?>> counted = new ArrayList<Class<?>>();
    private final Look look = new Look();
    private int state = Play.UNKNOWN;
    private long lookedAt = -1;
    private long playedNanos;
    private long firstSeen = -1;
    private long[] baseline;
    private long baselineAt;
    private long lastSearch = -1;

    Report(Instrumentation instrumentation, File out) {
        this.instrumentation = instrumentation;
        this.out = out;
    }

    /** The file from the agent's argument: an absolute plain path, or null. */
    static File target(String args) {
        if (args == null || args.isEmpty() || args.length() > MAX_PATH) {
            return null;
        }
        for (int i = 0; i < args.length(); i++) {
            if (Character.isISOControl(args.charAt(i))) {
                return null;
            }
        }
        File file = new File(args);
        return file.isAbsolute() && file.getName().endsWith(".json") ? file : null;
    }

    @Override
    public void run() {
        try {
            long written = System.nanoTime();
            while (true) {
                Thread.sleep(LOOK_MILLIS);
                look();
                if (System.nanoTime() - written >= EVERY_MILLIS * 1_000_000L) {
                    write();
                    written = System.nanoTime();
                }
            }
        } catch (Throwable ignored) {
            // Stopped: the shutdown hook writes the last counts.
        }
    }

    /**
     * Counts the time since the last look as played when it was, takes the last answer of
     * the game's thread and asks the next frame to look again.
     */
    synchronized void look() {
        try {
            long now = System.nanoTime();
            if (lookedAt >= 0 && baseline != null && state != Play.NOT_PLAYING && look.fresh(now)) {
                playedNanos += now - lookedAt;
            }
            lookedAt = now;
            search(now);
            int next = look.state();
            if (next != state) {
                state = next;
                Play.set(counted, state);
            }
            look.ask(Collections.unmodifiableList(new ArrayList<Class<?>>(counted)));
        } catch (Throwable ignored) {
            // Looked at again in a moment.
        }
    }

    synchronized void write() {
        try {
            long now = System.nanoTime();
            search(now);
            long[] total = total();
            if (total == null) {
                return;
            }
            if (baseline == null) {
                if (sum(total) == 0) {
                    return;
                }
                if (firstSeen < 0) {
                    firstSeen = now;
                }
                if (now - firstSeen < WARM_UP_NANOS) {
                    return;
                }
                baseline = total;
                baselineAt = now;
                playedNanos = 0;
                return;
            }
            long[] bins = new long[Swap.SIZE];
            for (int i = 0; i < bins.length; i++) {
                bins[i] = Math.max(0, total[i] - baseline[i]);
            }
            if (sum(bins) == 0) {
                return;
            }
            // Unknown play counts as played, so without a window system it is the wall clock.
            long seconds = look.all() ? now - baselineAt : playedNanos;
            save(json(seconds / 1_000_000_000L, bins));
        } catch (Throwable ignored) {
            // A write that failed is tried again on the next round.
        }
    }

    /** The counted classes' bins, looked for until found and then once a minute. */
    private void search(long now) {
        if (!found.isEmpty() && lastSearch >= 0 && now - lastSearch < 60_000_000_000L) {
            return;
        }
        lastSearch = now;
        List<long[]> bins = new ArrayList<long[]>();
        List<Class<?>> types = new ArrayList<Class<?>>();
        for (Class<?> type : instrumentation.getAllLoadedClasses()) {
            if (Swap.target(type.getName().replace('.', '/')) == null) {
                continue;
            }
            try {
                Field field = type.getField(Swap.BINS);
                if (Modifier.isStatic(field.getModifiers()) && field.getType() == long[].class) {
                    Object value = field.get(null);
                    if (value instanceof long[] && ((long[]) value).length == Swap.SIZE) {
                        bins.add((long[]) value);
                        types.add(type);
                    }
                }
            } catch (Throwable ignored) {
                // Not one of ours.
            }
        }
        if (!bins.isEmpty()) {
            found.clear();
            found.addAll(bins);
            counted.clear();
            counted.addAll(types);
            // A class found now counts as the others do, and its frames look.
            Play.set(counted, state);
            for (Class<?> type : counted) {
                try {
                    type.getField(Swap.LOOK).set(null, look);
                } catch (Throwable ignored) {
                    // Its frames only count.
                }
            }
        }
    }

    private long[] total() {
        if (found.isEmpty()) {
            return null;
        }
        long[] total = new long[Swap.SIZE];
        for (long[] bins : found) {
            for (int i = 0; i < total.length; i++) {
                total[i] += bins[i];
            }
        }
        return total;
    }

    private static long sum(long[] bins) {
        long sum = 0;
        for (long n : bins) {
            sum += n;
        }
        return sum;
    }

    static String json(long seconds, long[] bins) {
        StringBuilder text = new StringBuilder(256);
        text.append("{\"version\":").append(VERSION)
                .append(",\"seconds\":").append(seconds)
                .append(",\"step\":").append(Swap.STEP_NANOS)
                .append(",\"bins\":[");
        boolean first = true;
        for (int i = 0; i < bins.length; i++) {
            if (bins[i] > 0) {
                if (!first) {
                    text.append(',');
                }
                text.append('[').append(i).append(',').append(bins[i]).append(']');
                first = false;
            }
        }
        return text.append("]}").toString();
    }

    private void save(String text) throws Exception {
        File parent = out.getParentFile();
        if (parent == null || !parent.isDirectory()) {
            return;
        }
        File part = new File(parent, out.getName() + ".part");
        OutputStream stream = new FileOutputStream(part);
        try {
            stream.write(text.getBytes(Charset.forName("UTF-8")));
        } finally {
            stream.close();
        }
        try {
            Files.move(part.toPath(), out.toPath(),
                    StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
        } catch (Exception atomic) {
            Files.move(part.toPath(), out.toPath(), StandardCopyOption.REPLACE_EXISTING);
        }
    }
}
