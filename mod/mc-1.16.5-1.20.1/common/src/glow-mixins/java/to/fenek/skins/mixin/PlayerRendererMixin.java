package to.fenek.skins.mixin;

import to.fenek.skins.game.GlowLayer;
import net.minecraft.client.renderer.entity.player.PlayerRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Unique;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Every player renderer gets the layer that draws what glows in the dark. The jar
 * serves releases whose constructors take other arguments, and before 1.17 one constructor
 * calls the other, so the layer is added at the end of each, once. The star is every constructor:
 * without it Mixin takes the first alone, and before 1.17 the other makes the renderer of slim
 * arms, whose players then showed no glow and no cosmetics.
 */
@Mixin(PlayerRenderer.class)
abstract class PlayerRendererMixin {
    @Unique
    private boolean fenekskins$glowing;

    @Inject(method = "<init>*", at = @At("TAIL"))
    @SuppressWarnings({"unchecked", "rawtypes"})
    private void fenekskins$glow(CallbackInfo ci) {
        if (!fenekskins$glowing) {
            fenekskins$glowing = true;
            ((LayersAccess) (Object) this).fenekskins$addLayer(new GlowLayer((PlayerRenderer) (Object) this));
        }
    }
}
