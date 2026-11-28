package to.fenek.skins.game;

import to.fenek.skins.invite.Host;
import to.fenek.skins.invite.Invite;
import com.mojang.authlib.GameProfile;
import java.io.IOException;
import java.net.InetAddress;
import java.nio.file.Path;
import net.minecraft.server.MinecraftServer;
import net.minecraft.server.level.ServerLevel;
import net.minecraft.world.level.GameType;
import net.minecraft.world.level.storage.LevelResource;

/** The integrated server's side of the invite door for Minecraft 1.20.2 to 1.21.1. */
public final class InviteHost implements Host {
    /** With Mixin, which stops the game rather than leave a hook out. */
    public static final InviteHost MIXIN = new InviteHost(true);
    private final boolean mixin;
    private final String[] kinds;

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
        Path root = ((MinecraftServer) server).getWorldPath(LevelResource.ROOT).toAbsolutePath().normalize();
        Path name = root.getFileName();
        return name == null ? null : name.toString();
    }

    @Override
    public String name(Object server) {
        return ((MinecraftServer) server).getWorldData().getLevelName();
    }

    @Override
    public String host(Object server) {
        GameProfile profile = ((MinecraftServer) server).getSingleplayerProfile();
        return profile == null ? null : profile.getName();
    }

    @Override
    public boolean lanMode(Object server) {
        MinecraftServer game = (MinecraftServer) server;
        GameType forced = game.getForcedGameType();
        return forced != null && forced != game.getDefaultGameType();
    }

    @Override
    public void listen(Object server, InetAddress address, int port) throws IOException {
        ((MinecraftServer) server).getConnection().startTcpServerListener(address, port);
    }

    @Override
    public void save(Object server, Runnable done) {
        MinecraftServer game = (MinecraftServer) server;
        game.execute(() -> {
            game.getPlayerList().saveAll();
            game.saveAllChunks(true, true, false);
            done.run();
        });
    }

    @Override
    public void hold(Object server, boolean hold) {
        MinecraftServer game = (MinecraftServer) server;
        game.execute(() -> {
            for (ServerLevel level : game.getAllLevels()) {
                level.noSave = hold;
            }
        });
    }

    @Override
    public boolean hooked() {
        return mixin || kinds.length > 0 && Invite.hooked(kinds);
    }
}
