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
        VertexConsumer buffer = buffer(buffers, player.getSkinTextureLocation());
        if (buffer != null) {
            model.renderToBuffer(pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY, 1, 1, 1, 1);
        }
        DecorLayer.render(model, player, pose, buffers, light);
    }

    /** The cape itself, as the game draws it: what the agents' cape hook calls before its glow. */
    public static void cloak(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            VertexConsumer buffer, int light, int overlay, float walk, float ticks) {
        model.renderCloak(pose, buffer, light, overlay);
    }

    /** The cape just drawn by its layer, again in its glow if it has one. */
    public static void cape(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers) {
        VertexConsumer buffer = buffer(buffers, player.getCloakTextureLocation());
        if (buffer != null) {
            model.renderCloak(pose, buffer, FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY);
        }
    }

    /** The cape layer's draw, with its own arguments: what a jar with no Mixin calls after it. */
    public static void cape(CapeLayer layer, PoseStack pose, MultiBufferSource buffers, int light,
            AbstractClientPlayer player, float limbSwing, float limbSwingAmount, float partialTick, float ageInTicks,
            float netHeadYaw, float headPitch) {
        cape(layer.getParentModel(), player, pose, buffers);
    }

    private static VertexConsumer buffer(MultiBufferSource buffers, ResourceLocation texture) {
        ResourceLocation glow = FenekSkins.glow(texture);
        return glow == null ? null : buffers.getBuffer(RenderType.entityTranslucent(glow));
    }
}
