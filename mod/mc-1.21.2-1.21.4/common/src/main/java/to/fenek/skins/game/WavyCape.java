package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import com.mojang.math.Axis;
import java.util.EnumSet;
import java.util.Set;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.PlayerCapeModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.renderer.entity.state.PlayerRenderState;
import net.minecraft.core.Direction;
import to.fenek.skins.core.CapeWave;
import to.fenek.skins.core.Looks;

/**
 * A cape that waves (Minecraft 1.21.2 to 1.21.4, as mc-26.3/screen's, drawn at once into the buffer as these
 * releases draw): the game's cape drawn as {@link CapeWave#ROWS} strips of one pixel row
 * each, every strip turned a little from the one above, with the game's own cape box and
 * texture layout, so every cape waves and its glow waves with it.
 */
public final class WavyCape {
    private WavyCape() {}

    /** One row of the cape: its sides and its upper edge (which fills the gap of a bend). */
    private static final ModelPart.Cube[] STRIPS = new ModelPart.Cube[CapeWave.ROWS];
    /** The cape's lower edge, under the last strip, from the texture's place for it. */
    private static final ModelPart.Cube HEM;

    static {
        Set<Direction> sides = EnumSet.of(Direction.DOWN, Direction.WEST, Direction.NORTH, Direction.EAST,
                Direction.SOUTH);
        for (int row = 0; row < STRIPS.length; row++) {
            STRIPS[row] = strip(row, sides);
        }
        HEM = strip(0, EnumSet.of(Direction.UP));
    }

    /** The game's cape box (10 × 16 × 1 on a 64 × 32 texture) cut to one row. */
    private static ModelPart.Cube strip(int row, Set<Direction> faces) {
        return new ModelPart.Cube(0, row, -5f, 0f, -1f, 10f, 1f, 1f, 0f, 0f, 0f, false, 64f, 32f, faces);
    }

    /**
     * Draws the cape that {@code model} would draw, waving, into {@code buffer}. False, and
     * nothing drawn, when it is not the game's cape: then the caller draws it as the game does.
     */
    public static boolean render(Model model, PlayerRenderState state, PoseStack pose, VertexConsumer buffer,
            int light, int overlay) {
        if (!(model instanceof PlayerCapeModel)) {
            return false;
        }
        return GlowLayer.draw(Looks.Part.CAPE, pose, () -> put(model, state, pose, buffer, light, overlay));
    }

    private static void put(Model model, PlayerRenderState state, PoseStack pose, VertexConsumer buffer, int light,
            int overlay) {
        ModelPart root = model.root();
        ModelPart body = root.getChild("body");
        ModelPart part = body.getChild("cape");
        float[] bends = new float[CapeWave.ROWS];
        CapeWave.bends(state.walkAnimationSpeed, state.capeFlap, state.ageInTicks, bends);
        pose.pushPose();
        root.translateAndRotate(pose);
        body.translateAndRotate(pose);
        part.translateAndRotate(pose);
        for (int row = 0; row < STRIPS.length; row++) {
            if (row > 0) {
                pose.translate(0f, 1f / 16f, 0f);
            }
            pose.mulPose(Axis.XP.rotationDegrees(bends[row]));
            STRIPS[row].compile(pose.last(), buffer, light, overlay, -1);
        }
        // The hem is the last strip's lower face, so it turns with that strip.
        HEM.compile(pose.last(), buffer, light, overlay, -1);
        pose.popPose();
    }
}
