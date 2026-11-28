package net.minecraft.client;

/**
 * A stand-in game with ModLoader laid over its jar. The real game's classes name
 * ModLoader's from the default package, which Java source cannot, so this asks its own
 * class loader for it.
 */
public class Minecraft {
    /** The game folder field launchwrapper's injector sets, as in the real game. */
    private static java.io.File workDir;

    public static void main(String[] args) throws Exception {
        Class.forName("ModLoader", true, Minecraft.class.getClassLoader()).getMethod("init").invoke(null);
    }
}
