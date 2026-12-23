package to.fenek.frames;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertThrows;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.InputStream;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;

import org.junit.jupiter.api.Test;

class SwapTest {
    private static byte[] bytes(String name) throws Exception {
        try (InputStream in = SwapTest.class.getResourceAsStream("/" + name + ".class")) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            for (int n; (n = in.read(buffer)) > 0; ) {
                out.write(buffer, 0, n);
            }
            return out.toByteArray();
        }
    }

    /** Defines one class from bytes, everything else from the parent. */
    private static Class<?> define(String name, byte[] bytes) {
        return new ClassLoader(SwapTest.class.getClassLoader()) {
            Class<?> make() {
                return defineClass(name.replace('/', '.'), bytes, 0, bytes.length);
            }
        }.make();
    }

    private static long sum(long[] bins) {
        long sum = 0;
        for (long n : bins) {
            sum += n;
        }
        return sum;
    }

    @Test
    void every_shown_frame_is_counted_on_lwjgl_3() throws Exception {
        String name = "org/lwjgl/glfw/GLFW";
        byte[] counted = new Swap().transform(null, name, null, null, bytes(name));
        assertNotNull(counted);
        Class<?> glfw = define(name, counted);
        Method swap = glfw.getMethod("glfwSwapBuffers", long.class);
        for (long window = 1; window <= 6; window++) {
            swap.invoke(null, window);
        }
        assertEquals(6, glfw.getField("shown").getInt(null));
        long[] bins = (long[]) glfw.getField(Swap.BINS).get(null);
        assertEquals(Swap.SIZE, bins.length);
        assertEquals(6, sum(bins));
        assertTrue(glfw.getField(Swap.LAST).getLong(null) != 0);
        // The method's own checks still work.
        InvocationTargetException thrown =
                assertThrows(InvocationTargetException.class, () -> swap.invoke(null, 0L));
        assertTrue(thrown.getCause() instanceof IllegalArgumentException);
        // Counted once only.
        assertNull(Swap.rewrite(counted, "glfwSwapBuffers", "(J)V"));
    }

    @Test
    void lwjgl_2_counts_once_per_frame_without_a_static_initializer() throws Exception {
        String name = "org/lwjgl/opengl/Display";
        byte[] counted = new Swap().transform(null, name, null, null, bytes(name));
        assertNotNull(counted);
        Class<?> display = define(name, counted);
        display.getMethod("update").invoke(null);
        display.getMethod("update", boolean.class).invoke(null, false);
        long[] bins = (long[]) display.getField(Swap.BINS).get(null);
        assertEquals(2, sum(bins));
    }

    @Test
    void every_vulkan_present_is_counted() throws Exception {
        String name = "org/lwjgl/vulkan/KHRSwapchain";
        String present = "(Lorg/lwjgl/vulkan/VkQueue;J)I";
        byte[] counted = new Swap().transform(null, name, null, null, bytes(name));
        assertNotNull(counted);
        Class<?> khr = define(name, counted);
        Class<?> queueClass = Class.forName("org.lwjgl.vulkan.VkQueue");
        Object queue = queueClass.getConstructor(long.class).newInstance(7L);
        Method unchecked = khr.getMethod("nvkQueuePresentKHR", queueClass, long.class);
        Method checked = khr.getMethod("vkQueuePresentKHR", queueClass, long.class);
        // The result of the call stays the game's.
        assertEquals(0, unchecked.invoke(null, queue, 2L));
        assertEquals(1000001003, unchecked.invoke(null, queue, 3L));
        // The public call goes through the unchecked one and is counted once.
        assertEquals(0, checked.invoke(null, queue, 4L));
        assertEquals(3, khr.getField("shown").getInt(null));
        long[] bins = (long[]) khr.getField(Swap.BINS).get(null);
        assertEquals(Swap.SIZE, bins.length);
        assertEquals(3, sum(bins));
        assertTrue(khr.getField(Swap.LAST).getLong(null) != 0);
        // The method's own checks still work.
        InvocationTargetException thrown =
                assertThrows(InvocationTargetException.class, () -> checked.invoke(null, queue, 0L));
        assertTrue(thrown.getCause() instanceof NullPointerException);
        assertNull(Swap.rewrite(counted, "nvkQueuePresentKHR", present));
        // The report finds the class by its name, like the GL ones.
        assertEquals(present, Swap.target(name)[2]);
    }

    @Test
    void every_dxgi_present_is_counted() throws Exception {
        String name = "com/mojang/renderpearl/util/dx/dxgi/DXGISwapchain3";
        byte[] counted = new Swap().transform(null, name, null, null, bytes(name));
        assertNotNull(counted);
        Class<?> chain = define(name, counted);
        Object swapchain = chain.getConstructor().newInstance();
        Method present = chain.getMethod("present", int.class, int.class);
        // The result of the call stays the game's.
        assertEquals(0, present.invoke(swapchain, 1, 0));
        assertEquals(0x087A0001, present.invoke(swapchain, 0, 0x200));
        assertEquals(2, chain.getField("shown").getInt(swapchain));
        long[] bins = (long[]) chain.getField(Swap.BINS).get(null);
        assertEquals(2, sum(bins));
        assertNull(Swap.rewrite(counted, "present", "(II)I"));
    }

    @Test
    void other_classes_and_junk_are_left_alone() throws Exception {
        Swap swap = new Swap();
        assertNull(swap.transform(null, "to/fenek/frames/SwapTest", null, null, bytes("to/fenek/frames/SwapTest")));
        assertNull(swap.transform(null, "org/lwjgl/glfw/GLFW", null, null, new byte[] {1, 2, 3}));
        assertNull(swap.transform(null, "org/lwjgl/glfw/GLFW", SwapTest.class, null, bytes("org/lwjgl/glfw/GLFW")));
        assertNull(swap.transform(null, null, null, null, bytes("org/lwjgl/glfw/GLFW")));
        // A class of that name without the method stays as it is.
        assertNull(Swap.rewrite(bytes("org/lwjgl/glfw/GLFW"), "glfwSwapBuffers", "(JJ)V"));
    }

    @Test
    void the_report_names_only_bins_with_frames() {
        long[] bins = new long[Swap.SIZE];
        bins[69] = 3;
        bins[Swap.SIZE - 1] = 1;
        assertEquals(
                "{\"version\":1,\"seconds\":12,\"step\":100000,\"bins\":[[69,3],[9999,1]]}",
                Report.json(12, bins));
    }

    @Test
    void only_an_absolute_json_file_is_written() {
        String root = new File("").getAbsolutePath();
        assertNotNull(Report.target(new File(root, "frames.json").getPath()));
        assertNull(Report.target(null));
        assertNull(Report.target(""));
        assertNull(Report.target("frames.json"));
        assertNull(Report.target(new File(root, "frames.txt").getPath()));
        assertNull(Report.target(new File(root, "a\nb.json").getPath()));
        StringBuilder long_ = new StringBuilder(root).append('/');
        for (int i = 0; i < Report.MAX_PATH; i++) {
            long_.append('a');
        }
        assertNull(Report.target(long_.append(".json").toString()));
    }
}
