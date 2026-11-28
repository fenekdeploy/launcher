package to.fenek.frames;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.lang.reflect.Method;
import java.util.Collections;
import java.util.List;

import org.junit.jupiter.api.Test;
import org.lwjgl.input.Keyboard;
import org.lwjgl.input.Mouse;
import org.lwjgl.sdl.SDLKeyboard;
import org.lwjgl.sdl.SDLMouse;

class PlayTest {
    private static final long SECOND = 1_000_000_000L;

    private static byte[] bytes(String name) throws Exception {
        try (InputStream in = PlayTest.class.getResourceAsStream("/" + name + ".class")) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        }
    }

    /** The class rewritten by {@link Swap}, in a loader of its own. */
    private static Class<?> counted(String name) throws Exception {
        byte[] bytes = new Swap().transform(null, name, null, null, bytes(name));
        assertNotNull(bytes);
        return new ClassLoader(PlayTest.class.getClassLoader()) {
            Class<?> make() {
                return defineClass(name.replace('/', '.'), bytes, 0, bytes.length);
            }
        }.make();
    }

    private static long sum(Class<?> type) throws Exception {
        long sum = 0;
        for (long n : (long[]) type.getField(Swap.BINS).get(null)) {
            sum += n;
        }
        return sum;
    }

    @Test
    void frames_count_only_while_the_player_plays() throws Exception {
        Class<?> glfw = counted("org/lwjgl/glfw/GLFW");
        Method swap = glfw.getMethod("glfwSwapBuffers", long.class);
        List<Class<?>> list = Collections.<Class<?>>singletonList(glfw);
        // Before any look every frame counts, as before.
        swap.invoke(null, 7L);
        assertEquals(1, sum(glfw));
        assertEquals(7L, glfw.getField(Swap.WINDOW).getLong(null));

        Play play = new Play();
        // A menu: the cursor is free.
        assertEquals(Play.NOT_PLAYING, play.poll(list, 0));
        Play.set(list, Play.NOT_PLAYING);
        swap.invoke(null, 7L);
        assertEquals(1, sum(glfw));

        // In a world: the game caught the cursor.
        glfw.getField("cursorMode").setInt(null, Play.GLFW_CURSOR_DISABLED);
        assertEquals(Play.PLAYING, play.poll(list, SECOND));
        Play.set(list, Play.PLAYING);
        swap.invoke(null, 7L);
        assertEquals(2, sum(glfw));

        // Nothing pressed or moved for a while: away.
        assertEquals(Play.PLAYING, play.poll(list, 15 * SECOND));
        assertEquals(Play.NOT_PLAYING, play.poll(list, 22 * SECOND));
        // A key held keeps it playing, the mouse moved brings it back.
        @SuppressWarnings("unchecked")
        java.util.Set<Integer> keys = (java.util.Set<Integer>) glfw.getField("keys").get(null);
        keys.add(87);
        assertEquals(Play.PLAYING, play.poll(list, 40 * SECOND));
        assertEquals(Play.PLAYING, play.poll(list, 70 * SECOND));
        keys.clear();
        assertEquals(Play.PLAYING, play.poll(list, 80 * SECOND));
        assertEquals(Play.NOT_PLAYING, play.poll(list, 101 * SECOND));
        glfw.getField("cursorX").setDouble(null, 12.5);
        assertEquals(Play.PLAYING, play.poll(list, 102 * SECOND));
    }

    @Test
    void a_window_system_it_cannot_read_counts_every_frame() throws Exception {
        Class<?> glfw = counted("org/lwjgl/glfw/GLFW");
        List<Class<?>> list = Collections.<Class<?>>singletonList(glfw);
        // No frame shown yet: no window to ask.
        assertEquals(Play.UNKNOWN, new Play().poll(list, 0));
        Class<?> vulkan = counted("org/lwjgl/vulkan/KHRSwapchain");
        assertEquals(Play.UNKNOWN, new Play().poll(Collections.<Class<?>>singletonList(vulkan), 0));
        Play.set(list, Play.UNKNOWN);
        assertEquals(1L, glfw.getField(Swap.PLAYING).getLong(null));
    }

    @Test
    void sdl_plays_with_relative_mouse_in_the_focused_window() throws Exception {
        Class<?> video = counted("org/lwjgl/sdl/SDLVideo");
        List<Class<?>> list = Collections.<Class<?>>singletonList(video);
        Play play = new Play();
        SDLKeyboard.focus = 0;
        assertEquals(Play.NOT_PLAYING, play.poll(list, 0));
        SDLKeyboard.focus = 5;
        assertEquals(Play.NOT_PLAYING, play.poll(list, SECOND));
        SDLMouse.relative = 5;
        assertEquals(Play.PLAYING, play.poll(list, 2 * SECOND));
        assertEquals(Play.NOT_PLAYING, play.poll(list, 30 * SECOND));
        SDLKeyboard.keys.put(26, (byte) 1);
        assertEquals(Play.PLAYING, play.poll(list, 31 * SECOND));
        SDLKeyboard.keys.put(26, (byte) 0);
        SDLMouse.buttons = 1;
        assertEquals(Play.PLAYING, play.poll(list, 60 * SECOND));
        SDLMouse.buttons = 0;
        SDLMouse.relative = 0;
    }

    @Test
    void lwjgl_2_plays_with_the_mouse_caught_in_the_active_window() throws Exception {
        Class<?> display = counted("org/lwjgl/opengl/Display");
        List<Class<?>> list = Collections.<Class<?>>singletonList(display);
        Play play = new Play();
        Mouse.grabbed = false;
        assertEquals(Play.NOT_PLAYING, play.poll(list, 0));
        Mouse.grabbed = true;
        assertEquals(Play.PLAYING, play.poll(list, SECOND));
        display.getField("active").setBoolean(null, false);
        assertEquals(Play.NOT_PLAYING, play.poll(list, 2 * SECOND));
        display.getField("active").setBoolean(null, true);
        assertEquals(Play.PLAYING, play.poll(list, 3 * SECOND));
        assertEquals(Play.NOT_PLAYING, play.poll(list, 25 * SECOND));
        Keyboard.held = 17;
        assertEquals(Play.PLAYING, play.poll(list, 26 * SECOND));
        Keyboard.held = 0;
        Mouse.x = 3;
        assertEquals(Play.PLAYING, play.poll(list, 60 * SECOND));
        Mouse.grabbed = false;
    }

    @Test
    void the_game_test_counts_every_frame() {
        System.setProperty("fenekskins.frames", "all");
        try {
            Play play = new Play();
            assertEquals(true, play.all());
            assertEquals(Play.UNKNOWN, play.poll(Collections.<Class<?>>emptyList(), 0));
        } finally {
            System.clearProperty("fenekskins.frames");
        }
    }
}
