package to.fenek.skins.game;

import to.fenek.skins.invite.Host;
import to.fenek.skins.invite.Invite;
import java.io.IOException;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.net.InetAddress;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.server.MinecraftServer;
import net.minecraft.util.IProgressUpdate;
import net.minecraft.world.WorldServer;

/**
 * The integrated server's side of the invite door for Minecraft 1.7.10 to 1.13.2,
 * which have no Mixin. One source for all of them: what each release names its own way is in
 * its {@code OldServer}.
 */
public final class InviteHost implements Host {
    public static final InviteHost HOST = new InviteHost();

    private InviteHost() {}

    @Override
    public boolean ready(Object server) {
        MinecraftServer game = (MinecraftServer) server;
        return game.isServerRunning() && game.serverIsInRunLoop();
    }

    @Override
    public String folder(Object server) {
        return ((MinecraftServer) server).getFolderName();
    }

    @Override
    public String name(Object server) {
        return ((MinecraftServer) server).getWorldName();
    }

    @Override
    public String host(Object server) {
        return ((MinecraftServer) server).getServerOwner();
    }

    @Override
    public boolean lanMode(Object server) {
        MinecraftServer game = (MinecraftServer) server;
        Object own = game.getGameType();
        Object players = OldServer.players(game);
        Field field = own == null || players == null ? null : forced(own.getClass());
        if (field == null) {
            // Not knowing the mode guests would get, the door stays shut.
            return true;
        }
        try {
            Object forced = field.get(players);
            return forced != null && forced != own;
        } catch (IllegalAccessException | RuntimeException e) {
            return true;
        }
    }

    /** The player list's one field of the game mode: what "Open to LAN" gives new players. */
    private static Field forced(Class<?> mode) {
        Field found = null;
        try {
            for (Field field : OldServer.PLAYERS.getDeclaredFields()) {
                if (field.getType() == mode && !Modifier.isStatic(field.getModifiers())) {
                    if (found != null) {
                        return null;
                    }
                    field.setAccessible(true);
                    found = field;
                }
            }
        } catch (RuntimeException e) {
            return null;
        }
        return found;
    }

    @Override
    public void listen(Object server, InetAddress address, int port) throws IOException {
        OldServer.listen((MinecraftServer) server, address, port);
    }

    @Override
    public void save(Object server, final Runnable done) {
        final MinecraftServer game = (MinecraftServer) server;
        OldServer.run(game, new Runnable() {
            @Override
            public void run() {
                OldServer.savePlayers(game);
                if (saveLevels(game)) {
                    written(done);
                }
            }
        });
    }

    /**
     * Runs {@code done} once every chunk is on the disk: these releases write them on a thread
     * of their own, and it is waited for on another one, so the world plays on.
     */
    private static void written(final Runnable done) {
        Thread wait = new Thread(new Runnable() {
            @Override
            public void run() {
                try {
                    OldServer.waitWritten();
                    done.run();
                } catch (InterruptedException e) {
                    // The launcher hears of no save.
                }
            }
        }, "Fenek Skins save");
        wait.setDaemon(true);
        wait.start();
    }

    /** Every level saved whole, even while its saving is held; false when one could not be. */
    private static boolean saveLevels(MinecraftServer game) {
        for (WorldServer level : OldServer.levels(game)) {
            boolean held = OldServer.held(level);
            OldServer.hold(level, false);
            try {
                level.saveAllChunks(true, (IProgressUpdate) null);
            } catch (Exception e) {
                // The world is locked by another game: the launcher hears of no save.
                return false;
            } finally {
                OldServer.hold(level, held);
            }
        }
        return true;
    }

    @Override
    public void hold(Object server, final boolean hold) {
        final MinecraftServer game = (MinecraftServer) server;
        // 1.7.10 and 1.8.9 save nothing on leaving a held world, so without the hook that
        // lets go of it then ({@link #stopping}) nothing is held.
        if (hold && !Invite.hooked(Invite.STOPPING)) {
            return;
        }
        OldServer.run(game, new Runnable() {
            @Override
            public void run() {
                holdLevels(game, hold);
            }
        });
    }

    private static void holdLevels(MinecraftServer game, boolean hold) {
        for (WorldServer level : OldServer.levels(game)) {
            OldServer.hold(level, hold);
        }
    }

    /** The world is being left, and its last save comes next: nothing is held any more. */
    static void stopping(Object server) {
        if (server instanceof MinecraftServer) {
            holdLevels((MinecraftServer) server, false);
        }
    }

    @Override
    public boolean hooked() {
        List<String> kinds = new ArrayList<>();
        kinds.add(Invite.AUTH);
        kinds.add(Invite.PUBLISHED);
        kinds.add(Invite.OP);
        kinds.add(Invite.STOPPING);
        if (OldServer.TICKED) {
            kinds.add(Invite.TICKED);
        }
        return Invite.hooked(kinds.toArray(new String[0]));
    }
}
