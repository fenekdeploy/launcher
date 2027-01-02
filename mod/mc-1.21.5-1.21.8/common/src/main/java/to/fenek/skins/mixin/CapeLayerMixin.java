package to.fenek.skins.mixin;

import to.fenek.skins.game.GlowLayer;
import to.fenek.skins.game.WavyCape;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.state.PlayerRenderState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * The cape drawn waving ({@link WavyCape}), then again in its glow if it has one, in
 * the same place.
 *
 * <p>Gives way to a mod that draws capes itself: of two redirects of one call the game
 * keeps the mixin of higher priority, 1000 unless a mod says otherwise. Such a mod then draws
 * our cape its own way.
 */
@Mixin(value = CapeLayer.class, priority = 500)
abstract class CapeLayerMixin {
    @Redirect(method = "render(Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/MultiBufferSource;ILnet/minecraft/client/renderer/entity/state/PlayerRenderState;FF)V",
            at = @At(value = "INVOKE", target = "Lnet/minecraft/client/model/HumanoidModel;renderToBuffer(Lcom/mojang/blaze3d/vertex/PoseStack;Lcom/mojang/blaze3d/vertex/VertexConsumer;II)V"),
            require = 0)
    private void fenekskins$wave(HumanoidModel<PlayerRenderState> cape, PoseStack pose, VertexConsumer buffer, int light,
            int overlay, PoseStack at, MultiBufferSource buffers, int lit, PlayerRenderState state, float yRot,
            float xRot) {
        if (!WavyCape.render(cape, state, pose, buffer, light, overlay)) {
            cape.renderToBuffer(pose, buffer, light, overlay);
        }
        GlowLayer.cape(cape, state, pose, buffers);
    }
}
