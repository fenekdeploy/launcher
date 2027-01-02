package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.math.Axis;
import java.util.EnumSet;
import java.util.Set;
import net.minecraft.client.model.Model;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.player.PlayerCapeModel;
import net.minecraft.client.renderer.OrderedSubmitNodeCollector;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.rendertype.RenderType;
import net.minecraft.core.Direction;
import to.fenek.skins.core.CapeWave;
import to.fenek.skins.core.Looks;

/**
 * A cape that waves (Minecraft 26.x and the newest test build, which keeps a copy): the game's cape drawn as
 * {@link CapeWave#ROWS} strips of one pixel row each, every strip turned a little from the
 * one above. The strips take the game's own cape box and texture layout, so every cape
 * (ours, Mojang's, HD or animated) waves the same way and its glow waves with it.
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
     * Draws the cape that {@code model} would draw, waving. False, and nothing drawn, when
     * it is not the game's cape or the player is outlined (the outline needs the game's own
     * model): then the caller draws it as the game does.
     */
    public static boolean submit(OrderedSubmitNodeCollector collector, Model<?> model, AvatarRenderState state,
            PoseStack pose, RenderType type, int light, int overlay, int outline) {
        if (outline != 0 || !(model instanceof PlayerCapeModel cape)) {
            return false;
        }
        return GlowLayer.draw(Looks.Part.CAPE, pose,
                () -> put(collector, cape, state, pose, type, light, overlay));
    }

    private static void put(OrderedSubmitNodeCollector collector, PlayerCapeModel cape, AvatarRenderState state,
            PoseStack pose, RenderType type, int light, int overlay) {
        cape.setupAnim(state);
        ModelPart root = cape.root();
        ModelPart body = root.getChild("body");
        ModelPart part = body.getChild("cape");
        float[] bends = new float[CapeWave.ROWS];
        CapeWave.bends(state.walkAnimationSpeed, state.capeFlap, state.ageInTicks, bends);

        PoseStack.Pose[] rows = new PoseStack.Pose[CapeWave.ROWS];
        pose.pushPose();
        root.translateAndRotate(pose);
        body.translateAndRotate(pose);
        part.translateAndRotate(pose);
        for (int row = 0; row < rows.length; row++) {
            if (row > 0) {
                pose.translate(0f, 1f / 16f, 0f);
            }
            // Pose.rotate(Quaternionfc): 26.1 and 26.2 have no rotateDegrees(Axis, float).
            pose.last().rotate(Axis.XP.rotationDegrees(bends[row]));
            rows[row] = pose.last().copy();
        }
        pose.popPose();
        // The hem is the last strip's lower face, so it turns with that strip.
        PoseStack.Pose hem = rows[rows.length - 1];

        collector.submitCustomGeometry(pose, type, (unused, buffer) -> Looks.draw(Looks.Part.CAPE, () -> {
            for (int row = 0; row < rows.length; row++) {
                STRIPS[row].compile(rows[row], buffer, light, overlay, -1);
            }
            HEM.compile(hem, buffer, light, overlay, -1);
        }));
    }
}
