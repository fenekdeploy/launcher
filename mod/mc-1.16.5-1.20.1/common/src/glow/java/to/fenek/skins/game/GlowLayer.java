package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.ResourceLocation;
import to.fenek.skins.core.Looks;

/**
 * What glows in the dark for Minecraft 1.15 to 1.20.1, as 1.21.1's: the player drawn
 * again over itself in its skin's glow, at full light. The model's draw is the same call all
 * through 1.15 to 1.20.1 (its parts' fields are not: 1.17 named them anew). 1.14 draws
 * another way (mc-1.14.4-1.15.2/common/src/glow).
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
     * The player just drawn, again in its skin's glow if it has one, then its cosmetics
     * in the player's light. The agents of 1.15 to 1.20.6 share one call to it.
     */
    public static void body(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers, int light) {
        if (player.isInvisible()) {
            return;
        }
        draw(Looks.Part.GLOW, pose, () -> {
            VertexConsumer buffer = buffer(buffers, player.getSkinTextureLocation());
            if (buffer != null) {
                model.renderToBuffer(pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY, 1, 1, 1, 1);
            }
        });
        DecorLayer.render(model, player, pose, buffers, light);
    }

    /** The cape itself, waving: what the agents' cape hook calls before its glow. */
    public static void cloak(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            VertexConsumer buffer, int light, int overlay, float walk, float ticks) {
        if (!draw(Looks.Part.CAPE, pose, () -> WavyCape.render(model, pose, buffer, light, overlay, walk, ticks))) {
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
            VertexConsumer buffer = buffer(buffers, player.getCloakTextureLocation());
            if (buffer != null) {
                WavyCape.again(model, pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY);
            }
        });
    }

    /** Before the cape layer draws the cape: it is drawn waving, and the game's own hidden. */
    public static void before(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers, int light, float walk, float ticks) {
        draw(Looks.Part.CAPE, pose, () -> WavyCape.instead(model, pose,
                buffers.getBuffer(RenderType.entitySolid(player.getCloakTextureLocation())), light,
                OverlayTexture.NO_OVERLAY, walk, ticks));
    }

    /** After it: the cape's glow, still in its place. */
    public static void after(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers) {
        WavyCape.show();
        cape(model, player, pose, buffers);
    }

    /** What the draw of the cape becomes with no Mixin: its own arguments, then its layer's. */
    public static void cape(PlayerModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            CapeLayer layer, PoseStack at, MultiBufferSource buffers, int lit, AbstractClientPlayer player,
            float limbSwing, float limbSwingAmount, float partialTick, float ageInTicks, float netHeadYaw,
            float headPitch) {
        cloak(model, player, pose, buffer, light, overlay, limbSwingAmount, ageInTicks);
        cape(model, player, pose, buffers);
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
