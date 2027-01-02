package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.util.ArrayList;
import java.util.Collections;
import java.util.EnumSet;
import java.util.List;
import java.util.Map;
import java.util.WeakHashMap;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.core.Direction;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.Items;
import org.joml.Matrix3f;
import org.joml.Matrix4f;
import to.fenek.skins.core.DecorModel;
import to.fenek.skins.core.Looks;

/**
 * Cosmetics for Minecraft 1.20.2 to 1.21.1, as 26.x's (mc-26.3/screen): each item a
 * player wears, hung on the model part it belongs to as that part stands this frame, in the
 * frame of its texture showing now, and again at full light where its glow mask lights it.
 * A helmet hides what sits on the head, elytra what sits on the back, invisibility all of
 * it.
 *
 * <p>One jar serves releases whose vertex calls differ (1.21 renamed them), so the item is
 * drawn as the game's own model parts, whose drawing is the same in all of them, as
 * {@link WavyCape} does. Each face of the item is a cube of its own with only its north face,
 * made once with the face's texture spots (in texture units of {@link #UNITS}); every frame
 * the pose stretches and turns that square onto the face's corners as the item's animation
 * puts them. {@link GlowLayer#body} draws it, on every loader and agent.
 */
public final class DecorLayer {
    private DecorLayer() {}

    /** Texture units of the made cubes: a cube's spot is a whole number of them. */
    private static final float UNITS = 1 << 16;

    /** Each item's faces made into the game's parts, per model. */
    private static final Map<DecorModel, Made> MADE = new WeakHashMap<>();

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
        ModelPart[] parts = {model.head, model.body, model.rightArm, model.leftArm};
        boolean helmet = !player.getItemBySlot(EquipmentSlot.HEAD).isEmpty();
        boolean elytra = player.getItemBySlot(EquipmentSlot.CHEST).is(Items.ELYTRA);
        long now = System.currentTimeMillis();
        for (WornDecor one : worn) {
            if ((helmet && one.decor.onHead()) || (elytra && one.decor.onBack())) {
                continue;
            }
            Made made = MADE.computeIfAbsent(one.model, Made::new);
            List<float[]> faces = faces(one.model, now / 1000.0);
            if (faces.size() != made.cubes.size()) {
                continue;
            }
            ResourceLocation frame = one.frame(now);
            made.draw(parts, faces, pose, buffers.getBuffer(RenderType.entityTranslucent(frame)), light);
            ResourceLocation glow = FenekSkins.glow(frame);
            if (glow != null) {
                made.draw(parts, faces, pose, buffers.getBuffer(RenderType.entityTranslucent(glow)),
                        FenekSkins.FULL_LIGHT);
            }
        }
    }

    /** Every face of the item now: the part, four corners, four texture spots and a normal. */
    private static List<float[]> faces(DecorModel model, double seconds) {
        List<float[]> out = new ArrayList<>();
        model.emit(seconds, null, (part, xyz, uv, normal) -> {
            float[] face = new float[1 + 12 + 8 + 3];
            face[0] = part.ordinal();
            System.arraycopy(xyz, 0, face, 1, 12);
            System.arraycopy(uv, 0, face, 13, 8);
            System.arraycopy(normal, 0, face, 21, 3);
            out.add(face);
        });
        return out;
    }

    /** An item made into the game's parts: one cube with one square per face. */
    private static final class Made {
        final List<ModelPart> cubes = new ArrayList<>();
        /** Per face: the square's corners (x, y) in its cube for the face's corners 0, 1 and 3. */
        final List<float[]> corners = new ArrayList<>();
        final Matrix4f place = new Matrix4f();
        final Matrix3f turn = new Matrix3f();

        Made(DecorModel model) {
            for (float[] face : faces(model, 0)) {
                float umin = Float.MAX_VALUE;
                float umax = -Float.MAX_VALUE;
                float vmin = Float.MAX_VALUE;
                float vmax = -Float.MAX_VALUE;
                for (int k = 0; k < 4; k++) {
                    umin = Math.min(umin, face[13 + k * 2]);
                    umax = Math.max(umax, face[13 + k * 2]);
                    vmin = Math.min(vmin, face[14 + k * 2]);
                    vmax = Math.max(vmax, face[14 + k * 2]);
                }
                int u = Math.round(umin * UNITS);
                int v = Math.round(vmin * UNITS);
                // A spot of no width still needs a square to stretch: one unit, the same texel.
                int w = Math.max(Math.round(umax * UNITS) - u, 1);
                int h = Math.max(Math.round(vmax * UNITS) - v, 1);
                // The north square's texture runs with x and y: its spot (u, v) sits at (0, 0).
                // A face whose texture reads the other way round takes the mirrored square, or
                // its front would look inwards and shaders light it from behind (DecorModel).
                // A spot of no width or height has no corner past the others there, so the
                // square is laid along the face as drawn: corner 1 along x, corner 3 along y.
                boolean right = umax == umin || face[15] > face[13];
                boolean down = vmax == vmin || face[20] > face[14];
                boolean mirror = right == down;
                ModelPart.Cube cube = new ModelPart.Cube(u, v, 0f, 0f, 0f, w, h, 0f, 0f, 0f, 0f, mirror, UNITS, UNITS,
                        EnumSet.of(Direction.NORTH));
                cubes.add(new ModelPart(Collections.singletonList(cube), Collections.emptyMap()));
                float[] at = new float[6];
                for (int i = 0; i < 3; i++) {
                    boolean far = (i == 1) == right;
                    at[i * 2] = far == mirror ? 0f : w;
                    at[i * 2 + 1] = (i == 2) == down ? h : 0f;
                }
                corners.add(at);
            }
        }

        /**
         * The item on the player's parts as they stand now. Each square is stretched so its
         * corners land on the face's: corner 0 to 1 runs along x, corner 0 to 3 along y.
         */
        void draw(ModelPart[] on, List<float[]> faces, PoseStack pose, VertexConsumer buffer, int light) {
            for (int i = 0; i < faces.size(); i++) {
                float[] f = faces.get(i);
                float[] at = corners.get(i);
                float dx = at[2] - at[0];
                float dy = at[5] - at[1];
                if (dx == 0f || dy == 0f) {
                    continue;
                }
                // Item space is pixels, y up; the part's space is blocks, y down. The cube's
                // own drawing divides its corners by 16, so only the move is divided here.
                float ex0 = (f[4] - f[1]) / dx;
                float ex1 = (f[5] - f[2]) / dx;
                float ex2 = (f[6] - f[3]) / dx;
                float ey0 = (f[10] - f[1]) / dy;
                float ey1 = (f[11] - f[2]) / dy;
                float ey2 = (f[12] - f[3]) / dy;
                float t0 = f[1] - ex0 * at[0] - ey0 * at[1];
                float t1 = f[2] - ex1 * at[0] - ey1 * at[1];
                float t2 = f[3] - ex2 * at[0] - ey2 * at[1];
                place.set(ex0, -ex1, ex2, 0f, ey0, -ey1, ey2, 0f, f[21], -f[22], f[23], 0f, t0 / 16f, -t1 / 16f,
                        t2 / 16f, 1f);
                // The north square's normal is -z: it must come out as the face's own.
                turn.set(0f, 0f, 0f, 0f, 0f, 0f, -f[21], f[22], -f[23]);
                pose.pushPose();
                on[(int) f[0]].translateAndRotate(pose);
                pose.last().pose().mul(place);
                pose.last().normal().mul(turn);
                cubes.get(i).render(pose, buffer, light, OverlayTexture.NO_OVERLAY);
                pose.popPose();
            }
        }
    }
}
