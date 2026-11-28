package to.fenek.frames;

import java.util.Collections;
import java.util.List;
import java.util.concurrent.atomic.AtomicBoolean;

/**
 * Whether the player plays ({@link Play}), looked at on the thread that shows the frames,
 * inside the call that shows one ({@link Swap} calls {@link #run()} there). GLFW and SDL
 * want their window asked from that thread, and the window is surely there while it
 * shows a frame: a look from the agent's own thread could ask the operating system from
 * the wrong thread, or ask a window the game just closed. {@link Report} asks for a look a
 * few times a second; every other frame costs one read of a field.
 */
final class Look implements Runnable {
    /** An answer older than this: the game shows no frames, so nobody plays it. */
    static final long STALE_NANOS = 10_000_000_000L;

    private final Play play = new Play();
    private final AtomicBoolean due = new AtomicBoolean();
    private volatile List<Class<?>> counted = Collections.emptyList();
    private volatile int state = Play.UNKNOWN;
    private volatile long answeredAt = -1;

    /** Whether every frame counts, whatever the player does. */
    boolean all() {
        return play.all();
    }

    /** The next frame looks, in these counted classes. */
    void ask(List<Class<?>> classes) {
        counted = classes;
        due.set(true);
    }

    /** The last answer: {@link Play#PLAYING}, {@link Play#NOT_PLAYING} or {@link Play#UNKNOWN}. */
    int state() {
        return state;
    }

    /** Whether a frame answered in the last {@link #STALE_NANOS}, or none ever has. */
    boolean fresh(long now) {
        long at = answeredAt;
        return at < 0 || now - at < STALE_NANOS;
    }

    @Override
    public void run() {
        if (!due.get() || !due.compareAndSet(true, false)) {
            return;
        }
        try {
            synchronized (play) {
                long now = System.nanoTime();
                state = play.poll(counted, now);
                answeredAt = now;
            }
        } catch (Throwable ignored) {
            // Never in the game's way: the next frame looks again.
        }
    }
}
