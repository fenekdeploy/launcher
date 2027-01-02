package to.fenek.skins.game;

import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.model.geom.ModelPart;
import to.fenek.skins.core.CapeWave;

/**
 * A cape that waves for Minecraft 1.15 to 1.20.1: the game's cape box drawn as
 * {@link CapeWave}'s strips into the cape's own buffer, vertex by vertex as {@link DecorLayer}
 * draws, from where the player model puts its own cape. A model without that part, or one
 * that hides it (a spectator's), draws its cape itself.
 */
final class WavyCape {
    private WavyCape() {}

    /** The model's own cape part, found once. */
    private static Field part;
    private static boolean broken;
    private static final float[] BENDS = new float[CapeWave.ROWS];
    /** The part hidden while the game draws its own cape, which is drawn already. */
    private static ModelPart hidden;

    /** Draws the cape as it bends now; {@link #again} draws the same bends once more. */
    static void render(PlayerModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            float walk, float ticks) {
        CapeWave.bends(walk, 0f, ticks, BENDS);
        again(model, pose, buffer, light, overlay);
    }

    static void again(PlayerModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay) {
        float[] m = where(model, pose);
        if (m == null) {
            model.renderCloak(pose, buffer, light, overlay);
            return;
        }
        CapeWave.faces(BENDS, new CapeWave.Faces() {
            @Override
            public void face(float[] xyz, float[] uv, float[] normal) {
                float nx = m[0] * normal[0] + m[1] * normal[1] + m[2] * normal[2];
                float ny = m[4] * normal[0] + m[5] * normal[1] + m[6] * normal[2];
                float nz = m[8] * normal[0] + m[9] * normal[1] + m[10] * normal[2];
                float length = (float) Math.sqrt(nx * nx + ny * ny + nz * nz);
                if (length > 0f) {
                    nx /= length;
                    ny /= length;
                    nz /= length;
                }
                for (int k = 0; k < 4; k++) {
                    float x = xyz[k * 3];
                    float y = xyz[k * 3 + 1];
                    float z = xyz[k * 3 + 2];
                    buffer.vertex(m[0] * x + m[1] * y + m[2] * z + m[3], m[4] * x + m[5] * y + m[6] * z + m[7],
                            m[8] * x + m[9] * y + m[10] * z + m[11], 1f, 1f, 1f, 1f, uv[k * 2], uv[k * 2 + 1],
                            overlay, light, nx, ny, nz);
                }
            }
        });
    }

    /** Where the cape hangs this frame, in pixels, as a matrix by rows; null where it can't wave. */
    private static float[] where(PlayerModel<?> model, PoseStack pose) {
        if (!waves(model)) {
            return null;
        }
        pose.pushPose();
        try {
            cape(model).translateAndRotate(pose);
            pose.scale(1f / 16f, 1f / 16f, 1f / 16f);
            return DecorLayer.rows(pose.last());
        } catch (ReflectiveOperationException | RuntimeException e) {
            broken = true;
            return null;
        } finally {
            pose.popPose();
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
    static void instead(PlayerModel<?> model, PoseStack pose, VertexConsumer buffer, int light, int overlay,
            float walk, float ticks) {
        show();
        if (waves(model)) {
            render(model, pose, buffer, light, overlay, walk, ticks);
            // None when the drawing just failed: then the cape is the game's own again.
            hidden = cape(model);
            if (hidden != null) {
                hidden.visible = false;
            }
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
