package to.fenek.skins.mixin;

import to.fenek.skins.game.GlowLayer;
import to.fenek.skins.game.WavyCape;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.Model;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.feature.ModelFeatureRenderer;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.rendertype.RenderType;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * The cape drawn waving ({@link WavyCape}), then again in its glow if it has one.
 *
 * <p>Gives way to a mod that draws capes itself: of two redirects of one call the game
 * keeps the mixin of higher priority, 1000 unless a mod says otherwise. Such a mod then draws
 * our cape its own way.
 */
@Mixin(value = CapeLayer.class, priority = 500)
abstract class CapeLayerMixin {
    @Redirect(method = "submit(Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/SubmitNodeCollector;ILnet/minecraft/client/renderer/entity/state/AvatarRenderState;FF)V",
            at = @At(value = "INVOKE", target = "Lnet/minecraft/client/renderer/SubmitNodeCollector;submitModel(Lnet/minecraft/client/model/Model;Ljava/lang/Object;Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/rendertype/RenderType;IIILnet/minecraft/client/renderer/feature/ModelFeatureRenderer$CrumblingOverlay;)V"),
            require = 0)
    @SuppressWarnings({"unchecked", "rawtypes"})
    private void fenekskins$glow(SubmitNodeCollector collector, Model model, Object state, PoseStack pose,
            RenderType type, int light, int overlay, int outline, ModelFeatureRenderer.CrumblingOverlay crumbling) {
        if (!WavyCape.submit(collector, model, (AvatarRenderState) state, pose, type, light, overlay, outline)) {
            collector.submitModel(model, state, pose, type, light, overlay, outline, crumbling);
        }
        GlowLayer.cape(collector, model, (AvatarRenderState) state, pose, outline);
    }
}
