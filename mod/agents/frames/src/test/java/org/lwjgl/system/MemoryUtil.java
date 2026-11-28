package org.lwjgl.system;

import java.util.HashMap;
import java.util.Map;

/** Stands in for LWJGL's memory access in the tests: addresses are keys of a map. */
public final class MemoryUtil {
    public static final Map<Long, Long> memory = new HashMap<>();

    private MemoryUtil() {}

    public static long memGetAddress(long address) {
        Long value = memory.get(address);
        return value == null ? 0L : value;
    }

    public static void memPutAddress(long address, long value) {
        memory.put(address, value);
    }

    public static int memGetInt(long address) {
        return (int) memGetAddress(address);
    }

    public static void memPutInt(long address, int value) {
        memory.put(address, (long) value);
    }
}
