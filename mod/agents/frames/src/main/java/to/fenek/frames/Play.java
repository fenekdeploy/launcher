package to.fenek.frames;

import java.lang.reflect.Field;
import java.lang.reflect.Method;
import java.nio.ByteBuffer;
import java.util.List;

/**
 * Whether the player is playing now: in a world with the mouse caught by the game (no
 * menu, pause, inventory or chat open, the window not left), and pressing a key, a
 * mouse button or moving the mouse in the last {@link #IDLE_NANOS}. Only those frames
 * count: a menu draws at the game's own 30 or 60 frames, and a player who walked away
 * gets 30 and then 10 frames from the game itself (1.21.2+), which say nothing about how
 * fast this computer draws the game.
 *
 * <p>It reads the window system's own state on the thread that shows the frames, inside
 * the call that shows one ({@link Look}), where the window is surely open and GLFW and
 * SDL may be asked; only calls that read memory the window system keeps (GLFW's cursor
 * mode, keys, buttons and the caught cursor's position; SDL's relative mouse mode,
 * keyboard focus and keys; LWJGL 2's caught mouse and keys). Anything it cannot
 * read leaves the frames counting as before ({@link #UNKNOWN}), and
 * {@code -Dfenekskins.frames=all} (the Game test's bot, which plays without input) counts
 * them all.
 */
final class Play {
    /** No input this long: the player is away. */
    static final long IDLE_NANOS = 20_000_000_000L;
    static final int PLAYING = 1;
    static final int NOT_PLAYING = 0;
    /** The window system could not be read: every frame counts, as before. */
    static final int UNKNOWN = -1;

    static final int GLFW_CURSOR = 0x00033001;
    static final int GLFW_CURSOR_DISABLED = 0x00034003;
    static final int GLFW_KEY_FIRST = 32;
    static final int GLFW_KEY_LAST = 348;
    static final int GLFW_MOUSE_BUTTON_LAST = 7;
    static final int LWJGL2_KEYS = 256;
    static final int LWJGL2_BUTTONS = 3;

    private final boolean all = "all".equals(System.getProperty("fenekskins.frames"));
    /** What the player was pressing and where the mouse was, at the last look. */
    private long input = Long.MIN_VALUE;
    private long inputAt = -1;

    /** Whether every frame counts, whatever the player does. */
    boolean all() {
        return all;
    }

    /**
     * {@link #PLAYING}, {@link #NOT_PLAYING} or {@link #UNKNOWN}, from the counted
     * classes (the ones {@link Swap} rewrote).
     */
    int poll(List<Class<?>> counted, long now) {
        if (all) {
            return UNKNOWN;
        }
        for (Class<?> type : counted) {
            long seen;
            try {
                String name = type.getName();
                if ("org.lwjgl.glfw.GLFW".equals(name)) {
                    seen = glfw(type);
                } else if ("org.lwjgl.sdl.SDLVideo".equals(name)) {
                    seen = sdl(type);
                } else if ("org.lwjgl.opengl.Display".equals(name)) {
                    seen = lwjgl2(type);
                } else {
                    continue;
                }
            } catch (Throwable unreadable) {
                continue;
            }
            return decide(seen, now);
        }
        return UNKNOWN;
    }

    /**
     * From what one look saw ({@link Long#MIN_VALUE} for no caught mouse, else a sign of
     * the keys, buttons and mouse position, negative while one is held).
     */
    int decide(long seen, long now) {
        if (seen == Long.MIN_VALUE) {
            input = Long.MIN_VALUE;
            inputAt = -1;
            return NOT_PLAYING;
        }
        if (seen != input || seen < 0 || inputAt < 0) {
            input = seen;
            inputAt = now;
        }
        return now - inputAt < IDLE_NANOS ? PLAYING : NOT_PLAYING;
    }

    /** A sign of what is held and where the mouse is: negative while anything is held. */
    static long sign(boolean held, long a, long b) {
        long mixed = (a * 31L + b) & Long.MAX_VALUE;
        return held ? -1L - (mixed & 0x3FFFFFFFFFFFFFFFL) : mixed;
    }

    private static long glfw(Class<?> glfw) throws Exception {
        long window = window(glfw);
        if (window == 0) {
            throw new IllegalStateException("no window yet");
        }
        Method mode = glfw.getMethod("glfwGetInputMode", long.class, int.class);
        if (((Integer) mode.invoke(null, window, GLFW_CURSOR)).intValue() != GLFW_CURSOR_DISABLED) {
            return Long.MIN_VALUE;
        }
        Method key = glfw.getMethod("glfwGetKey", long.class, int.class);
        Method button = glfw.getMethod("glfwGetMouseButton", long.class, int.class);
        boolean held = false;
        for (int k = GLFW_KEY_FIRST; k <= GLFW_KEY_LAST && !held; k++) {
            held = ((Integer) key.invoke(null, window, k)).intValue() != 0;
        }
        for (int b = 0; b <= GLFW_MOUSE_BUTTON_LAST && !held; b++) {
            held = ((Integer) button.invoke(null, window, b)).intValue() != 0;
        }
        // With the cursor caught GLFW gives its own virtual position, kept in memory.
        double[] x = new double[1];
        double[] y = new double[1];
        glfw.getMethod("glfwGetCursorPos", long.class, double[].class, double[].class)
                .invoke(null, window, x, y);
        return sign(held, Double.doubleToLongBits(x[0]), Double.doubleToLongBits(y[0]));
    }

    private static long sdl(Class<?> video) throws Exception {
        ClassLoader loader = video.getClassLoader();
        Class<?> keyboard = Class.forName("org.lwjgl.sdl.SDLKeyboard", false, loader);
        Class<?> mouse = Class.forName("org.lwjgl.sdl.SDLMouse", false, loader);
        // The window with the keyboard's focus: none while the player is in another one.
        long window = ((Long) keyboard.getMethod("SDL_GetKeyboardFocus").invoke(null)).longValue();
        if (window == 0) {
            return Long.MIN_VALUE;
        }
        Method relative = mouse.getMethod("SDL_GetWindowRelativeMouseMode", long.class);
        if (!((Boolean) relative.invoke(null, window)).booleanValue()) {
            return Long.MIN_VALUE;
        }
        boolean held = false;
        ByteBuffer keys = (ByteBuffer) keyboard.getMethod("SDL_GetKeyboardState").invoke(null);
        if (keys != null) {
            for (int i = keys.position(); i < keys.limit() && !held; i++) {
                held = keys.get(i) != 0;
            }
        }
        // Only the buttons: null pointers for the position.
        int buttons = ((Integer) mouse.getMethod("nSDL_GetMouseState", long.class, long.class)
                .invoke(null, 0L, 0L)).intValue();
        return sign(held || buttons != 0, 0, 0);
    }

    private static long lwjgl2(Class<?> display) throws Exception {
        ClassLoader loader = display.getClassLoader();
        Class<?> mouse = Class.forName("org.lwjgl.input.Mouse", false, loader);
        Class<?> keyboard = Class.forName("org.lwjgl.input.Keyboard", false, loader);
        if (!((Boolean) mouse.getMethod("isGrabbed").invoke(null)).booleanValue()
                || !((Boolean) display.getMethod("isActive").invoke(null)).booleanValue()) {
            return Long.MIN_VALUE;
        }
        Method key = keyboard.getMethod("isKeyDown", int.class);
        Method button = mouse.getMethod("isButtonDown", int.class);
        boolean held = false;
        for (int k = 1; k < LWJGL2_KEYS && !held; k++) {
            held = ((Boolean) key.invoke(null, k)).booleanValue();
        }
        for (int b = 0; b < LWJGL2_BUTTONS && !held; b++) {
            held = ((Boolean) button.invoke(null, b)).booleanValue();
        }
        int x = ((Integer) mouse.getMethod("getX").invoke(null)).intValue();
        int y = ((Integer) mouse.getMethod("getY").invoke(null)).intValue();
        return sign(held, x, y);
    }

    private static long window(Class<?> type) throws Exception {
        Field field = type.getField(Swap.WINDOW);
        return field.getLong(null);
    }

    /** Sets how much a frame counts in every counted class. */
    static void set(List<Class<?>> counted, int state) {
        long weight = state == NOT_PLAYING ? 0L : 1L;
        for (Class<?> type : counted) {
            try {
                type.getField(Swap.PLAYING).setLong(null, weight);
            } catch (Throwable ignored) {
                // Not one of ours.
            }
        }
    }
}
