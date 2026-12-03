package to.fenek.skins.mixin;

import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.gen.Invoker;

/** A renderer's own way to add a layer, for the glow. */
@Mixin(LivingEntityRenderer.class)
public interface LayersAccess {
    @Invoker("addLayer")
    @SuppressWarnings("rawtypes")
    boolean fenekskins$addLayer(RenderLayer layer);
}
