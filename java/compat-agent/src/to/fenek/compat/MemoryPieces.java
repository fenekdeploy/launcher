package to.fenek.compat;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;

/**
 * Keeps a phone's game below the number of memory pieces the system lets a process have.
 *
 * <p>Android's C heap asks the system for a piece of its own for every block of 32 KB and
 * more, with a guard beside it, and Linux gives a process no more than 65,530 pieces however
 * much memory is free: the game then ends with "Scudo ERROR: internal map failure". A
 * computer's blocks lie in a few pieces, so nothing shows there. Java 8 keeps such a block
 * for every packed file whose stream a mod left open until its next garbage collection. A
 * large pack of Minecraft 1.7.10 reads tens of thousands of pictures so in half a minute, in
 * a heap too roomy to need a collection.
 *
 * <p>So on a phone a thread counts the pieces, and past {@link #MANY} it asks Java for a
 * collection, which gives the blocks of what the game no longer uses back. What the game
 * does use stays, so it asks again only once the count has grown well past what was left: a
 * pack that truly needs many pieces is not stopped over and over.
 */
final class MemoryPieces implements Runnable {
    /** What a check reads in the game's output, with the two counts after it. */
    static final String COLLECTED = "[launcher-compat] memory pieces: ";

    /** Linux's own limit, which Android leaves as it is and lets no app read. */
    static final int LIMIT = 65_530;

    /** A game without this trouble has two to six thousand. */
    static final int MANY = 20_000;

    static final int MORE = 8_000;

    /** Near the limit it waits for less: a pack goes on reading while Java collects. */
    private static final int ROOM_PARTS = 3;

    private static final int LEAST_MORE = 500;

    /** A large pack made two thousand a second on a phone and ten thousand on a computer, so
     * the looks come closer as they grow. */
    private static final int GROWING = 8_000;

    private static final long SELDOM_MS = 1_000;
    private static final long OFTEN_MS = 250;

    /** The list can fail to open once, as when the game has every file number in use. */
    private static final long UNREAD_MS = 2_000;

    private static final int ROUNDS = 5;
    private static final long ROUND_MS = 100;

    private static boolean installed;

    private final File maps;
    private final byte[] buffer = new byte[64 * 1024];
    private int next = MANY;

    private MemoryPieces(File maps) {
        this.maps = maps;
    }

    /** Once a game, however many of the agent's options it has. */
    static synchronized void install() {
        // Android sets it for every process; the app's Java lies in the app's own folder, on
        // the phone or on a memory card made part of it.
        if (installed
                || System.getenv("ANDROID_ROOT") == null
                || !appFolder(System.getProperty("java.home", ""))) {
            return;
        }
        installed = true;
        watch(new File("/proc/self/maps"));
    }

    static boolean appFolder(String path) {
        return path.startsWith("/data/") || path.startsWith("/mnt/expand/");
    }

    static void watch(File maps) {
        Thread thread = new Thread(new MemoryPieces(maps), "launcher-memory-pieces");
        thread.setDaemon(true);
        thread.start();
    }

    @Override
    public void run() {
        try {
            while (true) {
                Thread.sleep(look());
            }
        } catch (InterruptedException e) {
            // Nobody does it; without the count the game goes on as it would.
        }
    }

    /** Counts once, collects when it is time, and says how long to wait for the next look. */
    private long look() throws InterruptedException {
        try {
            int now = count();
            if (now < next) {
                return now >= GROWING ? OFTEN_MS : SELDOM_MS;
            }
            System.gc();
            // The blocks go back as Java finalizes what it collected, here too: its own
            // thread for it alone falls behind a game that goes on reading. Java hands
            // what it collected over a little later, so not at once and not only once.
            for (int i = 0; i < ROUNDS; i++) {
                Thread.sleep(ROUND_MS);
                System.runFinalization();
            }
            int left = count();
            next = after(left);
            System.out.println(COLLECTED + now + " to " + left);
            return OFTEN_MS;
        } catch (IOException e) {
            return UNREAD_MS;
        }
    }

    /** At how many pieces to ask again, when a collection left {@code left}: always more. */
    static int after(int left) {
        int more = Math.max(LEAST_MORE, Math.min(MORE, (LIMIT - left) / ROOM_PARTS));
        return Math.max(MANY, left + more);
    }

    private int count() throws IOException {
        int lines = 0;
        try (InputStream in = new FileInputStream(maps)) {
            for (int read = in.read(buffer); read > 0; read = in.read(buffer)) {
                for (int i = 0; i < read; i++) {
                    if (buffer[i] == '\n') {
                        lines++;
                    }
                }
            }
        }
        return lines;
    }
}
