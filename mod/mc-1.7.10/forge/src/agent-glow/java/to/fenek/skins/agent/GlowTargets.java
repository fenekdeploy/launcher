package to.fenek.skins.agent;

import to.fenek.skins.game.GlowLayer;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.client.model.ModelBase;
import net.minecraft.client.model.ModelBiped;
import net.minecraft.client.renderer.entity.RenderPlayer;
import net.minecraft.client.renderer.entity.RendererLivingEntity;
import net.minecraft.entity.Entity;

/**
 * What glows in the dark in the game with no loader, 1.7.10, as its coremod does
 * ({@link GuardAgent} swaps these calls): the living renderer's draw of its model and the
 * player renderer's draw of the cape become hooks that draw as always and then the glow.
 * Both methods are the renderers' own, which only a class of their kind can name, so their
 * swaps are in the nested classes.
 */
public final class GlowTargets {
    private GlowTargets() {}

    public static void body(ModelBase model, Entity entity, float limbSwing, float limbSwingAmount,
            float ageInTicks, float netHeadYaw, float headPitch, float scale, Object renderer) {
        GlowLayer.body(model, entity, limbSwing, limbSwingAmount, ageInTicks, netHeadYaw, headPitch, scale);
    }

    public static void cape(ModelBiped model, float scale, Object renderer, AbstractClientPlayer player,
            float partialTick) {
        GlowLayer.moves(player, partialTick);
        GlowLayer.cape(model, scale, player);
    }

    /** Never made: names the living renderer's draw of its model. */
    abstract static class Living extends RendererLivingEntity {
        private Living() {
            super(null, 0);
        }

        /** Never called, only read: the game's method, the call in it and the hook it becomes. */
        @SuppressWarnings("ConstantConditions")
        void targets(ModelBase model) {
            super.renderModel(null, 0, 0, 0, 0, 0, 0);
            model.render(null, 0, 0, 0, 0, 0, 0);
            body(null, null, 0, 0, 0, 0, 0, 0, null);
        }
    }

    /** Never made: names the player renderer's draw of what a player wears. */
    abstract static class Player extends RenderPlayer {
        /** Never called, only read: the game's method, the call in it and the hook it becomes. */
        @SuppressWarnings("ConstantConditions")
        void targets(ModelBiped model) {
            super.renderEquippedItems((AbstractClientPlayer) null, 0);
            model.renderCloak(0);
            cape(null, 0, null, null, 0);
        }
    }
}
