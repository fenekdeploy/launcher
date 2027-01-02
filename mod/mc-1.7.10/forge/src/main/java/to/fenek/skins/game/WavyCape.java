package to.fenek.skins.game;

import net.minecraft.client.model.ModelBiped;
import net.minecraft.client.model.ModelRenderer;
import org.lwjgl.opengl.GL11;
import to.fenek.skins.core.CapeWave;
import to.fenek.skins.core.Looks;

/**
 * A cape that waves for Minecraft 1.7.10: the game's cape box drawn as
 * {@link CapeWave}'s strips straight to GL, as {@link DecorLayer} draws, from where the
 * player model puts its own cape. A model without that part, or one that hides it (a
 * spectator's), draws its cape itself.
 */
final class WavyCape {
    private WavyCape() {}

    /** How fast the player walks and its age, as the cape's layer was last told. */
    private static float walk;
    private static float ticks;
    private static final float[] BENDS = new float[CapeWave.ROWS];

    static void moves(float limbSwingAmount, float ageInTicks) {
        walk = limbSwingAmount;
        ticks = ageInTicks;
    }

    /** Draws the cape as it bends now; {@link #again} draws the same bends once more. */
    static void render(ModelBiped model, float scale) {
        if (!Looks.draw(Looks.Part.CAPE, () -> {
            CapeWave.bends(walk, 0f, ticks, BENDS);
            again(model, scale);
        })) {
            model.renderCloak(scale);
        }
    }

    static void again(ModelBiped model, final float scale) {
        ModelRenderer cape = model.bipedCloak;
        if (cape == null || !cape.showModel) {
            model.renderCloak(scale);
            return;
        }
        GL11.glPushMatrix();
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
            GL11.glPopMatrix();
        }
    }
}
