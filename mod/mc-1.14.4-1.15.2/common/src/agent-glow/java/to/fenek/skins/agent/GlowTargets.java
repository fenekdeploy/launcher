package to.fenek.skins.agent;

import to.fenek.skins.game.GlowLayer;
import net.minecraft.client.model.EntityModel;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.LivingEntity;

/**
 * What glows in the dark in the game with no loader, 1.14 to 1.14.4, which draw with
 * GL's own state ({@link GuardAgent} swaps these calls). The cape's draw becomes a hook that
 * draws it and then its glow. The model is drawn in a method of the renderer's own that a
 * hook can't name, so the first call of its public draw that sets the model up gives each
 * player renderer {@link GlowLayer} instead, which the loaders add when the game starts.
 */
public final class GlowTargets {
    private GlowTargets() {}

    /** Never called, only read: in threes, the game's method, the call in it and the hook it becomes. */
    @SuppressWarnings({"rawtypes", "unchecked", "ConstantConditions"})
    static void targets(CapeLayer layer, LivingEntityRenderer renderer, PlayerModel cape, EntityModel model) {
        layer.render((AbstractClientPlayer) null, 0, 0, 0, 0, 0, 0, 0);
        cape.renderCloak(0);
        cape(null, 0, null, null, 0, 0, 0, 0, 0, 0, 0);
        renderer.render((LivingEntity) null, 0, 0, 0, 0, 0);
        model.prepareMobModel(null, 0, 0, 0);
        prepare(null, null, 0, 0, 0, null);
    }

    public static void cape(PlayerModel<?> model, float scale, CapeLayer layer, AbstractClientPlayer player,
            float limbSwing, float limbSwingAmount, float partialTick, float ageInTicks, float netHeadYaw,
            float headPitch, float size) {
        GlowLayer.cape(model, scale, layer, player, limbSwing, limbSwingAmount, partialTick, ageInTicks, netHeadYaw,
                headPitch, size);
    }

    @SuppressWarnings({"rawtypes", "unchecked"})
    public static void prepare(EntityModel model, Entity entity, float limbSwing, float limbSwingAmount,
            float partialTick, LivingEntityRenderer<?, ?> renderer) {
        model.prepareMobModel(entity, limbSwing, limbSwingAmount, partialTick);
        GlowLayer.addTo(renderer);
    }
}
