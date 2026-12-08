package to.fenek.skins.mixin;

import to.fenek.skins.game.DecorLayer;
import to.fenek.skins.game.GlowLayer;
import net.minecraft.client.renderer.entity.EntityRendererProvider;
import net.minecraft.client.renderer.entity.player.AvatarRenderer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Every player renderer gets the layers that draw cosmetics and what glows in the
 * dark.
 */
@Mixin(AvatarRenderer.class)
abstract class AvatarRendererMixin {
    @Inject(method = "<init>", at = @At("TAIL"))
    @SuppressWarnings({"unchecked", "rawtypes"})
    private void fenekskins$glow(EntityRendererProvider.Context context, boolean slim, CallbackInfo ci) {
        ((LayersAccess) (Object) this).fenekskins$addLayer(new DecorLayer((AvatarRenderer) (Object) this));
        ((LayersAccess) (Object) this).fenekskins$addLayer(new GlowLayer((AvatarRenderer) (Object) this));
    }
}
