package to.fenek.skins.rejoin;

import java.lang.reflect.Method;
import java.lang.reflect.Modifier;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The waiting screen of a room world that restarts or is away ({@link Rejoin}) from 1.7.10 to
 * 1.20.1, which draw a screen in five ways that jars share. So the wait is told on the game's
 * own "Connection lost" screen, made anew each second with our words, and the game's screens
 * are looked at twenty times a second instead of being hooked. From 1.20.2 the game layers
 * have a screen of their own, laid out alike.
 *
 * <p>All of it runs on the game's thread; a thread of its own only asks for the next look, and
 * nothing is looked at until the launcher wrote its word.
 */
public final class RejoinWatch {
    private static final long LOOK_MS = 50;
    private static final long ASLEEP_MS = 5000;
    /** What a component made of a translation says of itself, in every release. */
    private static final Pattern PLAIN = Pattern.compile("^TextComponent\\{text='Disconnected(?: from server)?'");
    private static final Pattern KEY = Pattern.compile("^[A-Za-z]{1,40}\\{key='([A-Za-z0-9._-]{1,100})'");

    /** What a screen is to the wait. */
    public enum Kind {
        /** The title screen or the list of servers. */
        MENU,
        /** The game's "Connection lost". */
        LOST,
        OTHER
    }

    /** The game, as its layer tells it. Only {@link #later} is called off the game's thread. */
    public interface Game {
        /** Runs a task on the game's thread, or does nothing while there is no game yet. */
        void later(Runnable task);

        /** The open screen, or null. */
        Object screen();

        Kind kind(Object screen);

        /** Whether the player is in a world. */
        boolean inWorld();

        /** The address of the server the player is on, {@code 127.0.0.1:25565}, or null. */
        String address();

        /** The reason a "Connection lost" screen gives, as its component writes itself. */
        String reason(Object lost) throws ReflectiveOperationException;

        String lang();

        void show(Object screen);

        /** Shows the game's "Connection lost" screen with these words, and gives it back. */
        Object say(String title, String body, String button) throws ReflectiveOperationException;

        void join(String address) throws ReflectiveOperationException;
    }

    private static boolean started;

    private final Game game;
    /** The server of the last world, until the player is back in the menu. */
    private String joined;
    private boolean entered;
    private boolean rejoining;
    private Object lost;
    private Object ours;
    /** The game's own screen ours gave way to: never replaced again. */
    private Object givenUp;
    private Rejoin.Wait wait;
    private String button;
    private volatile boolean asked;

    RejoinWatch(Game game) {
        this.game = game;
    }

    /** Called by each game layer when the mod starts. */
    public static synchronized void start(Game game) {
        if (started || !Rejoin.shared()) {
            return;
        }
        started = true;
        final RejoinWatch watch = new RejoinWatch(game);
        Thread thread = new Thread(new Runnable() {
            @Override
            public void run() {
                watch.run();
            }
        }, "Fenek Skins rejoin");
        thread.setDaemon(true);
        thread.setPriority(Thread.MIN_PRIORITY);
        thread.start();
    }

    private void run() {
        final Runnable look = new Runnable() {
            @Override
            public void run() {
                asked = false;
                look();
            }
        };
        boolean awake = false;
        while (true) {
            try {
                awake = awake || Rejoin.word().state != Rejoin.State.UNKNOWN;
                if (awake && !asked) {
                    asked = true;
                    game.later(look);
                }
                Thread.sleep(awake ? LOOK_MS : ASLEEP_MS);
            } catch (InterruptedException e) {
                Thread.currentThread().interrupt();
                return;
            } catch (RuntimeException | LinkageError e) {
                return;
            }
        }
    }

    /** One look, a tick of the wait while our words are on the screen. */
    void look() {
        try {
            Object now = game.screen();
            if (ours != null && now == ours) {
                waiting();
                return;
            }
            ours = null;
            if (game.inWorld()) {
                enter();
                return;
            }
            entered = false;
            Kind kind = now == null ? Kind.OTHER : game.kind(now);
            if (kind == Kind.MENU) {
                // Left for the menu: a server that is then not reached is not the room lost.
                joined = null;
                rejoining = false;
                givenUp = null;
                Rejoin.Wait.over();
            } else if (kind == Kind.LOST && now != givenUp && joined != null
                    && Rejoin.lostConnection(key(game.reason(now))) && Rejoin.ours(joined)) {
                Rejoin.Text text = Rejoin.Text.of(game.lang());
                lost = now;
                button = text.menu;
                wait = Rejoin.Wait.of(text);
                say();
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            // The game's own screen stays.
            ours = null;
            joined = null;
        }
    }

    private void enter() {
        if (entered) {
            return;
        }
        String address = game.address();
        if (address == null) {
            return;
        }
        entered = true;
        joined = address;
        Rejoin.Wait.over();
        if (rejoining) {
            rejoining = false;
            Rejoin.rejoined();
        }
    }

    private void waiting() throws ReflectiveOperationException {
        if (!wait.looks()) {
            return;
        }
        Rejoin.Word word = Rejoin.word();
        Rejoin.Wait.Next next = wait.next(word);
        if (next == Rejoin.Wait.Next.JOIN) {
            ours = null;
            rejoining = true;
            game.join(word.address);
        } else if (next == Rejoin.Wait.Next.GIVE_UP) {
            ours = null;
            givenUp = lost;
            game.show(lost);
        } else {
            say();
        }
    }

    private void say() throws ReflectiveOperationException {
        ours = game.say("\u00a7f" + wait.title(), body(wait), button);
    }

    /** The lines under the title, in the colors of the screen from 1.20.2 on. */
    static String body(Rejoin.Wait wait) {
        StringBuilder out = new StringBuilder("\u00a77").append(wait.why());
        if (!wait.back().isEmpty()) {
            out.append("\n\u00a77").append(wait.back());
        }
        if (!wait.waited().isEmpty()) {
            out.append("\n\n\u00a7f").append(wait.waited());
        }
        return out.toString();
    }

    /**
     * The translation key a component names when it writes itself, or null for any other; a
     * connection's end that 1.7.10 and 1.8.9 say in plain words is {@code disconnect.lost}.
     */
    public static String key(String component) {
        if (component == null) {
            return null;
        }
        if (PLAIN.matcher(component).find()) {
            return "disconnect.lost";
        }
        Matcher key = KEY.matcher(component);
        return key.find() ? key.group(1) : null;
    }

    /**
     * What the one public method of {@code from} without arguments that gives exactly
     * {@code type} answers: releases name it otherwise. Null when there is no single one.
     */
    public static <T> T given(Object from, Class<T> type) throws ReflectiveOperationException {
        if (from == null) {
            return null;
        }
        Method found = null;
        for (Method method : from.getClass().getMethods()) {
            if (method.getParameterTypes().length == 0 && method.getReturnType() == type
                    && !Modifier.isStatic(method.getModifiers()) && !method.isSynthetic()) {
                if (found != null) {
                    return null;
                }
                found = method;
            }
        }
        return found == null ? null : type.cast(found.invoke(from));
    }
}
