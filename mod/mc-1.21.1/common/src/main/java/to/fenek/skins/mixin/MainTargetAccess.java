package to.fenek.skins.mixin;

import com.mojang.blaze3d.pipeline.RenderTarget;
import net.minecraft.client.Minecraft;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Mutable;
import org.spongepowered.asm.mixin.gen.Accessor;

/** The game's main picture, swapped for a smaller one while the world draws (render scale). */
@Mixin(Minecraft.class)
public interface MainTargetAccess {
    @Mutable
    @Accessor("mainRenderTarget")
    void fenekskins$setMainRenderTarget(RenderTarget target);
}
