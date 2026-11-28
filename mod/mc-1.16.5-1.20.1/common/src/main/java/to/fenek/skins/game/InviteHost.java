package to.fenek.skins.game;

import to.fenek.skins.invite.Host;
import to.fenek.skins.invite.Invite;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.net.InetAddress;
import java.nio.file.Files;
import net.minecraft.client.Minecraft;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.nbt.CompoundTag;
import net.minecraft.nbt.NbtIo;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.server.players.PlayerList;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.storage.DimensionDataStorage;

/**
 * The integrated server's side of the invite door for Minecraft 1.14 to 1.20.1.
 * One jar serves several of these releases, and the game layer is built against each, so
 * this calls only what all of them have. The rest is found by type, never by name: the
 * world's folder from the overworld's data storage (its one file field, {@code <world>/data}),
 * the forced game mode from the one {@link GameType} field of {@code IntegratedServer}
 * (1.17 and later) or of {@code PlayerList} (before), and the world's name from its
 * {@code level.dat}.
 */
public final class InviteHost implements Host {
    /** With Mixin, which stops the game rather than leave a hook out. */
    public static final InviteHost MIXIN = new InviteHost(true);
    private static final long MAX_LEVEL_DAT = 1024 * 1024;

    private final boolean mixin;
    private final String[] kinds;
    /** The world folder and name of the last server asked about. */
    private volatile Object known;
    private volatile File knownFolder;
    private volatile String knownName;

    /** {@code kinds}: the hooks an agent must have rewritten in ({@link Invite#hook}) before the door opens. */
    public InviteHost(boolean mixin, String... kinds) {
        this.mixin = mixin;
        this.kinds = kinds.clone();
    }

    @Override
    public boolean ready(Object server) {
        MinecraftServer game = (MinecraftServer) server;
        return game.isRunning() && game.isReady();
    }

    @Override
    public String folder(Object server) {
        File folder = world((MinecraftServer) server);
        return folder == null ? null : folder.getName();
    }

    @Override
    public String name(Object server) {
        world((MinecraftServer) server);
        return knownName;
    }

    @Override
    public String host(Object server) {
        Minecraft client = Minecraft.getInstance();
        return client == null || client.getUser() == null ? null : client.getUser().getName();
    }

    @Override
    public boolean lanMode(Object server) {
        MinecraftServer game = (MinecraftServer) server;
        Field field = Fields.FORCED;
        if (field == null) {
            // Not knowing the mode guests would get, the door stays shut.
            return true;
        }
        try {
            Object holder = field.getDeclaringClass() == PlayerList.class ? game.getPlayerList() : game;
            Object forced = holder == null ? null : field.get(holder);
            return forced != null && forced != game.getDefaultGameType();
        } catch (IllegalAccessException | RuntimeException e) {
            return true;
        }
    }

    @Override
    public void listen(Object server, InetAddress address, int port) throws IOException {
        ((MinecraftServer) server).getConnection().startTcpServerListener(address, port);
    }

    @Override
    public void save(Object server, final Runnable done) {
        final MinecraftServer game = (MinecraftServer) server;
        game.execute(new Runnable() {
            @Override
            public void run() {
                game.getPlayerList().saveAll();
                game.saveAllChunks(true, true, false);
                done.run();
            }
        });
    }

    @Override
    public void hold(Object server, final boolean hold) {
        final MinecraftServer game = (MinecraftServer) server;
        game.execute(new Runnable() {
            @Override
            public void run() {
                try {
                    for (ServerLevel level : game.getAllLevels()) {
                        level.noSave = hold;
                    }
                } catch (LinkageError e) {
                    // A release whose level class has another name: nothing is held.
                }
            }
        });
    }

    @Override
    public boolean hooked() {
        return Fields.FORCED != null && Fields.DATA != null && (mixin || kinds.length > 0 && Invite.hooked(kinds));
    }

    /** The open world's folder: the one level whose data storage sits in a folder with a {@code level.dat}. */
    private File world(MinecraftServer game) {
        if (known == game) {
            return knownFolder;
        }
        Field field = Fields.DATA;
        if (field == null) {
            return null;
        }
        File found = null;
        try {
            for (ServerLevel level : game.getAllLevels()) {
                DimensionDataStorage storage = level.getChunkSource().getDataStorage();
                Object data = storage == null ? null : field.get(storage);
                File parent = data instanceof File ? ((File) data).getAbsoluteFile().getParentFile() : null;
                if (parent != null && new File(parent, "level.dat").isFile()) {
                    found = parent;
                    break;
                }
            }
        } catch (IllegalAccessException | RuntimeException | LinkageError e) {
            // LinkageError: Forge 1.14.2 and 1.14.3 keep the level classes in another package
            // than the 1.14.4 jar they share, so there no world is ever found and the door stays shut.
            return null;
        }
        if (found == null) {
            return null;
        }
        knownName = levelName(new File(found, "level.dat"));
        knownFolder = found;
        known = game;
        return found;
    }

    /** The world's name as {@code level.dat} has it, or empty. */
    static String levelName(File file) {
        if (!file.isFile() || file.length() > MAX_LEVEL_DAT) {
            return "";
        }
        try (InputStream in = Files.newInputStream(file.toPath())) {
            CompoundTag root = NbtIo.readCompressed(in);
            return root == null ? "" : root.getCompound("Data").getString("LevelName");
        } catch (IOException | RuntimeException e) {
            return "";
        }
    }

    /** The fields found by type, once: null where a release has none (the door then stays shut). */
    private static final class Fields {
        static final Field FORCED = forced();
        static final Field DATA = only(DimensionDataStorage.class, File.class);

        private static Field forced() {
            Field field = only(IntegratedServer.class, GameType.class);
            return field != null ? field : only(PlayerList.class, GameType.class);
        }

        /** The one instance field of this type declared in this class, made readable. */
        private static Field only(Class<?> owner, Class<?> type) {
            Field found = null;
            try {
                for (Field field : owner.getDeclaredFields()) {
                    if (field.getType() == type && !Modifier.isStatic(field.getModifiers())) {
                        if (found != null) {
                            return null;
                        }
                        found = field;
                    }
                }
                if (found != null) {
                    found.setAccessible(true);
                }
                return found;
            } catch (RuntimeException | LinkageError e) {
                return null;
            }
        }
    }
}
