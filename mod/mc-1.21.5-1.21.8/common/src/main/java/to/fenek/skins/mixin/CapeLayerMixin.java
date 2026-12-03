package to.fenek.skins.mixin;

import to.fenek.skins.game.GlowLayer;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.state.PlayerRenderState;
import org.spongepowered.asm.mixin.Final;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** The cape drawn as always, then again in its glow if it has one, still in its place. */
@Mixin(CapeLayer.class)
abstract class CapeLayerMixin {
    @Shadow
    @Final
    private HumanoidModel<PlayerRenderState> model;

    @Inject(method = "render(Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/MultiBufferSource;ILnet/minecraft/client/renderer/entity/state/PlayerRenderState;FF)V",
            at = @At(value = "INVOKE", target = "Lnet/minecraft/client/model/HumanoidModel;renderToBuffer(Lcom/mojang/blaze3d/vertex/PoseStack;Lcom/mojang/blaze3d/vertex/VertexConsumer;II)V",
                    shift = At.Shift.AFTER))
    private void fenekskins$glow(PoseStack pose, MultiBufferSource buffers, int light, PlayerRenderState state,
            float yRot, float xRot, CallbackInfo ci) {
        GlowLayer.cape(model, state, pose, buffers);
    }
}
