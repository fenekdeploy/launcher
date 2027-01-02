package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.util.Collections;
import java.util.EnumSet;
import java.util.List;
import java.util.Set;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.core.Direction;
import net.minecraft.world.entity.EquipmentSlot;
import to.fenek.skins.core.CapeWave;
import to.fenek.skins.core.Looks;

/**
 * A cape that waves (Minecraft 1.20.2 to 1.21.1, as mc-26.3/screen's): the game's cape drawn
 * as {@link CapeWave#ROWS} strips of one pixel row each, every strip turned a little from
 * the one above, with the game's own cape box and texture layout. The strips are a chain of
 * the game's own model parts, whose drawing is the same in every release this jar serves.
 * The cloak stands where the player model puts it (lower when crouching, further out over a
 * chestplate), as the game's own {@code setupAnim} does.
 */
public final class WavyCape {
    private WavyCape() {}

    /** The first strip; each holds the next as its child, one pixel lower. */
    private static final ModelPart CHAIN;
    private static final ModelPart[] ROWS = new ModelPart[CapeWave.ROWS];
    /** The bends of the cape drawn last, which its glow, drawn right after, takes again. */
    private static final float[] BENDS = new float[CapeWave.ROWS];

    static {
        Set<Direction> sides = EnumSet.of(Direction.DOWN, Direction.WEST, Direction.NORTH, Direction.EAST,
                Direction.SOUTH);
        ModelPart next = null;
        for (int row = CapeWave.ROWS - 1; row >= 0; row--) {
            List<ModelPart.Cube> cubes = row == CapeWave.ROWS - 1
                    // The hem, the last strip's lower face, from the texture's place for it.
                    ? List.of(strip(row, sides), strip(0, EnumSet.of(Direction.UP)))
                    : List.of(strip(row, sides));
            ModelPart part = new ModelPart(cubes,
                    next == null ? Collections.emptyMap() : Collections.singletonMap("next", next));
            if (next != null) {
                next.y = 1f;
            }
            ROWS[row] = part;
            next = part;
        }
        CHAIN = next;
    }

    /** The game's cape box (10 × 16 × 1 on a 64 × 32 texture) cut to one row. */
    private static ModelPart.Cube strip(int row, Set<Direction> faces) {
        return new ModelPart.Cube(0, row, -5f, 0f, -1f, 10f, 1f, 1f, 0f, 0f, 0f, false, 64f, 32f, faces);
    }

    /**
     * Draws the player's cape waving into {@code buffer}, where the game's {@code renderCloak}
     * would draw it ({@code pose} already turned as the cape layer turns it). False when it is
     * not drawn waving: then the caller draws the game's.
     */
    public static boolean render(AbstractClientPlayer player, PoseStack pose, VertexConsumer buffer, int light,
            int overlay, float walk, float ticks) {
        return GlowLayer.draw(Looks.Part.CAPE, pose, () -> {
            CapeWave.bends(walk, 0f, ticks, BENDS);
            again(player, pose, buffer, light, overlay);
        });
    }

    /** The cape drawn last drawn again with the same bends: its glow. */
    public static void again(AbstractClientPlayer player, PoseStack pose, VertexConsumer buffer, int light,
            int overlay) {
        boolean chest = !player.getItemBySlot(EquipmentSlot.CHEST).isEmpty();
        boolean crouch = player.isCrouching();
        CHAIN.x = 0f;
        CHAIN.y = chest ? (crouch ? 0.8f : -0.85f) : (crouch ? 1.85f : 0f);
        CHAIN.z = chest ? (crouch ? 0.3f : -1.1f) : (crouch ? 1.4f : 0f);
        for (int row = 0; row < ROWS.length; row++) {
            ROWS[row].xRot = (float) Math.toRadians(BENDS[row]);
        }
        CHAIN.render(pose, buffer, light, overlay);
    }
}
