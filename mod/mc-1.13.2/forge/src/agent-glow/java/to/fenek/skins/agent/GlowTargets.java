package to.fenek.skins.agent;

import to.fenek.skins.game.GlowLayer;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.client.renderer.entity.RenderLivingBase;
import net.minecraft.client.renderer.entity.model.ModelPlayer;
import net.minecraft.client.renderer.entity.model.ModelBase;
import net.minecraft.client.renderer.entity.layers.LayerCape;
import net.minecraft.entity.EntityLivingBase;

/**
 * What glows in the dark in the game with no loader, 1.13.2, as 1.14's
 * ({@link GuardAgent} swaps these calls): the cape layer's draw of the cape becomes
 * {@link GlowLayer#cape}, and the call of the living renderer's draw that sets its model up
 * also gives a player renderer {@link GlowLayer}, which Forge's entry point adds instead.
 */
public final class GlowTargets {
    private GlowTargets() {}

    /** Never called, only read: in threes, the game's method, the call in it and the hook it becomes. */
    @SuppressWarnings({"rawtypes", "unchecked", "ConstantConditions"})
    static void targets(LayerCape layer, RenderLivingBase renderer, ModelPlayer cape, ModelBase model) {
        layer.render((AbstractClientPlayer) null, 0, 0, 0, 0, 0, 0, 0);
        cape.renderCape(0);
        cape(null, 0, null, null, 0, 0, 0, 0, 0, 0, 0);
        renderer.doRender((EntityLivingBase) null, 0, 0, 0, 0, 0);
        model.setLivingAnimations(null, 0, 0, 0);
        prepare(null, null, 0, 0, 0, null);
    }

    public static void cape(ModelPlayer model, float scale, LayerCape layer, AbstractClientPlayer player,
            float limbSwing, float limbSwingAmount, float partialTick, float ageInTicks, float netHeadYaw,
            float headPitch, float size) {
        GlowLayer.moves(limbSwingAmount, ageInTicks);
        GlowLayer.cape(model, scale, player);
    }

    public static void prepare(ModelBase model, EntityLivingBase entity, float limbSwing, float limbSwingAmount,
            float partialTick, Object renderer) {
        model.setLivingAnimations(entity, limbSwing, limbSwingAmount, partialTick);
        GlowLayer.addTo(renderer);
    }
}
