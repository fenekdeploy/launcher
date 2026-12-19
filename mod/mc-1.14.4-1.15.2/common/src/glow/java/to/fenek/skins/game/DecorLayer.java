package to.fenek.skins.game;

import com.mojang.blaze3d.platform.GlStateManager;
import com.mojang.blaze3d.vertex.BufferBuilder;
import com.mojang.blaze3d.vertex.DefaultVertexFormat;
import com.mojang.blaze3d.vertex.Tesselator;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.Items;
import to.fenek.skins.core.DecorModel;

/**
 * Cosmetics for Minecraft 1.14 to 1.14.4, which draw with GL's own state and no pose
 * stack: each item a player wears, hung on the model part it belongs to as that part stands
 * this frame (the part's own move and turn on GL's matrix), in the frame of its texture
 * showing now, and again at full light where its glow mask lights it. A helmet hides what
 * sits on the head, elytra what sits on the back. {@link GlowLayer} draws it.
 */
public final class DecorLayer {
    private DecorLayer() {}

    private static final int QUADS = 7;

    /** Draws the player's cosmetics on this model as it stands now, at the model's scale. */
    static void render(PlayerModel<?> model, AbstractClientPlayer player, float scale) {
        // A spectator shows only the head; the agents' body hook runs for them too.
        if (player.isSpectator()) {
            return;
        }
        List<WornDecor> worn = FenekSkins.decorOf(player.getGameProfile());
        if (worn.isEmpty()) {
            return;
        }
        ModelPart[] parts = {model.head, model.body, model.rightArm, model.leftArm};
        boolean helmet = !player.getItemBySlot(EquipmentSlot.HEAD).isEmpty();
        boolean elytra = player.getItemBySlot(EquipmentSlot.CHEST).getItem() == Items.ELYTRA;
        long now = System.currentTimeMillis();
        GlStateManager.disableCull();
        GlStateManager.enableBlend();
        GlStateManager.blendFunc(GlStateManager.SourceFactor.SRC_ALPHA, GlStateManager.DestFactor.ONE_MINUS_SRC_ALPHA);
        GlStateManager.color4f(1.0F, 1.0F, 1.0F, 1.0F);
        for (WornDecor one : worn) {
            if ((helmet && one.decor.onHead()) || (elytra && one.decor.onBack())) {
                continue;
            }
            List<float[]> faces = faces(one.model, now / 1000.0);
            ResourceLocation frame = one.frame(now);
            Minecraft.getInstance().getTextureManager().bind(frame);
            draw(parts, faces, scale);
            ResourceLocation glow = FenekSkins.glow(frame);
            if (glow != null) {
                GlowLayer.lit(glow);
                draw(parts, faces, scale);
                GlowLayer.unlit(player);
                GlStateManager.enableBlend();
            }
        }
        GlStateManager.disableBlend();
        GlStateManager.enableCull();
    }

    /** Every face of the item now: the part, four corners, four texture spots and a normal. */
    private static List<float[]> faces(DecorModel model, double seconds) {
        final List<float[]> out = new ArrayList<>();
        model.emit(seconds, null, new DecorModel.Faces() {
            @Override
            public void face(DecorModel.Part part, float[] xyz, float[] uv, float[] normal) {
                float[] face = new float[1 + 12 + 8 + 3];
                face[0] = part.ordinal();
                System.arraycopy(xyz, 0, face, 1, 12);
                System.arraycopy(uv, 0, face, 13, 8);
                System.arraycopy(normal, 0, face, 21, 3);
                out.add(face);
            }
        });
        return out;
    }

    /** The faces, each on its part: item space is pixels with y up, the part's y runs down. */
    private static void draw(ModelPart[] parts, List<float[]> faces, float scale) {
        for (int p = 0; p < parts.length; p++) {
            GlStateManager.pushMatrix();
            parts[p].translateTo(scale);
            Tesselator tesselator = Tesselator.getInstance();
            BufferBuilder buffer = tesselator.getBuilder();
            buffer.begin(QUADS, DefaultVertexFormat.POSITION_TEX_NORMAL);
            for (float[] f : faces) {
                if ((int) f[0] != p) {
                    continue;
                }
                for (int k = 0; k < 4; k++) {
                    buffer.vertex(f[1 + k * 3] * scale, -f[2 + k * 3] * scale, f[3 + k * 3] * scale)
                            .uv(f[13 + k * 2], f[14 + k * 2]).normal(f[21], -f[22], f[23]).endVertex();
                }
            }
            tesselator.end();
            GlStateManager.popMatrix();
        }
    }
}
