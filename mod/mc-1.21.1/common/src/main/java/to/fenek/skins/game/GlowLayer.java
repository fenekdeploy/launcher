package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.ResourceLocation;

/**
 * What glows in the dark for Minecraft 1.20.2 to 1.21.1: the player drawn again over
 * itself in its skin's glow, at full light. The player's cosmetics are drawn here too,
 * so every loader and agent that adds this layer draws them. One jar serves releases whose model draws with
 * a different colour argument, so the model's parts are drawn one by one, a call all of
 * them share.
 */
public final class GlowLayer extends RenderLayer<AbstractClientPlayer, PlayerModel<AbstractClientPlayer>> {
    public GlowLayer(RenderLayerParent<AbstractClientPlayer, PlayerModel<AbstractClientPlayer>> parent) {
        super(parent);
    }

    @Override
    public void render(PoseStack pose, MultiBufferSource buffers, int light, AbstractClientPlayer player,
            float limbSwing, float limbSwingAmount, float partialTick, float ageInTicks, float netHeadYaw,
            float headPitch) {
        body(getParentModel(), player, pose, buffers, light);
    }

    /**
     * The player just drawn: its cosmetics ({@link DecorLayer}), then the player again in its
     * skin's glow if it has one.
     */
    public static void body(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers, int light) {
        if (player.isInvisible()) {
            return;
        }
        DecorLayer.render(model, player, pose, buffers, light);
        VertexConsumer buffer = buffer(buffers, player.getSkin().texture());
        if (buffer != null) {
            for (ModelPart part : new ModelPart[] {model.head, model.hat, model.body, model.rightArm, model.leftArm,
                    model.rightLeg, model.leftLeg, model.jacket, model.rightSleeve, model.leftSleeve, model.rightPants,
                    model.leftPants}) {
                part.render(pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY);
            }
        }
    }

    /** The cape itself, waving: what the agents' cape hook calls before its glow. */
    public static void cloak(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            VertexConsumer buffer, int light, int overlay, float walk, float ticks) {
        WavyCape.render(player, pose, buffer, light, overlay, walk, ticks);
    }

    /** The cape just drawn by its layer, again in its glow if it has one, waving as it does. */
    public static void cape(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers) {
        VertexConsumer buffer = buffer(buffers, player.getSkin().capeTexture());
        if (buffer != null) {
            WavyCape.again(player, pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY);
        }
    }

    private static VertexConsumer buffer(MultiBufferSource buffers, ResourceLocation texture) {
        ResourceLocation glow = FenekSkins.glow(texture);
        return glow == null ? null : buffers.getBuffer(RenderType.entityTranslucent(glow));
    }
}
