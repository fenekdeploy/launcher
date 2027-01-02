package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.entity.state.PlayerRenderState;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.ResourceLocation;
import to.fenek.skins.core.Looks;

/**
 * What glows in the dark for Minecraft 1.21.2 to 1.21.4, as 1.21.5's: the player
 * drawn again over itself in its skin's glow, at full light, into the frame's buffers as
 * the game's layers draw.
 */
public final class GlowLayer extends RenderLayer<PlayerRenderState, PlayerModel> {
    public GlowLayer(RenderLayerParent<PlayerRenderState, PlayerModel> parent) {
        super(parent);
    }

    @Override
    public void render(PoseStack pose, MultiBufferSource buffers, int light, PlayerRenderState state, float yRot,
            float xRot) {
        body(getParentModel(), state, pose, buffers);
    }

    /** The player just drawn, again in its skin's glow if it has one. */
    public static void body(Model model, PlayerRenderState state, PoseStack pose, MultiBufferSource buffers) {
        if (state.isInvisible || state.skin == null) {
            return;
        }
        draw(model, pose, buffers, FenekSkins.glow(state.skin.texture()));
    }

    /** The cape just drawn by its layer, again in its glow if it has one, waving as it does. */
    public static void cape(Model model, PlayerRenderState state, PoseStack pose, MultiBufferSource buffers) {
        if (state.skin == null || state.skin.capeTexture() == null) {
            return;
        }
        ResourceLocation glow = FenekSkins.glow(state.skin.capeTexture());
        if (glow == null || !Looks.on(Looks.Part.GLOW)) {
            return;
        }
        if (!WavyCape.render(model, state, pose, buffers.getBuffer(RenderType.entityTranslucent(glow)),
                FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY)) {
            draw(model, pose, buffers, glow);
        }
    }

    private static void draw(Model model, PoseStack pose, MultiBufferSource buffers, ResourceLocation glow) {
        if (glow != null) {
            draw(Looks.Part.GLOW, pose, () -> model.renderToBuffer(pose,
                    buffers.getBuffer(RenderType.entityTranslucent(glow)), FenekSkins.FULL_LIGHT,
                    OverlayTexture.NO_OVERLAY));
        }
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
