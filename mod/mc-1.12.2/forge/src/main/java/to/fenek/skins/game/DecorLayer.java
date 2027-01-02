package to.fenek.skins.game;

import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.entity.AbstractClientPlayer;
import net.minecraft.client.model.ModelBiped;
import net.minecraft.client.model.ModelRenderer;
import net.minecraft.client.renderer.GlStateManager;
import net.minecraft.item.Item;
import net.minecraft.item.ItemStack;
import net.minecraft.util.ResourceLocation;
import org.lwjgl.opengl.GL11;
import to.fenek.skins.core.DecorModel;
import to.fenek.skins.core.Looks;

/**
 * Cosmetics for Minecraft 1.8.9 to 1.12.2, in MCP names, as 1.14's (GL's own state,
 * no pose stack): each item a player wears, hung on the model part it belongs to as that
 * part stands this frame (the part's own move and turn on GL's matrix), in the frame of its
 * texture showing now, and again at full light where its glow mask lights it. A helmet hides
 * what sits on the head, elytra what sits on the back. {@link GlowLayer} draws it.
 *
 * <p>These sources are built against every release from 1.8.9 to 1.12.2, whose vertex
 * buffers are named otherwise in each, so the faces go to GL directly; the armour is read by
 * the item's number, the same in all of them.
 */
public final class DecorLayer {
    private DecorLayer() {}

    /** The elytra's item number, 1.9 on (1.8.9 has none). */
    private static final int ELYTRA = 443;

    /** Draws the player's cosmetics on this model as it stands now, at the model's scale. */
    static void render(ModelBiped model, AbstractClientPlayer player, float scale) {
        Looks.draw(Looks.Part.DECOR, () -> put(model, player, scale));
    }

    private static void put(ModelBiped model, AbstractClientPlayer player, float scale) {
        // A spectator shows only the head; the agents' body hook runs for them too.
        if (player.isSpectator()) {
            return;
        }
        List<WornDecor> worn = FenekSkins.decorOf(player.getGameProfile());
        if (worn.isEmpty()) {
            return;
        }
        ModelRenderer[] parts = {model.bipedHead, model.bipedBody, model.bipedRightArm, model.bipedLeftArm};
        boolean helmet = id(player.inventory.armorItemInSlot(3)) != 0;
        boolean elytra = id(player.inventory.armorItemInSlot(2)) == ELYTRA;
        long now = System.currentTimeMillis();
        GlStateManager.disableCull();
        GlStateManager.enableBlend();
        GlStateManager.blendFunc(GL11.GL_SRC_ALPHA, GL11.GL_ONE_MINUS_SRC_ALPHA);
        GlStateManager.color(1.0F, 1.0F, 1.0F, 1.0F);
        try {
            for (WornDecor one : worn) {
                if ((helmet && one.decor.onHead()) || (elytra && one.decor.onBack())) {
                    continue;
                }
                List<float[]> faces = faces(one.model, now / 1000.0);
                ResourceLocation frame = one.frame(now);
                Minecraft.getMinecraft().getTextureManager().bindTexture(frame);
                draw(parts, faces, scale);
                ResourceLocation glow = FenekSkins.glow(frame);
                if (glow != null) {
                    float[] light = GlowLayer.lit(glow);
                    try {
                        draw(parts, faces, scale);
                    } finally {
                        GlowLayer.unlit(light);
                    }
                    GlStateManager.enableBlend();
                }
            }
        } finally {
            GlStateManager.disableBlend();
            GlStateManager.enableCull();
        }
    }

    /** An armour piece's item number, 0 for none (null before 1.11, air since). */
    private static int id(ItemStack stack) {
        Item item = stack == null ? null : stack.getItem();
        return item == null ? 0 : Item.getIdFromItem(item);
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
    private static void draw(ModelRenderer[] parts, List<float[]> faces, float scale) {
        for (int p = 0; p < parts.length; p++) {
            GlStateManager.pushMatrix();
            try {
                parts[p].postRender(scale);
                GL11.glBegin(GL11.GL_QUADS);
                try {
                    for (float[] f : faces) {
                        if ((int) f[0] != p) {
                            continue;
                        }
                        GL11.glNormal3f(f[21], -f[22], f[23]);
                        for (int k = 0; k < 4; k++) {
                            GL11.glTexCoord2f(f[13 + k * 2], f[14 + k * 2]);
                            GL11.glVertex3f(f[1 + k * 3] * scale, -f[2 + k * 3] * scale, f[3 + k * 3] * scale);
                        }
                    }
                } finally {
                    GL11.glEnd();
                }
            } finally {
                GlStateManager.popMatrix();
            }
        }
    }
}
