package to.fenek.skins.game;

import com.mojang.blaze3d.platform.NativeImage;
import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.util.Map;
import java.util.Optional;
import java.util.concurrent.ConcurrentHashMap;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.texture.ExternalTextureProvider;
import net.minecraft.client.renderer.texture.TextureResources;
import net.minecraft.resources.Identifier;
import net.minecraft.server.packs.resources.Resource;

/**
 * Gives the game a texture made here. From 26.4-snapshot-8 a texture comes from a provider:
 * ours is an external one, whose GPU texture the game never closes, so it is closed here
 * when the texture is released (as the game's own skin downloader does).
 */
public final class Textures {
    private static final Map<Identifier, TextureResources> OWN = new ConcurrentHashMap<>();
    private static final Map<Identifier, Supplier<byte[]>> FILES = new ConcurrentHashMap<>();

    private Textures() {}

    /** Uploads the image and closes it: the game keeps only the GPU copy. */
    static void register(Identifier id, NativeImage image) {
        TextureResources resources;
        try (image) {
            resources = TextureResources.from2dImage(id::toString, image);
        }
        Minecraft.getInstance().getTextureManager().registerProvider(id, new ExternalTextureProvider(resources));
        TextureResources old = OWN.put(id, resources);
        if (old != null && old != resources) {
            old.close();
        }
    }

    static void release(Identifier id) {
        Minecraft.getInstance().getTextureManager().release(id);
        FILES.remove(id);
        TextureResources resources = OWN.remove(id);
        if (resources != null) {
            resources.close();
        }
    }

    /**
     * A skin as a file too: the game keeps no pixels of a texture from 26.4 on, so a mod that
     * shapes the player by the skin (3D Skin Layers) looks for its file, and without one takes
     * the skin of the player's Mojang account or none.
     */
    static void file(Identifier id, Supplier<byte[]> png) {
        FILES.put(id, png);
    }

    /** A skin of ours asked for as a file of the game, made when it is read. */
    public static Optional<Resource> resource(Identifier id) {
        Supplier<byte[]> png = FILES.get(id);
        if (png == null) {
            return Optional.empty();
        }
        return Optional.of(new Resource(Minecraft.getInstance().getVanillaPackResources().fullResources(), () -> {
            byte[] bytes = png.get();
            if (bytes == null) {
                throw new IOException("the skin cannot be read");
            }
            return new ByteArrayInputStream(bytes);
        }));
    }
}
