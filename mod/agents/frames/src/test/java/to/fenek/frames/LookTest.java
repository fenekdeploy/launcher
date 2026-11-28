package to.fenek.frames;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.lang.reflect.Method;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.atomic.AtomicReference;

import org.junit.jupiter.api.Test;

class LookTest {
    private static byte[] bytes(String name) throws Exception {
        try (InputStream in = LookTest.class.getResourceAsStream("/" + name + ".class")) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        }
    }

    private static Class<?> counted(String name) throws Exception {
        byte[] bytes = new Swap().transform(null, name, null, null, bytes(name));
        assertNotNull(bytes);
        return new ClassLoader(LookTest.class.getClassLoader()) {
            Class<?> make() {
                return defineClass(name.replace('/', '.'), bytes, 0, bytes.length);
            }
        }.make();
    }

    /** Shows one frame from a thread of its own, the game's render thread in the test. */
    private static Thread frame(final Method swap) throws Exception {
        final AtomicReference<Throwable> failed = new AtomicReference<>();
        Thread render = new Thread(() -> {
            try {
                swap.invoke(null, 7L);
            } catch (Throwable error) {
                failed.set(error);
            }
        }, "Render thread");
        render.start();
        render.join();
        assertNull(failed.get());
        return render;
    }

    @Test
    void the_window_is_asked_only_on_the_thread_that_shows_frames() throws Exception {
        Class<?> glfw = counted("org/lwjgl/glfw/GLFW");
        Method swap = glfw.getMethod("glfwSwapBuffers", long.class);
        // Before the agent puts its look there, a frame runs a thread that does nothing.
        assertNotNull(glfw.getField(Swap.LOOK).get(null));
        frame(swap);
        assertNull(glfw.getField("askedOn").get(null));

        Look look = new Look();
        glfw.getField(Swap.LOOK).set(null, look);
        List<Class<?>> list = Collections.<Class<?>>singletonList(glfw);
        // No look asked for: the frame only counts.
        frame(swap);
        assertNull(glfw.getField("askedOn").get(null));
        assertEquals(Play.UNKNOWN, look.state());

        // Asked from the agent's thread (this one), answered by the next frame on its own.
        glfw.getField("cursorMode").setInt(null, Play.GLFW_CURSOR_DISABLED);
        look.ask(list);
        assertNull(glfw.getField("askedOn").get(null));
        Thread render = frame(swap);
        assertSame(render, glfw.getField("askedOn").get(null));
        assertEquals(Play.PLAYING, look.state());

        // One look per ask: the next frame does not ask again.
        glfw.getField("askedOn").set(null, null);
        frame(swap);
        assertNull(glfw.getField("askedOn").get(null));

        glfw.getField("cursorMode").setInt(null, 0x00034001);
        look.ask(list);
        frame(swap);
        assertEquals(Play.NOT_PLAYING, look.state());
    }

    @Test
    void a_game_that_shows_no_frames_is_not_played() {
        Look look = new Look();
        // No answer yet: as before, the time counts.
        assertTrue(look.fresh(0));
        look.ask(Collections.<Class<?>>emptyList());
        look.run();
        long answered = System.nanoTime();
        assertTrue(look.fresh(answered + Look.STALE_NANOS / 2));
        assertFalse(look.fresh(answered + Look.STALE_NANOS + 1_000_000_000L));
    }
}
