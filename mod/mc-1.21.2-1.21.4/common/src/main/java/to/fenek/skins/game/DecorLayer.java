package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import com.mojang.blaze3d.vertex.VertexConsumer;
import java.util.ArrayList;
import java.util.List;
import net.minecraft.client.Minecraft;
import net.minecraft.client.model.PlayerModel;
import net.minecraft.client.model.geom.ModelPart;
import net.minecraft.client.multiplayer.ClientLevel;
import net.minecraft.client.player.AbstractClientPlayer;
import net.minecraft.client.renderer.MultiBufferSource;
import net.minecraft.client.renderer.RenderType;
import net.minecraft.client.renderer.entity.RenderLayerParent;
import net.minecraft.client.renderer.entity.layers.RenderLayer;
import net.minecraft.client.renderer.entity.state.PlayerRenderState;
import net.minecraft.client.renderer.texture.OverlayTexture;
import net.minecraft.resources.ResourceLocation;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.item.Items;
import to.fenek.skins.core.DecorModel;
import to.fenek.skins.core.Looks;

/**
 * Cosmetics for Minecraft 1.21.2 to 1.21.4, as 26.x's (mc-26.3/screen): each item a player
 * wears, hung on the model part it belongs to as that part stands this frame, in the frame
 * of its texture showing now, and again at full light where its glow mask lights it, into
 * the frame's buffers as the game's layers draw. A helmet hides what sits on the head,
 * elytra what sits on the back, invisibility all of it.
 */
public final class DecorLayer extends RenderLayer<PlayerRenderState, PlayerModel> {
    public DecorLayer(RenderLayerParent<PlayerRenderState, PlayerModel> parent) {
        super(parent);
    }

    @Override
    public void render(PoseStack pose, MultiBufferSource buffers, int light, PlayerRenderState state, float yRot,
            float xRot) {
        render(pose, buffers, light, state, getParentModel());
    }

    /** The player's cosmetics, on this model as it stands for this state. */
    public static void render(PoseStack pose, MultiBufferSource buffers, int light, PlayerRenderState state,
            PlayerModel model) {
        GlowLayer.draw(Looks.Part.DECOR, pose, () -> put(pose, buffers, light, state, model));
    }

    private static void put(PoseStack pose, MultiBufferSource buffers, int light, PlayerRenderState state,
            PlayerModel model) {
        // A spectator shows only the head; the agents' body hook runs for them too.
        if (state.isInvisible || state.isSpectator) {
            return;
        }
        AbstractClientPlayer player = player(state.id);
        List<WornDecor> worn = FenekSkins.decorOf(player == null ? null : player.getGameProfile());
        if (worn.isEmpty()) {
            return;
        }
        PoseStack.Pose[] parts = {
            at(pose, model, model.head), at(pose, model, model.body), at(pose, model, model.rightArm),
            at(pose, model, model.leftArm),
        };
        // The render state names its armour fields differently in 1.21.2-1.21.3 and 1.21.4.
        boolean helmet = !player.getItemBySlot(EquipmentSlot.HEAD).isEmpty();
        boolean elytra = player.getItemBySlot(EquipmentSlot.CHEST).is(Items.ELYTRA);
        long now = System.currentTimeMillis();
        double seconds = now / 1000.0;
        for (WornDecor one : worn) {
            if ((helmet && one.decor.onHead()) || (elytra && one.decor.onBack())) {
                continue;
            }
            List<float[]> faces = faces(one.model, seconds);
            ResourceLocation frame = one.frame(now);
            draw(buffers.getBuffer(RenderType.entityTranslucent(frame)), parts, faces, light);
            ResourceLocation glow = FenekSkins.glow(frame);
            if (glow != null) {
                draw(buffers.getBuffer(RenderType.entityTranslucent(glow)), parts, faces, FenekSkins.FULL_LIGHT);
            }
        }
    }

    /** The player with this entity id, or null. */
    private static AbstractClientPlayer player(int id) {
        ClientLevel level = Minecraft.getInstance().level;
        Entity entity = level == null ? null : level.getEntity(id);
        return entity instanceof AbstractClientPlayer ? (AbstractClientPlayer) entity : null;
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
