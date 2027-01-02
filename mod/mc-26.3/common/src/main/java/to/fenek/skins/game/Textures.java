package to.fenek.skins.game;

import com.mojang.blaze3d.platform.NativeImage;
import java.util.Optional;
import java.util.function.Supplier;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.resources.Identifier;
import net.minecraft.server.packs.resources.Resource;

/** Gives the game a texture made here; 26.4 on have their own (mc-kept/26.4/common). */
public final class Textures {
    private Textures() {}

    static void register(Identifier id, NativeImage image) {
        Minecraft.getInstance().getTextureManager().register(id, new DynamicTexture(id::toString, image));
    }

    static void release(Identifier id) {
        Minecraft.getInstance().getTextureManager().release(id);
    }

    /** Not needed here: another mod reads a skin's pixels from the {@link DynamicTexture}. */
    static void file(Identifier id, Supplier<byte[]> png) {}

    /** A skin of ours asked for as a file of the game; never here. */
    public static Optional<Resource> resource(Identifier id) {
        return Optional.empty();
    }
}
