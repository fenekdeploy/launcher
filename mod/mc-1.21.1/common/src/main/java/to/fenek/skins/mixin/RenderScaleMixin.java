package to.fenek.skins.mixin;

import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.GameRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;
import to.fenek.skins.game.RenderScale;

/** The world drawn into a smaller picture, the interface at full size (render scale). */
@Mixin(GameRenderer.class)
public abstract class RenderScaleMixin {
    @Inject(method = "renderLevel", at = @At("HEAD"), require = 0)
    private void fenekskins$scaleBegin(CallbackInfo info) {
        RenderScale.begin(((MainTargetAccess) Minecraft.getInstance())::fenekskins$setMainRenderTarget);
    }

    @Inject(method = "renderLevel", at = @At("RETURN"), require = 0)
    private void fenekskins$scaleEnd(CallbackInfo info) {
        RenderScale.end(((MainTargetAccess) Minecraft.getInstance())::fenekskins$setMainRenderTarget);
    }
}
