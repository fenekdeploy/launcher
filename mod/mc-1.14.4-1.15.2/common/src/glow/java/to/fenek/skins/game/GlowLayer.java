package to.fenek.skins.game;

import com.mojang.blaze3d.platform.GLX;
import com.mojang.blaze3d.platform.GlStateManager;
import java.lang.reflect.Field;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.entity.LivingEntityRenderer;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.CapeLayer;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.entity.player.PlayerRenderer;
import net.minecraft.resources.ResourceLocation;

/**
 * What glows in the dark for Minecraft 1.14 to 1.14.4, which draw with GL's own
 * state and no pose stack: the player drawn again over itself in its skin's glow, at full
 * light, as the game's own glowing eyes are, with the level of each pixel as its alpha;
 * then the player's cosmetics ({@link DecorLayer}).
 */
public final class GlowLayer extends RenderLayer<AbstractClientPlayer, PlayerModel<AbstractClientPlayer>> {
    /** A cape's size in the game's units, as its layer draws it. */
    private static final float SCALE = 0.0625F;
    private static final int GREATER = 516;
    private static final float DEFAULT_ALPHA = 0.1F;

    private static volatile Field layers;

    public GlowLayer(RenderLayerParent<AbstractClientPlayer, PlayerModel<AbstractClientPlayer>> parent) {
        super(parent);
    }

    @Override
    public void render(AbstractClientPlayer player, float limbSwing, float limbSwingAmount, float partialTick,
            float ageInTicks, float netHeadYaw, float headPitch, float scale) {
        if (player.isInvisible()) {
            return;
        }
        ResourceLocation glow = FenekSkins.glow(player.getSkinTextureLocation());
        if (glow != null) {
            lit(glow);
            getParentModel().render(player, limbSwing, limbSwingAmount, ageInTicks, netHeadYaw, headPitch, scale);
            unlit(player);
        }
        // The cosmetics, on the parts as the model just stood.
        DecorLayer.render(getParentModel(), player, scale);
    }

    @Override
    public boolean colorsOnDamage() {
        return false;
    }

    /** The cape just drawn by its layer, again in its glow if it has one, still in its place. */
    public static void cape(PlayerModel<?> model, AbstractClientPlayer player, float scale) {
        ResourceLocation glow = FenekSkins.glow(player.getCloakTextureLocation());
        if (glow != null) {
            lit(glow);
            model.renderCloak(scale);
            unlit(player);
        }
    }

    /** The cape layer's draw, with its own arguments: what a jar with no Mixin calls after it. */
    public static void cape(CapeLayer layer, AbstractClientPlayer player, float limbSwing, float limbSwingAmount,
            float partialTick, float ageInTicks, float netHeadYaw, float headPitch, float scale) {
        cape(layer.getParentModel(), player, SCALE);
    }

    /**
     * Gives a player renderer this layer once, for the game with no loader, whose hooks
     * can't call the renderer's own way to add one: its list of layers is its one list.
     */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void addTo(LivingEntityRenderer<?, ?> renderer) {
        if (!(renderer instanceof PlayerRenderer)) {
            return;
        }
        try {
            Field field = layers;
            if (field == null) {
                for (Field each : LivingEntityRenderer.class.getDeclaredFields()) {
                    if (each.getType() == List.class) {
                        each.setAccessible(true);
                        field = each;
                    }
                }
                if (field == null) {
                    return;
                }
                layers = field;
            }
            List list = (List) field.get(renderer);
            for (Object layer : list) {
                if (layer instanceof GlowLayer) {
                    return;
                }
            }
            list.add(new GlowLayer((PlayerRenderer) renderer));
        } catch (ReflectiveOperationException | RuntimeException e) {
            // The game draws on without the glow.
        }
    }

    static void lit(ResourceLocation glow) {
        Minecraft.getInstance().getTextureManager().bind(glow);
        GlStateManager.enableBlend();
        GlStateManager.blendFunc(GlStateManager.SourceFactor.SRC_ALPHA, GlStateManager.DestFactor.ONE_MINUS_SRC_ALPHA);
        // Level 1 is an alpha of 17 in 255: the game's own test would drop it.
        GlStateManager.alphaFunc(GREATER, 0.0F);
        GlStateManager.color4f(1.0F, 1.0F, 1.0F, 1.0F);
        GLX.glMultiTexCoord2f(GLX.GL_TEXTURE1, 240.0F, 240.0F);
    }

    static void unlit(AbstractClientPlayer player) {
        int light = player.getLightColor();
        GLX.glMultiTexCoord2f(GLX.GL_TEXTURE1, light % 65536, light / 65536);
        GlStateManager.alphaFunc(GREATER, DEFAULT_ALPHA);
        GlStateManager.disableBlend();
    }
}
