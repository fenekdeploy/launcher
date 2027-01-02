package to.fenek.skins.game;

import com.mojang.authlib.GameProfile;
import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.model.player.PlayerModel;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.SubmitNodeCollector;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.entity.state.AvatarRenderState;
import net.minecraft.client.renderer.rendertype.RenderTypes;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.Identifier;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.item.Items;
import to.fenek.skins.core.DecorModel;
import to.fenek.skins.core.Looks;

/**
 * Cosmetics for Minecraft 26.x (1.21.11 and the newest snapshot keep a copy): each item a player wears, hung on the model part it
 * belongs to (head, body or an arm) as that part stands this frame, in the frame of its
 * texture showing now, and again at full light where its glow mask lights it. A helmet hides
 * what sits on the head, elytra what sits on the back, invisibility all of it.
 */
public final class DecorLayer extends RenderLayer<AvatarRenderState, PlayerModel> {
    public DecorLayer(RenderLayerParent<AvatarRenderState, PlayerModel> parent) {
        super(parent);
    }

    @Override
    public void submit(PoseStack pose, SubmitNodeCollector collector, int light, AvatarRenderState state,
            float yRot, float xRot) {
        submit(pose, collector, light, state, getParentModel());
    }

    /** The player's cosmetics, on this model as it stands for this state. */
    public static void submit(PoseStack pose, SubmitNodeCollector collector, int light, AvatarRenderState state,
            PlayerModel model) {
        GlowLayer.draw(Looks.Part.DECOR, pose, () -> put(pose, collector, light, state, model));
    }

    private static void put(PoseStack pose, SubmitNodeCollector collector, int light, AvatarRenderState state,
            PlayerModel model) {
        // A spectator shows only the head; the agents' body hook runs for them too.
        if (state.isInvisible || state.isSpectator) {
            return;
        }
        List<WornDecor> worn = FenekSkins.decorOf(profile(state.id));
        if (worn.isEmpty()) {
            return;
        }
        model.setupAnim(state);
        PoseStack.Pose[] parts = {
            at(pose, model, model.head), at(pose, model, model.body), at(pose, model, model.rightArm),
            at(pose, model, model.leftArm),
        };
        // headEquipment holds armour only: a pumpkin or a block is headItem, a skull wornHeadType.
        boolean helmet = !state.headEquipment.isEmpty() || !state.headItem.isEmpty()
            || state.wornHeadType != null;
        boolean elytra = state.chestEquipment.is(Items.ELYTRA);
        long now = System.currentTimeMillis();
        double seconds = now / 1000.0;
        for (WornDecor one : worn) {
            if ((helmet && one.decor.onHead()) || (elytra && one.decor.onBack())) {
                continue;
            }
            List<float[]> faces = faces(one.model, seconds);
            Identifier frame = one.frame(now);
            collector.submitCustomGeometry(pose, RenderTypes.entityTranslucent(frame),
                    (unused, buffer) -> Looks.draw(Looks.Part.DECOR, () -> draw(buffer, parts, faces, light)));
            Identifier glow = FenekSkins.glow(frame);
            if (glow != null) {
                collector.order(1).submitCustomGeometry(pose, RenderTypes.entityTranslucent(glow),
                        (unused, buffer) -> Looks.draw(Looks.Part.DECOR,
                                () -> draw(buffer, parts, faces, FenekSkins.FULL_LIGHT)));
            }
        }
    }

    /** The profile of the player with this entity id, or null. */
    private static GameProfile profile(int id) {
        ClientLevel level = Minecraft.getInstance().level;
        Entity entity = level == null ? null : level.getEntity(id);
        return entity instanceof AbstractClientPlayer player ? player.getGameProfile() : null;
    }

    /** Where a part stands this frame, in the item's units: pixels, y up. */
    private static PoseStack.Pose at(PoseStack pose, PlayerModel model, ModelPart part) {
        pose.pushPose();
        model.root().translateAndRotate(pose);
        part.translateAndRotate(pose);
        pose.scale(1f / 16f, -1f / 16f, 1f / 16f);
        PoseStack.Pose out = pose.last().copy();
        pose.popPose();
        return out;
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

    private static void draw(VertexConsumer buffer, PoseStack.Pose[] parts, List<float[]> faces, int light) {
        for (float[] f : faces) {
            PoseStack.Pose part = parts[(int) f[0]];
            for (int k = 0; k < 4; k++) {
                buffer.addVertex(part, f[1 + k * 3], f[2 + k * 3], f[3 + k * 3])
                        .setColor(-1)
                        .setUv(f[13 + k * 2], f[14 + k * 2])
                        .setOverlay(OverlayTexture.NO_OVERLAY)
                        .setLight(light)
                        .setNormal(part, f[21], f[22], f[23]);
            }
        }
    }
}
