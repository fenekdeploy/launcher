package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.player.PlayerModel;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.rendertype.RenderTypes;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.Identifier;
import to.fenek.skins.core.Looks;

/**
 * What glows in the dark for Minecraft 26.x: the player drawn again over itself in
 * its skin's glow, at full light, so a glowing pixel shows about as bright as by day and
 * the rest not at all. 1.21.11 keeps its own copy (its models take one more argument).
 */
public final class GlowLayer extends RenderLayer<AvatarRenderState, PlayerModel> {
    public GlowLayer(RenderLayerParent<AvatarRenderState, PlayerModel> parent) {
        super(parent);
    }

    @Override
    public void submit(PoseStack pose, SubmitNodeCollector collector, int light, AvatarRenderState state,
            float yRot, float xRot) {
        if (state.isInvisible || state.skin == null) {
            return;
        }
        draw(collector, getParentModel(), state, pose, FenekSkins.glow(state.skin.body().texturePath()));
    }

    /**
     * The cape just drawn by its layer, again in its glow if it has one, waving as it does. An
     * outlined player's cape ({@code outline} not 0) is drawn stiff, as {@link WavyCape} leaves
     * it, so its glow stays stiff too.
     */
    public static void cape(SubmitNodeCollector collector, Model<? super AvatarRenderState> model,
            AvatarRenderState state, PoseStack pose, int outline) {
        if (state.skin == null || state.skin.cape() == null) {
            return;
        }
        Identifier glow = FenekSkins.glow(state.skin.cape().texturePath());
        if (glow == null || !Looks.on(Looks.Part.GLOW)) {
            return;
        }
        if (outline != 0
                || !WavyCape.submit(collector.order(1), model, state, pose, RenderTypes.entityTranslucent(glow),
                FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY, 0)) {
            draw(collector, model, state, pose, glow);
        }
    }

    private static void draw(SubmitNodeCollector collector, Model<? super AvatarRenderState> model,
            AvatarRenderState state, PoseStack pose, Identifier glow) {
        if (glow != null) {
            draw(Looks.Part.GLOW, pose, () -> Across.submitModel(collector.order(1), model, state, pose,
                    RenderTypes.entityTranslucent(glow), FenekSkins.FULL_LIGHT, OverlayTexture.NO_OVERLAY, 0));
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
