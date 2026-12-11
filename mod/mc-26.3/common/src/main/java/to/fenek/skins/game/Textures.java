package to.fenek.skins.game;

import com.mojang.blaze3d.platform.NativeImage;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.texture.DynamicTexture;
import net.minecraft.resources.Identifier;

/** Gives the game a texture made here; 26.4 on have their own (mc-kept/26.4/common). */
final class Textures {
    private Textures() {}

    static void register(Identifier id, NativeImage image) {
        Minecraft.getInstance().getTextureManager().register(id, new DynamicTexture(id::toString, image));
    }

    static void release(Identifier id) {
        Minecraft.getInstance().getTextureManager().release(id);
    }
}
