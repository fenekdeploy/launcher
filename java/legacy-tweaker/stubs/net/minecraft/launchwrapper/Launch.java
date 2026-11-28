package net.minecraft.launchwrapper;

import java.util.Map;

/** Compile-time stand-in for launchwrapper; the game's own jar is used at run time. */
public class Launch {
    public static Map<String, Object> blackboard;
    public static LaunchClassLoader classLoader;
}
