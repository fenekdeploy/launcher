package to.fenek.skins.parental;

import to.fenek.skins.probe.Probe;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.LinkOption;
import java.nio.file.Path;

/**
 * The parental control's play time inside the game: with
 * {@code -Dfenekskins.parental=<instance>/runs/<run id>/parental}, which the launcher passes
 * while a daily limit or bedtime applies, the mod shows the game's own line above the hotbar
 * five minutes and one minute before play closes, then saves the world and closes the game as
 * its window's close button does. The launcher ends a game still open two minutes later.
 *
 * <p>The launcher writes the file as {@code {"endsAt": <Unix time in ms>}} and again when the
 * parent gives more time ({@code 0}: no end today). Nothing is written back; nothing about the
 * player or the world is read.
 */
public final class PlayClock {
    public static final String PROPERTY = "fenekskins.parental";
    static final String FILE = "parental";
    static final long POLL_MS = 2_000;
    static final long FIVE_MS = 5 * 60_000;
    static final long ONE_MS = 60_000;
    static final int MAX_FILE = 256;
    /** A day ahead at most: anything later is junk. */
    static final long LONGEST_MS = 24L * 60 * 60_000;

    /** What the game's layer does, in its own names, on its own thread. */
    public interface Game {
        /** The game's language code ({@code xx_xx}). */
        String language();

        /** The line above the hotbar, as a record playing or {@code /title actionbar} shows. */
        void overlay(String text);

        /** Saves the world and closes the game, as the window's close button. */
        void quit();
    }

    /** What to do at one look. */
    enum Step {
        NONE,
        FIVE,
        ONE,
        QUIT
    }

    /** What was done for the current end, so each step comes once. */
    static final class State {
        long endsAt;
        boolean five;
        boolean one;
        boolean quit;
    }

    private static boolean started;

    private PlayClock() {}

    /** Starts when the launcher asked for it: called by each game layer as the mod starts. */
    public static synchronized void start(final Game game) {
        if (started || game == null) {
            return;
        }
        started = true;
        final Path file;
        try {
            file = Probe.runFile(System.getProperty(PROPERTY), FILE);
        } catch (RuntimeException e) {
            return;
        }
        if (file == null) {
            return;
        }
        Thread thread = new Thread(new Runnable() {
            @Override
            public void run() {
                watch(game, file);
            }
        }, "Fenek Skins play time");
        thread.setDaemon(true);
        thread.setPriority(Thread.MIN_PRIORITY);
        thread.start();
    }

    private static void watch(Game game, Path file) {
        State state = new State();
        while (true) {
            long endsAt = read(file);
            Step step = step(state, endsAt, System.currentTimeMillis());
            try {
                switch (step) {
                    case FIVE:
                        game.overlay(Texts.fiveMinutesLeft(game.language()));
                        break;
                    case ONE:
                        game.overlay(Texts.oneMinuteLeft(game.language()));
                        break;
                    case QUIT:
                        game.quit();
                        break;
                    default:
                        break;
                }
            } catch (RuntimeException | LinkageError e) {
                // A layer that cannot do it here: the launcher still ends the game.
            }
            try {
                Thread.sleep(POLL_MS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return;
            }
        }
    }

    /**
     * The step for an end at {@code endsAt} (0: none) at {@code now}. A later end (more time)
     * starts the steps again for it; each step comes once, the latest that applies.
     */
    static Step step(State state, long endsAt, long now) {
        if (endsAt != state.endsAt) {
            boolean later = endsAt == 0 || endsAt > state.endsAt;
            state.endsAt = endsAt;
            if (later) {
                state.five = false;
                state.one = false;
                state.quit = false;
            }
        }
        if (endsAt <= 0) {
            return Step.NONE;
        }
        long left = endsAt - now;
        if (left <= 0) {
            if (state.quit) {
                return Step.NONE;
            }
            state.quit = true;
            state.one = true;
            state.five = true;
            return Step.QUIT;
        }
        if (left <= ONE_MS) {
            if (state.one) {
                return Step.NONE;
            }
            state.one = true;
            state.five = true;
            return Step.ONE;
        }
        if (left <= FIVE_MS) {
            if (state.five) {
                return Step.NONE;
            }
            state.five = true;
            return Step.FIVE;
        }
        return Step.NONE;
    }

    /** The end the file names, or 0 for none, no file or junk. */
    static long read(Path file) {
        try {
            if (!Files.isRegularFile(file, LinkOption.NOFOLLOW_LINKS) || Files.size(file) > MAX_FILE) {
                return 0;
            }
            String text = new String(Files.readAllBytes(file), StandardCharsets.UTF_8);
            return parse(text, System.currentTimeMillis());
        } catch (IOException | RuntimeException e) {
            return 0;
        }
    }

    static long parse(String text, long now) {
        try {
            JsonElement root = new JsonParser().parse(text);
            if (!root.isJsonObject()) {
                return 0;
            }
            JsonObject object = root.getAsJsonObject();
            JsonElement end = object.get("endsAt");
            if (end == null || !end.isJsonPrimitive() || !end.getAsJsonPrimitive().isNumber()) {
                return 0;
            }
            long at = end.getAsLong();
            if (at < 0 || at > now + LONGEST_MS) {
                return 0;
            }
            return at;
        } catch (RuntimeException e) {
            return 0;
        }
    }
}
