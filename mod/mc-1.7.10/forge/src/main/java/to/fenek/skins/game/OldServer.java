package to.fenek.skins.game;

import java.io.IOException;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.List;
import java.util.Queue;
import java.util.concurrent.ConcurrentLinkedQueue;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.management.ServerConfigurationManager;
import net.minecraft.world.WorldServer;
import net.minecraft.world.storage.ThreadedFileIOBase;

/** What {@link InviteHost} asks of the game in this release's own names: 1.7.10. */
final class OldServer {
    /** The player list's class, which holds the mode "Open to LAN" gives new players. */
    static final Class<?> PLAYERS = ServerConfigurationManager.class;
    /** Whether tasks wait for {@link TickHooks}: only in 1.7.10, whose server takes none. */
    static final boolean TICKED = true;
    private static final Queue<Task> TASKS = new ConcurrentLinkedQueue<>();

    private OldServer() {}

    static Object players(MinecraftServer server) {
        return server.getConfigurationManager();
    }

    static void savePlayers(MinecraftServer server) {
        server.getConfigurationManager().saveAllPlayerData();
    }

    static void listen(MinecraftServer server, InetAddress address, int port) throws IOException {
        server.func_147137_ag().addLanEndpoint(address, port);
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
        return level.levelSaving;
    }

    static void hold(WorldServer level, boolean hold) {
        level.levelSaving = hold;
    }

    static void waitWritten() throws InterruptedException {
        ThreadedFileIOBase.threadedIOInstance.waitForFinish();
    }

    /** On the server's thread, also while the world is paused. */
    static void run(MinecraftServer server, Runnable task) {
        TASKS.add(new Task(server, task));
    }

    static void ticked(MinecraftServer server) {
        Task next;
        while ((next = TASKS.poll()) != null) {
            // One left over from a world that has been closed is no longer to run.
            if (next.server == server) {
                try {
                    next.task.run();
                } catch (RuntimeException e) {
                    // As in later releases: a task that fails does not stop the world's tick.
                    // The launcher hears of no save.
                }
            }
        }
    }

    /** A task and the server it is for. */
    private static final class Task {
        final MinecraftServer server;
        final Runnable task;

        Task(MinecraftServer server, Runnable task) {
            this.server = server;
            this.task = task;
        }
    }
}
