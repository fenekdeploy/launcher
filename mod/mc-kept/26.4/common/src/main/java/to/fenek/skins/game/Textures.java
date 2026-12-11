package to.fenek.skins.game;

import com.mojang.blaze3d.platform.NativeImage;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.texture.ExternalTextureProvider;
import net.minecraft.client.renderer.texture.TextureResources;
import net.minecraft.resources.Identifier;

/**
 * Gives the game a texture made here. From 26.4-snapshot-8 a texture comes from a provider:
 * ours is an external one, whose GPU texture the game never closes, so it is closed here
 * when the texture is released (as the game's own skin downloader does).
 */
final class Textures {
    private static final Map<Identifier, TextureResources> OWN = new ConcurrentHashMap<>();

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
        TextureResources resources = OWN.remove(id);
        if (resources != null) {
            resources.close();
        }
    }
}
