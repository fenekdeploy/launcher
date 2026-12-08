package to.fenek.skins.agent;

import to.fenek.skins.game.GlowLayer;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.world.entity.LivingEntity;

/**
 * What glows in the dark in the game with no loader, 1.21 and 1.21.1: the calls that
 * draw a living thing and a cape become hooks that draw it as always and then, for a
 * player, its glow ({@link GuardAgent} swaps them, the hooks given the drawing method's own
 * arguments; the loaders add {@link GlowLayer} instead). Before 1.21 the game draws a model
 * with a colour of four numbers, so those releases' are in agent-glow-before-1.21.
 */
public final class GlowTargets {
    private GlowTargets() {}

    /** Never called, only read: in threes, the game's method, the call in it and the hook it becomes. */
    @SuppressWarnings({"rawtypes", "unchecked", "ConstantConditions"})
    static void targets(CapeLayer layer, LivingEntityRenderer renderer, PlayerModel cape, EntityModel model) {
        layer.render(null, null, 0, (AbstractClientPlayer) null, 0, 0, 0, 0, 0, 0);
        cape.renderCloak(null, null, 0, 0);
        cape(null, null, null, 0, 0, null, null, null, 0, null, 0, 0, 0, 0, 0, 0);
        renderer.render((LivingEntity) null, 0, 0, null, null, 0);
        model.renderToBuffer(null, null, 0, 0, 0);
        body(null, null, null, 0, 0, 0, null, null, 0, 0, null, null, 0);
    }

    public static void cape(PlayerModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            CapeLayer layer, PoseStack at, MultiBufferSource buffers, int lit, AbstractClientPlayer player,
            float limbSwing, float limbSwingAmount, float partialTick, float ageInTicks, float netHeadYaw,
            float headPitch) {
        GlowLayer.cloak(model, player, pose, buffer, light, overlay, limbSwingAmount, ageInTicks);
        GlowLayer.cape(model, player, pose, buffers);
    }

    public static void body(EntityModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            int color, LivingEntityRenderer<?, ?> renderer, LivingEntity entity, float yaw, float partialTick,
            PoseStack at, MultiBufferSource buffers, int lit) {
        model.renderToBuffer(pose, buffer, light, overlay, color);
        if (entity instanceof AbstractClientPlayer && model instanceof PlayerModel) {
            GlowLayer.body((PlayerModel<?>) model, (AbstractClientPlayer) entity, pose, buffers, light);
        }
    }
}
