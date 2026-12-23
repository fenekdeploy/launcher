package to.fenek.skins.game;

import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.InvocationTargetException;
import java.lang.reflect.Method;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.List;
import net.minecraft.network.NetworkSystem;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.management.PlayerList;
import net.minecraft.world.WorldServer;
import net.minecraft.world.storage.ThreadedFileIOBase;

/** What {@link InviteHost} asks of the game in this release's own names: 1.9.4 to 1.12.2. */
final class OldServer {
    /** The player list's class, which holds the mode "Open to LAN" gives new players. */
    static final Class<?> PLAYERS = PlayerList.class;
    /** Whether tasks wait for a tick's hook: only in 1.7.10, whose server takes none. */
    static final boolean TICKED = false;
    /** The server's levels and its listener's opening of a port: the mappings of 1.12 name them otherwise. */
    private static final Field LEVELS = levels();
    private static final Method LISTEN = listen();

    private OldServer() {}

    static Object players(MinecraftServer server) {
        return server.getPlayerList();
    }

    static void savePlayers(MinecraftServer server) {
        server.getPlayerList().saveAllPlayerData();
    }

    static void listen(MinecraftServer server, InetAddress address, int port) throws IOException {
        try {
            LISTEN.invoke(server.getNetworkSystem(), address, port);
        } catch (InvocationTargetException e) {
            throw new IOException(e.getCause());
        } catch (IllegalAccessException e) {
            throw new IOException(e);
        }
    }

    static Iterable<WorldServer> levels(MinecraftServer server) {
        List<WorldServer> levels = new ArrayList<>();
        try {
            for (WorldServer level : (WorldServer[]) LEVELS.get(server)) {
                if (level != null) {
                    levels.add(level);
                }
            }
        } catch (IllegalAccessException e) {
            throw new IllegalStateException(e);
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

    private static Field levels() {
        for (Field field : MinecraftServer.class.getDeclaredFields()) {
            if (field.getType() == WorldServer[].class) {
                field.setAccessible(true);
                return field;
            }
        }
        throw new NoSuchFieldError("levels");
    }

    private static Method listen() {
        for (Method method : NetworkSystem.class.getDeclaredMethods()) {
            if (Arrays.equals(method.getParameterTypes(), new Class<?>[] {InetAddress.class, int.class})) {
                method.setAccessible(true);
                return method;
            }
        }
        throw new NoSuchMethodError("listen");
    }
}
