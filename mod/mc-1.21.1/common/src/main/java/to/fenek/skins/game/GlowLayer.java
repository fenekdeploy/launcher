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
import to.fenek.skins.core.Looks;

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
        draw(Looks.Part.GLOW, pose, () -> {
            VertexConsumer buffer = buffer(buffers, player.getSkin().texture());
            if (buffer != null) {
                for (ModelPart part : new ModelPart[] {model.head, model.hat, model.body, model.rightArm,
                        model.leftArm, model.rightLeg, model.leftLeg, model.jacket, model.rightSleeve,
                        model.leftSleeve, model.rightPants, model.leftPants}) {
                    part.render(pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY);
                }
            }
        });
    }

    /** The cape itself, waving, or the game's own where that is off: what the cape hooks call before its glow. */
    public static void cloak(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            VertexConsumer buffer, int light, int overlay, float walk, float ticks) {
        if (!WavyCape.render(player, pose, buffer, light, overlay, walk, ticks)) {
            model.renderCloak(pose, buffer, light, overlay);
        }
    }

    /** The cape just drawn by its layer, again in its glow if it has one, waving as it does. */
    public static void cape(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers) {
        if (!Looks.on(Looks.Part.CAPE)) {
            return;
        }
        draw(Looks.Part.GLOW, pose, () -> {
            VertexConsumer buffer = buffer(buffers, player.getSkin().capeTexture());
            if (buffer != null) {
                WavyCape.again(player, pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY);
            }
        });
    }

    private static VertexConsumer buffer(MultiBufferSource buffers, ResourceLocation texture) {
        ResourceLocation glow = FenekSkins.glow(texture);
        return glow == null ? null : buffers.getBuffer(RenderType.entityTranslucent(glow));
    }

    /**
     * Draws one of our parts ({@link Looks}): false when it is off or failed, and a failed one
     * leaves the pose where it found it, which the game checks at the end of the frame.
     */
    static boolean draw(Looks.Part part, PoseStack pose, Looks.Draw draw) {
        PoseStack.Pose at = pose.last();
        if (Looks.draw(part, draw)) {
            return true;
        }
        for (int i = 0; i < 64 && pose.last() != at; i++) {
            pose.popPose();
        }
        return false;
    }
}
