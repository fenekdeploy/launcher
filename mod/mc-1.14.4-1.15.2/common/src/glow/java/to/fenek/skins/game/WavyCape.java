package to.fenek.skins.game;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import com.mojang.blaze3d.platform.GlStateManager;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.model.geom.ModelPart;
import org.lwjgl.opengl.GL11;
import to.fenek.skins.core.CapeWave;
import to.fenek.skins.core.Looks;

/**
 * A cape that waves for Minecraft 1.14 to 1.14.4: the game's cape box drawn as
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

    /** The part hidden while the game draws its own cape, which is drawn already. */
    private static ModelPart hidden;

    static void moves(float limbSwingAmount, float ageInTicks) {
        walk = limbSwingAmount;
        ticks = ageInTicks;
    }

    /** Draws the cape as it bends now; {@link #again} draws the same bends once more. */
    static void render(PlayerModel<?> model, float scale) {
        if (!Looks.draw(Looks.Part.CAPE, () -> {
            CapeWave.bends(walk, 0f, ticks, BENDS);
            again(model, scale);
        })) {
            model.renderCloak(scale);
        }
    }

    static void again(PlayerModel<?> model, final float scale) {
        ModelPart cape = cape(model);
        if (!waves(model)) {
            model.renderCloak(scale);
            return;
        }
        GlStateManager.pushMatrix();
        try {
            cape.translateTo(scale);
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

    /** Whether this model's cape can wave: it is there and shown. */
    private static boolean waves(PlayerModel<?> model) {
        ModelPart cape = cape(model);
        return cape != null && cape.visible;
    }

    /**
     * Draws the cape before the game does and hides the game's own until {@link #show}: a Mixin
     * that took the game's call away would stop the game where another mod's takes it too.
     */
    static void instead(PlayerModel<?> model, float scale) {
        show();
        if (Looks.on(Looks.Part.CAPE) && waves(model)) {
            render(model, scale);
            hidden = cape(model);
            hidden.visible = false;
        }
    }

    static void show() {
        if (hidden != null) {
            hidden.visible = true;
            hidden = null;
        }
    }

    /** The sixth part a player's model adds to a body's: two sleeves, two legs, a jacket, the cape. */
    private static ModelPart cape(PlayerModel<?> model) {
        if (broken) {
            return null;
        }
        try {
            if (part == null) {
                int seen = 0;
                for (Field field : PlayerModel.class.getDeclaredFields()) {
                    if (field.getType() == ModelPart.class && !Modifier.isStatic(field.getModifiers()) && ++seen == 6) {
                        field.setAccessible(true);
                        part = field;
                    }
                }
            }
            return (ModelPart) part.get(model);
        } catch (ReflectiveOperationException | RuntimeException e) {
            broken = true;
            return null;
        }
    }
}
