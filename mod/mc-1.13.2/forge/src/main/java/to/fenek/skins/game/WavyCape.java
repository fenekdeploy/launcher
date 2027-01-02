package to.fenek.skins.game;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import net.minecraft.client.renderer.GlStateManager;
import net.minecraft.client.renderer.entity.model.ModelPlayer;
import net.minecraft.client.renderer.entity.model.ModelRenderer;
import org.lwjgl.opengl.GL11;
import to.fenek.skins.core.CapeWave;
import to.fenek.skins.core.Looks;

/**
 * A cape that waves for Minecraft 1.13.2: the game's cape box drawn as
 * {@link CapeWave}'s strips straight to GL, as {@link DecorLayer} draws, from where the
 * player model puts its own cape. A model without that part, or one that hides it (a
 * spectator's), draws its cape itself.
 */
final class WavyCape {
    private WavyCape() {}

    /** The model's own cape part, found once. */
    private static Field part;
    private static boolean broken;
    /** How fast the player walks and its age, as the cape's layer was last told. */
    private static float walk;
    private static float ticks;
    private static final float[] BENDS = new float[CapeWave.ROWS];

    static void moves(float limbSwingAmount, float ageInTicks) {
        walk = limbSwingAmount;
        ticks = ageInTicks;
    }

    /** Draws the cape as it bends now; {@link #again} draws the same bends once more. */
    static void render(ModelPlayer model, float scale) {
        if (!Looks.draw(Looks.Part.CAPE, () -> {
            CapeWave.bends(walk, 0f, ticks, BENDS);
            again(model, scale);
        })) {
            model.renderCape(scale);
        }
    }

    static void again(ModelPlayer model, final float scale) {
        ModelRenderer cape = cape(model);
        if (cape == null || !cape.showModel) {
            model.renderCape(scale);
            return;
        }
        GlStateManager.pushMatrix();
        try {
            cape.postRender(scale);
            GL11.glBegin(GL11.GL_QUADS);
            try {
                CapeWave.faces(BENDS, new CapeWave.Faces() {
                    @Override
                    public void face(float[] xyz, float[] uv, float[] normal) {
                        GL11.glNormal3f(normal[0], normal[1], normal[2]);
                        for (int k = 0; k < 4; k++) {
                            GL11.glTexCoord2f(uv[k * 2], uv[k * 2 + 1]);
                            GL11.glVertex3f(xyz[k * 3] * scale, xyz[k * 3 + 1] * scale, xyz[k * 3 + 2] * scale);
                        }
                    }
                });
            } finally {
                GL11.glEnd();
            }
        } finally {
            GlStateManager.popMatrix();
        }
    }

    /** The sixth part a player's model adds to a body's: two sleeves, two legs, a jacket, the cape. */
    private static ModelRenderer cape(ModelPlayer model) {
        if (broken) {
            return null;
        }
        try {
            if (part == null) {
                int seen = 0;
                for (Field field : ModelPlayer.class.getDeclaredFields()) {
                    if (field.getType() == ModelRenderer.class && !Modifier.isStatic(field.getModifiers()) && ++seen == 6) {
                        field.setAccessible(true);
                        part = field;
                    }
                }
            }
            return (ModelRenderer) part.get(model);
        } catch (ReflectiveOperationException | RuntimeException e) {
            broken = true;
            return null;
        }
    }
}
