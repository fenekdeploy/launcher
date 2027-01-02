package to.fenek.skins.mixin;

import to.fenek.skins.game.GlowLayer;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * The cape drawn waving ({@link to.fenek.skins.game.WavyCape}), then again in its glow if it has one, in
 * the same place.
 *
 * <p>Gives way to a mod that draws capes itself: of two redirects of one call the game
 * keeps the mixin of higher priority, 1000 unless a mod says otherwise. Such a mod then draws
 * our cape its own way.
 */
@Mixin(value = CapeLayer.class, priority = 500)
abstract class CapeLayerMixin {
    @Redirect(method = "render(Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/MultiBufferSource;ILnet/minecraft/client/player/AbstractClientPlayer;FFFFFF)V",
            at = @At(value = "INVOKE", target = "Lnet/minecraft/client/model/PlayerModel;renderCloak(Lcom/mojang/blaze3d/vertex/PoseStack;Lcom/mojang/blaze3d/vertex/VertexConsumer;II)V"),
            require = 0)
    private void fenekskins$wave(PlayerModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            PoseStack at, MultiBufferSource buffers, int lit, AbstractClientPlayer player, float limbSwing,
            float limbSwingAmount, float partialTick, float ageInTicks, float netHeadYaw, float headPitch) {
        GlowLayer.cloak(model, player, pose, buffer, light, overlay, limbSwingAmount, ageInTicks);
        GlowLayer.cape(model, player, pose, buffers);
    }
}
