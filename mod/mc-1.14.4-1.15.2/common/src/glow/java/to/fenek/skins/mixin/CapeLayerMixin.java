package to.fenek.skins.mixin;

import to.fenek.skins.game.GlowLayer;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** The cape drawn waving, then again in its glow if it has one, in the same place. */
@Mixin(CapeLayer.class)
abstract class CapeLayerMixin {
    @Inject(method = "render(Lnet/minecraft/client/player/AbstractClientPlayer;FFFFFFF)V",
            at = @At(value = "INVOKE", target = "Lnet/minecraft/client/model/PlayerModel;renderCloak(F)V"))
    private void fenekskins$wave(AbstractClientPlayer player, float limbSwing, float limbSwingAmount,
            float partialTick, float ageInTicks, float netHeadYaw, float headPitch, float scale, CallbackInfo ci) {
        GlowLayer.before(((CapeLayer) (Object) this).getParentModel(), limbSwingAmount, ageInTicks);
    }

    @Inject(method = "render(Lnet/minecraft/client/player/AbstractClientPlayer;FFFFFFF)V",
            at = @At(value = "INVOKE", target = "Lnet/minecraft/client/model/PlayerModel;renderCloak(F)V",
                    shift = At.Shift.AFTER))
    private void fenekskins$glow(AbstractClientPlayer player, float limbSwing, float limbSwingAmount,
            float partialTick, float ageInTicks, float netHeadYaw, float headPitch, float scale, CallbackInfo ci) {
        GlowLayer.after(((CapeLayer) (Object) this).getParentModel(), player);
    }
}
