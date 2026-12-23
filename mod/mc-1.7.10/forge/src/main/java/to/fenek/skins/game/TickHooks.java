package to.fenek.skins.game;

import net.minecraft.server.MinecraftServer;

/**
 * What {@code TickTransformer} (Forge) and the agent call after each {@code IntegratedServer.tick},
 * also of a paused world: 1.7.10 has no queue of tasks for the server's thread, later releases do.
 */
public final class TickHooks {
    private TickHooks() {}

    public static void ticked(Object server) {
        try {
            OldServer.ticked((MinecraftServer) server);
        } catch (LinkageError e) {
            // The game layer does not link here: the world ticks on, without a door.
        }
    }
}
