package to.fenek.skins.game;

import java.io.IOException;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.management.ServerConfigurationManager;
import net.minecraft.world.WorldServer;
import net.minecraft.world.storage.ThreadedFileIOBase;

/** What {@link InviteHost} asks of the game in this release's own names: 1.8.9. */
final class OldServer {
    /** The player list's class, which holds the mode "Open to LAN" gives new players. */
    static final Class<?> PLAYERS = ServerConfigurationManager.class;
    /** Whether tasks wait for a tick's hook: only in 1.7.10, whose server takes none. */
    static final boolean TICKED = false;

    private OldServer() {}

    static Object players(MinecraftServer server) {
        return server.getConfigurationManager();
    }

    static void savePlayers(MinecraftServer server) {
        server.getConfigurationManager().saveAllPlayerData();
    }

    static void listen(MinecraftServer server, InetAddress address, int port) throws IOException {
        server.getNetworkSystem().addLanEndpoint(address, port);
    }

    static Iterable<WorldServer> levels(MinecraftServer server) {
        List<WorldServer> levels = new ArrayList<>();
        for (WorldServer level : server.worldServers) {
            if (level != null) {
                levels.add(level);
            }
        }
        return levels;
    }

    static boolean held(WorldServer level) {
        return level.disableLevelSaving;
    }

    static void hold(WorldServer level, boolean hold) {
        level.disableLevelSaving = hold;
    }

    static void waitWritten() throws InterruptedException {
        ThreadedFileIOBase.getThreadedIOInstance().waitForFinish();
    }

    /** On the server's thread, also while the world is paused. */
    static void run(MinecraftServer server, Runnable task) {
        server.addScheduledTask(task);
    }
}
