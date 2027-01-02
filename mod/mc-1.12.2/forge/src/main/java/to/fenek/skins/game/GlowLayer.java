package to.fenek.skins.game;

import java.lang.reflect.Field;
import java.nio.FloatBuffer;
import java.lang.reflect.Modifier;
import java.util.Collections;
import java.util.List;
import java.util.Set;
import java.util.WeakHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.client.model.ModelPlayer;
import net.minecraft.client.renderer.GlStateManager;
import net.minecraft.client.renderer.OpenGlHelper;
import net.minecraft.client.renderer.entity.RenderPlayer;
import net.minecraft.client.renderer.entity.layers.LayerRenderer;
import net.minecraft.util.ResourceLocation;
import org.lwjgl.BufferUtils;
import org.lwjgl.opengl.GL11;
import to.fenek.skins.core.Looks;

/**
 * What glows in the dark for Minecraft 1.8.9 to 1.12.2, in MCP names, as 1.14's
 * (GL's own state, no pose stack): the player drawn again over itself in its skin's glow, at
 * full light, with the level of each pixel as its alpha, then the player's cosmetics
 * ({@link DecorLayer}). Forge's entry point and the agent's
 * hook give each player renderer this layer ({@link #addTo}); the coremod and the agent send
 * the cape layer's draw of the cape through {@link #cape}.
 */
public final class GlowLayer implements LayerRenderer<AbstractClientPlayer> {
    private static final int GREATER = 516;
    private static final float DEFAULT_ALPHA = 0.1F;
    private static final int SRC_ALPHA = 770;
    private static final int ONE_MINUS_SRC_ALPHA = 771;
    /** The renderers that have the layer. Render thread only. */
    private static final Set<RenderPlayer> GIVEN = Collections.newSetFromMap(new WeakHashMap<RenderPlayer, Boolean>());

    private final RenderPlayer renderer;

    private GlowLayer(RenderPlayer renderer) {
        this.renderer = renderer;
    }

    /**
     * Gives a player renderer this layer, once; any other renderer is left as it is. The
     * renderer's own way to add one is not open to a hook without a loader, so the layer goes
     * into its list of layers, its one list (a renderer as an object: 1.8.9 names the living
     * renderer's class otherwise).
     */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void addTo(Object renderer) {
        if (!(renderer instanceof RenderPlayer) || !GIVEN.add((RenderPlayer) renderer)) {
            return;
        }
        try {
            for (Class<?> type = renderer.getClass(); type != null; type = type.getSuperclass()) {
                for (Field field : type.getDeclaredFields()) {
                    if (field.getType() == List.class && !Modifier.isStatic(field.getModifiers())) {
                        field.setAccessible(true);
                        ((List) field.get(renderer)).add(new GlowLayer((RenderPlayer) renderer));
                        return;
                    }
                }
            }
        } catch (ReflectiveOperationException | RuntimeException e) {
            // The game draws on without the glow.
        }
    }

    @Override
    public void doRenderLayer(AbstractClientPlayer player, float limbSwing, float limbSwingAmount, float partialTick,
            float ageInTicks, float netHeadYaw, float headPitch, float scale) {
        if (player.isInvisible()) {
            return;
        }
        ResourceLocation glow = FenekSkins.glow(player.getLocationSkin());
        if (glow != null) {
            Looks.draw(Looks.Part.GLOW, () -> {
                // Another mod's part of the model can fail halfway: its moves are taken back.
                int depth = GL11.glGetInteger(GL11.GL_MODELVIEW_STACK_DEPTH);
                boolean drawn = false;
                float[] light = lit(glow);
                try {
                    renderer.getMainModel().render(player, limbSwing, limbSwingAmount, ageInTicks, netHeadYaw, headPitch,
                            scale);
                    drawn = true;
                } finally {
                    unlit(light);
                    if (!drawn) {
                        for (int i = GL11.glGetInteger(GL11.GL_MODELVIEW_STACK_DEPTH); i > depth; i--) {
                            GlStateManager.popMatrix();
                        }
                    }
                }
            });
        }
        // The cosmetics, on the parts as the model just stood.
        DecorLayer.render(renderer.getMainModel(), player, scale);
    }

    @Override
    public boolean shouldCombineTextures() {
        return false;
    }

    /** Told as the cape's layer starts: how fast the player walks and its age, which the cape waves by. */
    public static void moves(float limbSwingAmount, float ageInTicks) {
        WavyCape.moves(limbSwingAmount, ageInTicks);
    }

    /** The cape layer's draw of the cape: the cape waving, then again in its glow if it has one. */
    public static void cape(ModelPlayer model, float scale, AbstractClientPlayer player) {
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
        GlStateManager.setActiveTexture(OpenGlHelper.lightmapTexUnit);
        GL11.glGetFloat(GL11.GL_CURRENT_TEXTURE_COORDS, coords);
        GlStateManager.setActiveTexture(OpenGlHelper.defaultTexUnit);
        float[] light = {coords.get(0), coords.get(1)};
        Minecraft.getMinecraft().getTextureManager().bindTexture(glow);
        GlStateManager.enableBlend();
        GlStateManager.blendFunc(SRC_ALPHA, ONE_MINUS_SRC_ALPHA);
        // Level 1 is an alpha of 17 in 255: the game's own test would drop it.
        GlStateManager.alphaFunc(GREATER, 0.0F);
        GlStateManager.color(1.0F, 1.0F, 1.0F, 1.0F);
        OpenGlHelper.setLightmapTextureCoords(OpenGlHelper.lightmapTexUnit, 240.0F, 240.0F);
        return light;
    }

    static void unlit(float[] light) {
        OpenGlHelper.setLightmapTextureCoords(OpenGlHelper.lightmapTexUnit, light[0], light[1]);
        GlStateManager.alphaFunc(GREATER, DEFAULT_ALPHA);
        GlStateManager.disableBlend();
    }
}
