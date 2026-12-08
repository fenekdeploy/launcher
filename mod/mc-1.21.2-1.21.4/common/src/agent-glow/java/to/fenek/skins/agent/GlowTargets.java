package to.fenek.skins.agent;

import to.fenek.skins.game.DecorLayer;
import to.fenek.skins.game.GlowLayer;
import to.fenek.skins.game.WavyCape;
import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.PlayerModel;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.state.LivingEntityRenderState;
import net.minecraft.client.renderer.entity.state.PlayerRenderState;

/**
 * What glows in the dark in the game with no loader, 1.21.2 to 1.21.4, as 1.21.5's:
 * the calls that draw a living thing and a cape become hooks that draw it as always and
 * then, for a player, its cosmetics and its glow ({@link GuardAgent} swaps them, the hooks given the drawing
 * method's own arguments; the loaders add {@link GlowLayer} instead).
 */
public final class GlowTargets {
    private GlowTargets() {}

    /** Never called, only read: in threes, the game's method, the call in it and the hook it becomes. */
    @SuppressWarnings({"rawtypes", "unchecked", "ConstantConditions"})
    static void targets(CapeLayer layer, LivingEntityRenderer renderer, HumanoidModel cape, EntityModel model) {
        layer.render(null, null, 0, (PlayerRenderState) null, 0, 0);
        cape.renderToBuffer(null, null, 0, 0);
        cape(null, null, null, 0, 0, null, null, null, 0, null, 0, 0);
        renderer.render((LivingEntityRenderState) null, null, null, 0);
        model.renderToBuffer(null, null, 0, 0, 0);
        body(null, null, null, 0, 0, 0, null, null, null, null, 0);
    }

    public static void cape(HumanoidModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            CapeLayer layer, PoseStack at, MultiBufferSource buffers, int lit, PlayerRenderState state, float yRot,
            float xRot) {
        if (!WavyCape.render(model, state, pose, buffer, light, overlay)) {
            model.renderToBuffer(pose, buffer, light, overlay);
        }
        GlowLayer.cape(model, state, pose, buffers);
    }

    public static void body(EntityModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            int color, LivingEntityRenderer<?, ?, ?> renderer, LivingEntityRenderState state, PoseStack at,
            MultiBufferSource buffers, int lit) {
        model.renderToBuffer(pose, buffer, light, overlay, color);
        if (state instanceof PlayerRenderState) {
            if (model instanceof PlayerModel) {
                DecorLayer.render(pose, buffers, light, (PlayerRenderState) state, (PlayerModel) model);
            }
            GlowLayer.body(model, (PlayerRenderState) state, pose, buffers);
        }
    }
}
