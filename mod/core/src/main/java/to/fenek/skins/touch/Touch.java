package to.fenek.skins.touch;

import to.fenek.skins.probe.Probe;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.StandardCopyOption;
import java.nio.file.StandardOpenOption;
import java.util.ArrayList;
import java.util.List;

/**
 * The touch controls' buttons by the player's state (stage 4): with
 * {@code -Dfenekskins.touch=<instance>/runs/<run id>/touch}, which the launcher passes on
 * a phone only, this says five times a second what the player could see for themselves:
 * in water, flying, riding, a living thing under the crosshair. The game screen reads the
 * file and shows "Dive", "Down" or "Dismount", and a tap on a mob hits it.
 *
 * <p>The file holds one line of the words that hold, in a fixed order ({@code water fly
 * ride mob}), empty when none; it is written only when that line changes, through a file
 * beside it moved in place. Nothing else about the player, the world or the server is
 * read or written. Each game layer gives its own {@link Look} in its own names; a look
 * that fails (a release without that method) is asked no more, and its word stays out.
 *
 * <p>Beside it, {@code slots} says where an open container's slots are ({@link Slots}), so
 * the arrow in the menus stops in a slot's middle; an empty line when none is open.
 * {@code menu} says where the open menu has something to press ({@link Cover}), so the
 * phone's own keys step aside only when a menu reaches them; an empty line without a menu.
 */
public final class Touch {
    public static final String PROPERTY = "fenekskins.touch";
    static final String FILE = "touch";
    static final String SLOTS_FILE = "slots";
    static final String MENU_FILE = "menu";
    static final long POLL_MS = 200;
    static final String[] WORDS = {"water", "fly", "ride", "mob"};

    private static boolean started;

    /** What the player could see for themselves, read in the game's own names. */
    public interface Look {
        /** The player is in water (jump swims up, sneak goes down). */
        boolean water();

        /** The player flies (creative or a mod's flight): jump goes up, sneak down. */
        boolean flying();

        /** The player rides something: sneak gets off. */
        boolean riding();

        /** A living thing is under the crosshair: a tap hits it. */
        boolean mob();

        /**
         * The container screen open now (a chest, the inventory, a furnace), or {@code null}:
         * its slots draw the arrow in the menus to them. A layer without it has none.
         */
        default Object container() {
            return null;
        }

        /** The game's container screen class, whose fields say where its slots are drawn. */
        default Class<?> containerClass() {
            return null;
        }

        /** The game's menus' size in their own units: {@code {width, height}}. */
        default int[] gui() {
            return null;
        }

        /** The active slots' corners inside the container's picture: x, y, x, y and so on. */
        default int[] slots(Object container) {
            return null;
        }

        /** The menu open now, or {@code null}. A layer without it never says where menus are. */
        default Object screen() {
            return null;
        }

        /** Adds what can be pressed in the open menu ({@link Cover#read} from 1.14 on). */
        default void parts(Object screen, List<Cover.Part> into) {}
    }

    private Touch() {}

    /** Starts when the launcher asked for it: called by each game layer as the mod starts. */
    public static synchronized void start(final Look look) {
        if (started) {
            return;
        }
        started = true;
        Path out;
        try {
            out = Probe.runFile(System.getProperty(PROPERTY), FILE);
        } catch (RuntimeException e) {
            out = null;
        }
        if (out == null || look == null) {
            return;
        }
        final Path file = out;
        Thread thread = new Thread(new Runnable() {
            @Override
            public void run() {
                watch(new Reader(look), file, POLL_MS, Long.MAX_VALUE);
            }
        }, "Fenek Skins touch");
        thread.setDaemon(true);
        thread.setPriority(Thread.MIN_PRIORITY);
        thread.start();
    }

    /** Asks the look every {@code poll} ms and writes the line when it changes. */
    static void watch(Reader reader, Path file, long poll, long rounds) {
        String said = null;
        String slotsSaid = null;
        String menuSaid = null;
        Path menuFile = file.getParent().resolve(MENU_FILE);
        Path slotsFile = file.getParent().resolve(SLOTS_FILE);
        for (long i = 0; i < rounds; i++) {
            String now = reader.line();
            if (!now.equals(said) && write(file, now)) {
                said = now;
            }
            String slots = reader.slots();
            if (!slots.equals(slotsSaid) && write(slotsFile, slots)) {
                slotsSaid = slots;
            }
            String menu = reader.menu();
            if (!menu.equals(menuSaid) && write(menuFile, menu)) {
                menuSaid = menu;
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
     * The look's answers as a line; a look that failed once is asked no more. The slots'
     * look is read from this thread while the game may be changing the container (the
     * creative screen rebuilds its slots on a tab change): an error of that kind keeps the
     * last answer and asks again, and only a look that is missing in this game
     * ({@link LinkageError}) or fails {@link #SLOTS_TRIES} times in a row is asked no more.
     */
    static final class Reader {
        /** Failures in a row before the slots' look is given up: 10 s at {@link #POLL_MS}. */
        static final int SLOTS_TRIES = 50;
        private final Look look;
        private final boolean[] broken = new boolean[WORDS.length];
        private boolean slotsBroken;
        private int slotsFailed;
        private String slotsLast = "";
        /** Rounds between two looks at the same menu: a list scrolls, a tab changes. */
        static final int MENU_ROUNDS = 3;
        private boolean menuBroken;
        private int menuFailed;
        private int menuAge;
        private Object menuOf;
        private String menuLast = "";

        Reader(Look look) {
            this.look = look;
        }

        String line() {
            StringBuilder out = new StringBuilder();
            for (int i = 0; i < WORDS.length; i++) {
                if (broken[i]) {
                    continue;
                }
                boolean holds;
                try {
                    holds = ask(i);
                } catch (RuntimeException | LinkageError e) {
                    broken[i] = true;
                    continue;
                }
                if (holds) {
                    if (out.length() > 0) {
                        out.append(' ');
                    }
                    out.append(WORDS[i]);
                }
            }
            return out.toString();
        }

        /** Where the open container's slots are ({@link Slots#line}), empty when none. */
        String slots() {
            if (slotsBroken) {
                return "";
            }
            String line;
            try {
                Object container = look.container();
                line = container == null ? null
                        : Slots.line(container, look.containerClass(), look.gui(), look.slots(container));
            } catch (LinkageError e) {
                slotsBroken = true;
                return "";
            } catch (RuntimeException e) {
                if (++slotsFailed >= SLOTS_TRIES) {
                    slotsBroken = true;
                    return "";
                }
                return slotsLast;
            }
            slotsFailed = 0;
            slotsLast = line == null ? "" : line;
            return slotsLast;
        }

        /**
         * Where the open menu can be pressed ({@link Cover#line}), empty when none is open. A
         * new menu is read at once, the same one every {@link #MENU_ROUNDS} rounds. It fails
         * the way the slots' look does.
         */
        String menu() {
            if (menuBroken) {
                return "";
            }
            try {
                Object screen = look.screen();
                if (screen != null && screen == menuOf && ++menuAge < MENU_ROUNDS) {
                    return menuLast;
                }
                String line = null;
                if (screen != null) {
                    List<Cover.Part> parts = new ArrayList<Cover.Part>();
                    look.parts(screen, parts);
                    // A mod's chest is known by its slots, which go to their own file.
                    boolean own = !Cover.foreign(screen) || look.container() == screen && !slotsLast.isEmpty();
                    line = Cover.line(parts, look.gui(), !own);
                }
                menuOf = screen;
                menuAge = 0;
                menuFailed = 0;
                menuLast = line == null ? "" : line;
            } catch (LinkageError e) {
                menuBroken = true;
                return "";
            } catch (RuntimeException e) {
                if (++menuFailed >= SLOTS_TRIES) {
                    menuBroken = true;
                    return "";
                }
            }
            return menuLast;
        }

        private boolean ask(int i) {
            switch (i) {
                case 0:
                    return look.water();
                case 1:
                    return look.flying();
                case 2:
                    return look.riding();
                default:
                    return look.mob();
            }
        }
    }

    /** Writes the line through a file beside it, moved in place at once. */
    static boolean write(Path file, String line) {
        Path part = file.getParent().resolve(file.getFileName() + ".part");
        try {
            Files.deleteIfExists(part);
            try (OutputStream out = Files.newOutputStream(part, StandardOpenOption.CREATE_NEW, StandardOpenOption.WRITE)) {
                out.write((line + "\n").getBytes(StandardCharsets.US_ASCII));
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
                // The next change tries again.
            }
            return false;
        }
    }
}
