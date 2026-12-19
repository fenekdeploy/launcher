package to.fenek.skins.agent;

import to.fenek.skins.game.DecorLayer;
import to.fenek.skins.game.GlowLayer;
import to.fenek.skins.game.WavyCape;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.player.PlayerModel;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.client.renderer.feature.ModelFeatureRenderer;
import net.minecraft.client.renderer.rendertype.RenderType;
import net.minecraft.client.renderer.texture.TextureAtlasSprite;

/**
 * What glows in the dark in the game with no loader, 1.21.11, as 1.21.9's: the calls
 * that draw a living thing and a cape become hooks that draw it as always and then, for a
 * player, its cosmetics and its glow ({@link GuardAgent} swaps them; the loaders add {@link GlowLayer} instead).
 */
public final class GlowTargets {
    private GlowTargets() {}

    /** Never called, only read: in threes, the game's method, the call in it and the hook it becomes. */
    @SuppressWarnings({"rawtypes", "unchecked", "ConstantConditions"})
    static void targets(CapeLayer layer, LivingEntityRenderer renderer, SubmitNodeCollector collector) {
        layer.submit(null, null, 0, (AvatarRenderState) null, 0, 0);
        collector.submitModel(null, null, null, null, 0, 0, 0, (ModelFeatureRenderer.CrumblingOverlay) null);
        cape(null, null, null, null, null, 0, 0, 0, null, null);
        renderer.submit((LivingEntityRenderState) null, null, null, null);
        collector.submitModel(null, null, null, null, 0, 0, 0, (TextureAtlasSprite) null, 0, null);
        body(null, null, null, null, null, 0, 0, 0, null, 0, null, null);
    }

    @SuppressWarnings({"rawtypes", "unchecked"})
    public static void cape(SubmitNodeCollector collector, Model model, Object state, PoseStack pose, RenderType type,
            int light, int overlay, int outline, ModelFeatureRenderer.CrumblingOverlay crumbling, CapeLayer layer) {
        if (!(state instanceof AvatarRenderState)
                || !WavyCape.submit(collector, model, (AvatarRenderState) state, pose, type, light, overlay, outline)) {
            collector.submitModel(model, state, pose, type, light, overlay, outline, crumbling);
        }
        if (state instanceof AvatarRenderState) {
            GlowLayer.cape(collector, model, (AvatarRenderState) state, pose, outline);
        }
    }

    @SuppressWarnings({"rawtypes", "unchecked"})
    public static void body(SubmitNodeCollector collector, Model model, Object state, PoseStack pose, RenderType type,
            int light, int overlay, int color, TextureAtlasSprite sprite, int outline,
            ModelFeatureRenderer.CrumblingOverlay crumbling, LivingEntityRenderer renderer) {
        collector.submitModel(model, state, pose, type, light, overlay, color, sprite, outline, crumbling);
        if (state instanceof AvatarRenderState) {
            if (model instanceof PlayerModel) {
                DecorLayer.submit(pose, collector, light, (AvatarRenderState) state, (PlayerModel) model);
            }
            GlowLayer.body(collector, model, (AvatarRenderState) state, pose);
        }
    }
}
