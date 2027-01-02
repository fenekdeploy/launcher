package to.fenek.skins.mixin;

import to.fenek.skins.game.Across;
import to.fenek.skins.game.GlowLayer;
import to.fenek.skins.game.WavyCape;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.Model;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.feature.ModelFeatureRenderer;
import net.minecraft.client.renderer.rendertype.RenderType;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * The cape drawn waving ({@link WavyCape}), then again in its glow if it has one. 26.1 and 26.2
 * submit it with a crumbling overlay after it, 26.3 without: each release has one of the
 * two calls, so each hook is optional.
 *
 * <p>Gives way to a mod that draws capes itself: of two redirects of one call the game
 * keeps the mixin of higher priority, 1000 unless a mod says otherwise. Such a mod then draws
 * our cape its own way.
 */
@Mixin(value = CapeLayer.class, priority = 500)
abstract class CapeLayerMixin {
    private static final String SUBMIT = "submit(Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/SubmitNodeCollector;ILnet/minecraft/client/renderer/entity/state/AvatarRenderState;FF)V";
    private static final String DRAW = "Lnet/minecraft/client/renderer/SubmitNodeCollector;submitModel(Lnet/minecraft/client/model/Model;Ljava/lang/Object;Lcom/mojang/blaze3d/vertex/PoseStack;Lnet/minecraft/client/renderer/rendertype/RenderType;III";

    @Redirect(method = SUBMIT, at = @At(value = "INVOKE", target = DRAW + ")V"), require = 0)
    @SuppressWarnings({"unchecked", "rawtypes"})
    private void fenekskins$glow(SubmitNodeCollector collector, Model model, Object state, PoseStack pose,
            RenderType type, int light, int overlay, int outline) {
        if (!WavyCape.submit(collector, model, (AvatarRenderState) state, pose, type, light, overlay, outline)) {
            collector.submitModel(model, state, pose, type, light, overlay, outline);
        }
        GlowLayer.cape(collector, model, (AvatarRenderState) state, pose, outline);
    }

    @Redirect(method = SUBMIT, at = @At(value = "INVOKE",
            target = DRAW + "Lnet/minecraft/client/renderer/feature/ModelFeatureRenderer$CrumblingOverlay;)V"),
            require = 0)
    @SuppressWarnings({"unchecked", "rawtypes"})
    private void fenekskins$glowWithCrumbling(SubmitNodeCollector collector, Model model, Object state, PoseStack pose,
            RenderType type, int light, int overlay, int outline, ModelFeatureRenderer.CrumblingOverlay crumbling) {
        if (!WavyCape.submit(collector, model, (AvatarRenderState) state, pose, type, light, overlay, outline)) {
            Across.submitModel(collector, model, state, pose, type, light, overlay, outline, crumbling);
        }
        GlowLayer.cape(collector, model, (AvatarRenderState) state, pose, outline);
    }
}
