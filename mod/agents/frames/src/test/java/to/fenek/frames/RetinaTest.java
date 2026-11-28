package to.fenek.frames;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.InputStream;
import java.lang.reflect.Method;
import java.util.HashMap;
import java.util.Map;

import org.lwjgl.system.MemoryUtil;
import org.lwjgl.system.windows.User32;

import org.junit.jupiter.api.Test;

class RetinaTest {
    private static byte[] bytes(String name) throws Exception {
        try (InputStream in = RetinaTest.class.getResourceAsStream("/" + name + ".class")) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        }
    }

    private static Class<?> define(String name, byte[] bytes) {
        return new ClassLoader(RetinaTest.class.getClassLoader()) {
            Class<?> make() {
                return defineClass(name.replace('/', '.'), bytes, 0, bytes.length);
            }
        }.make();
    }

    /** The classes in one loader of their own, so they see each other's changed bytes. */
    private static ClassLoader together(final Map<String, byte[]> classes) {
        return new ClassLoader(RetinaTest.class.getClassLoader()) {
            @Override
            protected Class<?> loadClass(String name, boolean resolve) throws ClassNotFoundException {
                synchronized (getClassLoadingLock(name)) {
                    byte[] bytes = classes.get(name.replace('.', '/'));
                    if (bytes == null) {
                        return super.loadClass(name, resolve);
                    }
                    Class<?> made = findLoadedClass(name);
                    return made != null ? made : defineClass(name, bytes, 0, bytes.length);
                }
            }
        };
    }

    @Test
    void a_glfw_framebuffer_is_the_windows_size() throws Exception {
        String name = Retina.GLFW;
        Class<?> glfw = define(name, new Retina(false).transform(null, name, null, null, bytes(name)));
        Method size = glfw.getMethod("nglfwGetFramebufferSize", long.class, long.class, long.class);
        MemoryUtil.memory.clear();
        size.invoke(null, 1280_0720L, 100L, 200L);
        assertEquals(1280, MemoryUtil.memGetInt(100L));
        assertEquals(720, MemoryUtil.memGetInt(200L));
        // Its early return, when the game wants only the width, gets the change too.
        MemoryUtil.memory.clear();
        size.invoke(null, 1280_0720L, 100L, 0L);
        assertEquals(1280, MemoryUtil.memGetInt(100L));
        assertFalse(MemoryUtil.memory.containsKey(0L));
        // Minecraft asks with arrays.
        int[] width = new int[1];
        int[] height = new int[1];
        glfw.getMethod("glfwGetFramebufferSize", long.class, int[].class, int[].class)
                .invoke(null, 1280_0720L, width, height);
        assertEquals(1280, width[0]);
        assertEquals(720, height[0]);
    }

    @Test
    void the_size_callback_gets_the_windows_size() throws Exception {
        String name = Retina.SIZE_CALLBACK;
        Map<String, byte[]> classes = new HashMap<>();
        classes.put(name, new Retina(false).transform(null, name, null, null, bytes(name)));
        classes.put("org/lwjgl/glfw/SizeSeen", bytes("org/lwjgl/glfw/SizeSeen"));
        Class<?> seen = together(classes).loadClass("org.lwjgl.glfw.SizeSeen");
        // libffi's arguments: the addresses of the window, the width and the height.
        MemoryUtil.memory.clear();
        long args = 1000L;
        MemoryUtil.memPutAddress(args, 2000L);
        MemoryUtil.memPutAddress(args + 8, 3000L);
        MemoryUtil.memPutAddress(args + 16, 4000L);
        MemoryUtil.memPutAddress(2000L, 1280_0720L);
        MemoryUtil.memPutInt(3000L, 2560);
        MemoryUtil.memPutInt(4000L, 1440);
        seen.getMethod("callback", long.class, long.class)
                .invoke(seen.getConstructor().newInstance(), 0L, args);
        assertEquals(1280, seen.getField("width").getInt(null));
        assertEquals(720, seen.getField("height").getInt(null));
    }

    @Test
    void glfw_is_left_alone_beside_an_older_callback() throws Exception {
        // LWJGL 3.2's callback (dyncall) is not there to change: neither is the window.
        ClassLoader without = new ClassLoader(null) {};
        assertNull(new Retina(false).transform(without, Retina.GLFW, null, null, bytes(Retina.GLFW)));
        assertFalse(Retina.callbackShaped(without));
        assertTrue(Retina.callbackShaped(null));
    }

    @Test
    @SuppressWarnings("unchecked")
    void a_glfw_window_is_made_without_retina() throws Exception {
        String name = Retina.GLFW;
        byte[] changed = new Retina(false).transform(null, name, null, null, bytes(name));
        assertNotNull(changed);
        Class<?> glfw = define(name, changed);
        Map<Integer, Integer> hints = (Map<Integer, Integer>) glfw.getField("hints").get(null);
        // The game's own hint, set before the window, is overruled.
        glfw.getMethod("glfwWindowHint", int.class, int.class)
                .invoke(null, Retina.GLFW_COCOA_RETINA_FRAMEBUFFER, 1);
        Method create = glfw.getMethod(
                "glfwCreateWindow", int.class, int.class, CharSequence.class, long.class, long.class);
        assertEquals(1280_0720L, create.invoke(null, 1280, 720, "Minecraft", 0L, 0L));
        assertEquals(Integer.valueOf(0), hints.get(Retina.GLFW_COCOA_RETINA_FRAMEBUFFER));
        // The method's own branch still works.
        assertEquals(0L, create.invoke(null, 0, 720, "Minecraft", 0L, 0L));
    }

    @Test
    void the_frame_count_and_retina_off_go_together() throws Exception {
        String name = Retina.GLFW;
        byte[] counted = new Swap().transform(null, name, null, null, bytes(name));
        byte[] both = new Retina(false).transform(null, name, null, null, counted);
        assertNotNull(both);
        Class<?> glfw = define(name, both);
        glfw.getMethod("glfwSwapBuffers", long.class).invoke(null, 1L);
        long[] bins = (long[]) glfw.getField(Swap.BINS).get(null);
        long sum = 0;
        for (long n : bins) {
            sum += n;
        }
        assertEquals(1, sum);
        glfw.getMethod("nglfwCreateWindow", int.class, int.class, long.class, long.class, long.class)
                .invoke(null, 800, 600, 1L, 0L, 0L);
        assertEquals(Integer.valueOf(0), ((Map<?, ?>) glfw.getField("hints").get(null))
                .get(Retina.GLFW_COCOA_RETINA_FRAMEBUFFER));
    }

    @Test
    void an_sdl_window_loses_only_high_pixel_density() throws Exception {
        String name = Retina.SDL;
        byte[] changed = new Retina(false).transform(null, name, null, null, bytes(name));
        assertNotNull(changed);
        Class<?> sdl = define(name, changed);
        // 26.4's window: high pixel density, resizable, hidden.
        long game = 0x2028L;
        Method create = sdl.getMethod("SDL_CreateWindow", CharSequence.class, int.class, int.class, long.class);
        assertEquals(1L, create.invoke(null, "Minecraft", 1280, 720, game));
        assertEquals(0x28L, sdl.getField("flags").getLong(null));
        assertEquals(0L, create.invoke(null, "Minecraft", 0, 720, -1L));
        assertEquals(-1L & ~Retina.SDL_WINDOW_HIGH_PIXEL_DENSITY, sdl.getField("flags").getLong(null));
    }

    @Test
    @SuppressWarnings("unchecked")
    void on_windows_a_glfw_window_is_made_at_96_dpi() throws Exception {
        String name = Retina.GLFW;
        byte[] changed = new Retina(true).transform(null, name, null, null, bytes(name));
        assertNotNull(changed);
        Class<?> glfw = define(name, changed);
        User32.missing = false;
        User32.context = -4L;
        Method create = glfw.getMethod(
                "glfwCreateWindow", int.class, int.class, CharSequence.class, long.class, long.class);
        assertEquals(1280_0720L, create.invoke(null, 1280, 720, "Minecraft", 0L, 0L));
        assertEquals(Retina.DPI_AWARENESS_CONTEXT_UNAWARE, User32.context);
        // No Mac hint, and the sizes are Windows' own (the window's, in points already).
        Map<Integer, Integer> hints = (Map<Integer, Integer>) glfw.getField("hints").get(null);
        assertFalse(hints.containsKey(Retina.GLFW_COCOA_RETINA_FRAMEBUFFER));
        int[] width = new int[1];
        int[] height = new int[1];
        glfw.getMethod("glfwGetFramebufferSize", long.class, int[].class, int[].class)
                .invoke(null, 1280_0720L, width, height);
        assertEquals(2560, width[0]);
        assertNull(new Retina(true).transform(
                null, Retina.SIZE_CALLBACK, null, null, bytes(Retina.SIZE_CALLBACK)));
        // A Windows without the call still gets its window, and the method's branch works.
        User32.missing = true;
        try {
            assertEquals(800_0600L, create.invoke(null, 800, 600, "Minecraft", 0L, 0L));
            assertEquals(0L, create.invoke(null, 0, 600, "Minecraft", 0L, 0L));
        } finally {
            User32.missing = false;
        }
    }

    @Test
    void on_windows_glfw_is_changed_beside_an_older_callback_too() throws Exception {
        // The scale needs no callback: LWJGL 3.2's GLFW gets it as well.
        ClassLoader without = new ClassLoader(null) {};
        assertNotNull(new Retina(true).transform(without, Retina.GLFW, null, null, bytes(Retina.GLFW)));
    }

    @Test
    void on_windows_an_sdl_window_is_made_at_96_dpi() throws Exception {
        String name = Retina.SDL;
        Class<?> sdl = define(name, new Retina(true).transform(null, name, null, null, bytes(name)));
        User32.missing = false;
        User32.context = -4L;
        Method create = sdl.getMethod("SDL_CreateWindow", CharSequence.class, int.class, int.class, long.class);
        assertEquals(1L, create.invoke(null, "Minecraft", 1280, 720, 0x2028L));
        assertEquals(Retina.DPI_AWARENESS_CONTEXT_UNAWARE, User32.context);
        assertEquals(0x28L, sdl.getField("flags").getLong(null));
        User32.missing = true;
        try {
            assertEquals(1L, create.invoke(null, "Minecraft", 1280, 720, 0x2028L));
        } finally {
            User32.missing = false;
        }
    }

    @Test
    void off_windows_user32_is_never_called() throws Exception {
        User32.context = -4L;
        String name = Retina.SDL;
        Class<?> sdl = define(name, new Retina(false).transform(null, name, null, null, bytes(name)));
        sdl.getMethod("SDL_CreateWindow", CharSequence.class, int.class, int.class, long.class)
                .invoke(null, "Minecraft", 1280, 720, 0x2028L);
        Class<?> glfw = define(Retina.GLFW,
                new Retina(false).transform(null, Retina.GLFW, null, null, bytes(Retina.GLFW)));
        glfw.getMethod("nglfwCreateWindow", int.class, int.class, long.class, long.class, long.class)
                .invoke(null, 800, 600, 1L, 0L, 0L);
        assertEquals(-4L, User32.context);
    }

    @Test
    void other_classes_and_redefinitions_are_left_alone() throws Exception {
        Retina retina = new Retina(false);
        assertNull(retina.transform(null, "org/lwjgl/opengl/Display", null, null,
                bytes("org/lwjgl/opengl/Display")));
        assertNull(retina.transform(null, Retina.GLFW, Object.class, null, bytes(Retina.GLFW)));
        assertNull(retina.transform(null, Retina.GLFW, null, null, new byte[] {1, 2, 3}));
        assertNull(retina.transform(null, null, null, null, null));
    }

    @Test
    void only_off_asks_for_it() {
        String before = System.getProperty(Retina.PROPERTY);
        try {
            System.clearProperty(Retina.PROPERTY);
            assertFalse(Retina.asked());
            System.setProperty(Retina.PROPERTY, "on");
            assertFalse(Retina.asked());
            System.setProperty(Retina.PROPERTY, "OFF");
            assertFalse(Retina.asked());
            System.setProperty(Retina.PROPERTY, "off");
            assertTrue(Retina.asked());
        } finally {
            if (before == null) {
                System.clearProperty(Retina.PROPERTY);
            } else {
                System.setProperty(Retina.PROPERTY, before);
            }
        }
    }
}
