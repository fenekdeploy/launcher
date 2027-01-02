package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.lang.reflect.Field;
import java.lang.reflect.Modifier;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.model.HumanoidModel;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.Items;
import to.fenek.skins.core.DecorModel;
import to.fenek.skins.core.Looks;

/**
 * Cosmetics for Minecraft 1.15 to 1.20.1, as 1.21.1's: each item a player wears,
 * hung on the model part it belongs to as that part stands this frame, in the frame of its
 * texture showing now, and again at full light where its glow mask lights it. A helmet hides
 * what sits on the head, elytra what sits on the back, invisibility all of it.
 *
 * <p>One Fabric jar serves 1.15.2 to 1.20.1, so this uses only what keeps its name all
 * through: the vertex call that takes a whole vertex, a part's own move and turn, and the
 * pose stack's scale. What changed in between is read by type instead of name: the model's
 * parts (1.17 named them anew; their order stayed head, hat, body, right arm, left arm) and
 * the pose's matrix (its own class until 1.19.3, JOML's since, which keep their numbers in
 * opposite orders). {@link GlowLayer#body} draws it, on every loader and agent.
 */
public final class DecorLayer {
    private DecorLayer() {}

    /** The model's head, body, right arm and left arm, found once. */
    private static Field[] parts;
    /** The pose's matrix field and the matrix's sixteen numbers, found once. */
    private static Field matrix;
    private static Field[] numbers;
    /** JOML keeps a matrix by columns, the game's own class by rows. */
    private static boolean byColumns;

    /** Draws the player's cosmetics, on this model as it stands now. */
    static void render(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers, int light) {
        GlowLayer.draw(Looks.Part.DECOR, pose, () -> put(model, player, pose, buffers, light));
    }

    private static void put(PlayerModel<?> model, AbstractClientPlayer player, PoseStack pose,
            MultiBufferSource buffers, int light) {
        // A spectator shows only the head; the agents' body hook runs for them too.
        if (player.isSpectator()) {
            return;
        }
        List<WornDecor> worn = FenekSkins.decorOf(player.getGameProfile());
        if (worn.isEmpty()) {
            return;
        }
        try {
            float[][] at = where(model, pose);
            boolean helmet = !player.getItemBySlot(EquipmentSlot.HEAD).isEmpty();
            boolean elytra = player.getItemBySlot(EquipmentSlot.CHEST).getItem() == Items.ELYTRA;
            long now = System.currentTimeMillis();
            for (WornDecor one : worn) {
                if ((helmet && one.decor.onHead()) || (elytra && one.decor.onBack())) {
                    continue;
                }
                List<float[]> faces = faces(one.model, now / 1000.0);
                ResourceLocation frame = one.frame(now);
                draw(buffers.getBuffer(RenderType.entityTranslucent(frame)), at, faces, light);
                ResourceLocation glow = FenekSkins.glow(frame);
                if (glow != null) {
                    draw(buffers.getBuffer(RenderType.entityTranslucent(glow)), at, faces, FenekSkins.FULL_LIGHT);
                }
            }
        } catch (ReflectiveOperationException e) {
            // A release this was not made for: no cosmetics, never a crash. Every error goes to
            // {@link GlowLayer#draw}, which also takes back the pose steps left behind.
            throw new IllegalStateException(e);
        }
    }

    /** Where each part stands this frame, in the item's units (pixels, y up), as a matrix by rows. */
    private static float[][] where(PlayerModel<?> model, PoseStack pose) throws ReflectiveOperationException {
        if (parts == null) {
            List<Field> found = new ArrayList<>();
            for (Field field : HumanoidModel.class.getDeclaredFields()) {
                if (field.getType() == ModelPart.class && !Modifier.isStatic(field.getModifiers())) {
                    field.setAccessible(true);
                    found.add(field);
                }
            }
            parts = new Field[] {found.get(0), found.get(2), found.get(3), found.get(4)};
        }
        float[][] out = new float[parts.length][];
        for (int i = 0; i < parts.length; i++) {
            pose.pushPose();
            ((ModelPart) parts[i].get(model)).translateAndRotate(pose);
            pose.scale(1f / 16f, -1f / 16f, 1f / 16f);
            out[i] = rows(pose.last());
            pose.popPose();
        }
        return out;
    }

    /** The pose's matrix as sixteen numbers by rows: x' = m[0]x + m[1]y + m[2]z + m[3]. */
    static float[] rows(Object last) throws ReflectiveOperationException {
        if (matrix == null) {
            for (Field field : last.getClass().getDeclaredFields()) {
                List<Field> floats = new ArrayList<>();
                for (Field number : field.getType().getDeclaredFields()) {
                    if (number.getType() == float.class && !Modifier.isStatic(number.getModifiers())) {
                        number.setAccessible(true);
                        floats.add(number);
                    }
                }
                if (floats.size() == 16 && !Modifier.isStatic(field.getModifiers())) {
                    field.setAccessible(true);
                    numbers = floats.toArray(new Field[0]);
                    byColumns = field.getType().getName().startsWith("org.joml.");
                    matrix = field;
                    break;
                }
            }
            if (matrix == null) {
                throw new NoSuchFieldException("matrix");
            }
        }
        Object m = matrix.get(last);
        float[] out = new float[16];
        for (int i = 0; i < 16; i++) {
            float value = numbers[i].getFloat(m);
            out[byColumns ? (i % 4) * 4 + i / 4 : i] = value;
        }
        return out;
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

    private static void draw(VertexConsumer buffer, float[][] at, List<float[]> faces, int light) {
        for (float[] f : faces) {
            float[] m = at[(int) f[0]];
            float nx = m[0] * f[21] + m[1] * f[22] + m[2] * f[23];
            float ny = m[4] * f[21] + m[5] * f[22] + m[6] * f[23];
            float nz = m[8] * f[21] + m[9] * f[22] + m[10] * f[23];
            float length = (float) Math.sqrt(nx * nx + ny * ny + nz * nz);
            if (length > 0f) {
                nx /= length;
                ny /= length;
                nz /= length;
            }
            for (int k = 0; k < 4; k++) {
                float x = f[1 + k * 3];
                float y = f[2 + k * 3];
                float z = f[3 + k * 3];
                buffer.vertex(m[0] * x + m[1] * y + m[2] * z + m[3], m[4] * x + m[5] * y + m[6] * z + m[7],
                        m[8] * x + m[9] * y + m[10] * z + m[11], 1f, 1f, 1f, 1f, f[13 + k * 2], f[14 + k * 2],
                        OverlayTexture.NO_OVERLAY, light, nx, ny, nz);
            }
        }
    }
}
