package to.fenek.skins.game;

import java.nio.FloatBuffer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.client.model.ModelBase;
import net.minecraft.client.model.ModelBiped;
import net.minecraft.client.renderer.OpenGlHelper;
import net.minecraft.entity.Entity;
import net.minecraft.util.ResourceLocation;
import org.lwjgl.BufferUtils;
import org.lwjgl.opengl.GL11;
import to.fenek.skins.core.Looks;

/**
 * What glows in the dark for Minecraft 1.7.10, which has no render layers: the
 * living renderer's draw of its model and the player renderer's draw of the cape become
 * these hooks (the coremod, or the agent's swaps), which draw as always and then, for a
 * player, again in the glow at full light, with the level of each pixel as its alpha.
 */
public final class GlowLayer {
    private static final float DEFAULT_ALPHA = 0.1F;

    private GlowLayer() {}

    /** The living renderer's draw of its model: as always, then a player's skin's glow. */
    public static void body(ModelBase model, Entity entity, float limbSwing, float limbSwingAmount, float ageInTicks,
            float netHeadYaw, float headPitch, float scale) {
        model.render(entity, limbSwing, limbSwingAmount, ageInTicks, netHeadYaw, headPitch, scale);
        if (!(entity instanceof AbstractClientPlayer) || entity.isInvisible()) {
            return;
        }
        ResourceLocation glow = FenekSkins.glow(((AbstractClientPlayer) entity).getLocationSkin());
        if (glow != null) {
            Looks.draw(Looks.Part.GLOW, () -> {
                // Another mod's part of the model can fail halfway: its moves are taken back.
                int depth = GL11.glGetInteger(GL11.GL_MODELVIEW_STACK_DEPTH);
                boolean drawn = false;
                float[] light = lit(glow);
                try {
                    model.render(entity, limbSwing, limbSwingAmount, ageInTicks, netHeadYaw, headPitch, scale);
                    drawn = true;
                } finally {
                    unlit(light);
                    if (!drawn) {
                        for (int i = GL11.glGetInteger(GL11.GL_MODELVIEW_STACK_DEPTH); i > depth; i--) {
                            GL11.glPopMatrix();
                        }
                    }
                }
            });
        }
        // The cosmetics, on the parts as the model just stood.
        if (model instanceof ModelBiped) {
            DecorLayer.render((ModelBiped) model, (AbstractClientPlayer) entity, scale);
        }
    }

    /** Told as the cape's layer starts: how fast the player walks and its age, which the cape waves by. */
    public static void moves(AbstractClientPlayer player, float partialTick) {
        float walk = player.prevLimbSwingAmount
                + (player.limbSwingAmount - player.prevLimbSwingAmount) * partialTick;
        WavyCape.moves(walk, player.ticksExisted + partialTick);
    }

    /** The player renderer's draw of the cape: the cape waving, then again in its glow if it has one. */
    public static void cape(ModelBiped model, float scale, AbstractClientPlayer player) {
        WavyCape.render(model, scale);
        ResourceLocation glow = FenekSkins.glow(player.getLocationCape());
        if (glow != null && Looks.on(Looks.Part.CAPE)) {
            Looks.draw(Looks.Part.GLOW, () -> {
                float[] light = lit(glow);
                try {
                    WavyCape.again(model, scale);
                } finally {
                    unlit(light);
                }
            });
        }
    }

    /** Binds the glow and draws at full light from here; the light it drew with before. */
    static float[] lit(ResourceLocation glow) {
        // The light it drew with: the lightmap's texture coordinates.
        FloatBuffer coords = BufferUtils.createFloatBuffer(16);
        OpenGlHelper.setActiveTexture(OpenGlHelper.lightmapTexUnit);
        GL11.glGetFloat(GL11.GL_CURRENT_TEXTURE_COORDS, coords);
        OpenGlHelper.setActiveTexture(OpenGlHelper.defaultTexUnit);
        float[] light = {coords.get(0), coords.get(1)};
        Minecraft.getMinecraft().getTextureManager().bindTexture(glow);
        GL11.glEnable(GL11.GL_BLEND);
        GL11.glBlendFunc(GL11.GL_SRC_ALPHA, GL11.GL_ONE_MINUS_SRC_ALPHA);
        // Level 1 is an alpha of 17 in 255: the game's own test would drop it.
        GL11.glAlphaFunc(GL11.GL_GREATER, 0.0F);
        GL11.glColor4f(1.0F, 1.0F, 1.0F, 1.0F);
        OpenGlHelper.setLightmapTextureCoords(OpenGlHelper.lightmapTexUnit, 240.0F, 240.0F);
        return light;
    }

    static void unlit(float[] light) {
        OpenGlHelper.setLightmapTextureCoords(OpenGlHelper.lightmapTexUnit, light[0], light[1]);
        GL11.glAlphaFunc(GL11.GL_GREATER, DEFAULT_ALPHA);
        GL11.glDisable(GL11.GL_BLEND);
    }
}
