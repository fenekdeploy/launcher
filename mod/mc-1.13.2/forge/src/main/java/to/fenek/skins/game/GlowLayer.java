package to.fenek.skins.game;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.Collections;
import java.util.List;
import java.util.Set;
import java.util.WeakHashMap;
import net.minecraft.client.Minecraft;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.client.renderer.GlStateManager;
import net.minecraft.client.renderer.OpenGlHelper;
import net.minecraft.client.renderer.entity.RenderPlayer;
import net.minecraft.client.renderer.entity.layers.LayerRenderer;
import net.minecraft.client.renderer.entity.model.ModelPlayer;
import net.minecraft.util.ResourceLocation;
import org.lwjgl.opengl.GL11;
import to.fenek.skins.core.Looks;

/**
 * What glows in the dark for Forge 1.13.2, in MCP names, as 1.14's (which draws
 * with GL's own state too): the player drawn again over itself in its skin's glow, at full
 * light, with the level of each pixel as its alpha. The coremod adds it to each player
 * renderer and has the cape layer draw the cape through {@link #cape}; the agent's hooks do
 * the same through {@link #addTo} and {@link #cape}.
 */
public final class GlowLayer implements LayerRenderer<AbstractClientPlayer> {
    private static final int GREATER = 516;
    private static final float DEFAULT_ALPHA = 0.1F;

    /** The renderers the agent gave the layer. Render thread only. */
    private static final Set<RenderPlayer> GIVEN = Collections.newSetFromMap(new WeakHashMap<RenderPlayer, Boolean>());

    private final RenderPlayer renderer;

    public GlowLayer(RenderPlayer renderer) {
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
    public void render(AbstractClientPlayer player, float limbSwing, float limbSwingAmount, float partialTick,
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
                lit(glow);
                try {
                    renderer.getMainModel().render(player, limbSwing, limbSwingAmount, ageInTicks, netHeadYaw, headPitch,
                            scale);
                    drawn = true;
                } finally {
                    unlit(player);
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
                lit(glow);
                try {
                    WavyCape.again(model, scale);
                } finally {
                    unlit(player);
                }
            });
        }
    }

    static void lit(ResourceLocation glow) {
        Minecraft.getInstance().getTextureManager().bindTexture(glow);
        GlStateManager.enableBlend();
        GlStateManager.blendFunc(GlStateManager.SourceFactor.SRC_ALPHA, GlStateManager.DestFactor.ONE_MINUS_SRC_ALPHA);
        // Level 1 is an alpha of 17 in 255: the game's own test would drop it.
        GlStateManager.alphaFunc(GREATER, 0.0F);
        GlStateManager.color4f(1.0F, 1.0F, 1.0F, 1.0F);
        OpenGlHelper.glMultiTexCoord2f(OpenGlHelper.GL_TEXTURE1, 240.0F, 240.0F);
    }

    static void unlit(AbstractClientPlayer player) {
        int light = player.getBrightnessForRender();
        OpenGlHelper.glMultiTexCoord2f(OpenGlHelper.GL_TEXTURE1, light % 65536, light / 65536);
        GlStateManager.alphaFunc(GREATER, DEFAULT_ALPHA);
        GlStateManager.disableBlend();
    }
}
