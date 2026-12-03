package to.fenek.skins.game;

import com.mojang.blaze3d.vertex.PoseStack;
import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.client.model.Model;
import net.minecraft.client.renderer.OrderedSubmitNodeCollector;
import net.minecraft.client.renderer.rendertype.RenderType;

/**
 * The game calls whose shape changed within the releases one 26.x jar runs in (26.1 to
 * 26.3). The jar is compiled against the newest, so a call that an older release makes
 * another way goes through here, found once by name.
 *
 * <ul>
 *   <li>A model is submitted with a crumbling overlay after it in 26.1 and 26.2, without
 *       one from 26.3.</li>
 *   <li>A screen is set by {@code Minecraft} up to 26.1.2, by {@code Gui} from 26.2.</li>
 * </ul>
 */
public final class Across {
    private static final String CRUMBLING = "net.minecraft.client.renderer.feature.ModelFeatureRenderer$CrumblingOverlay";
    /** {@code submitModel} with the crumbling overlay; null where it has none. */
    private static final MethodHandle SUBMIT_WITH_CRUMBLING = submitWithCrumbling();
    /** {@code Minecraft.setScreen}; null where {@code Gui} sets screens. */
    private static final MethodHandle SET_SCREEN = setScreen();

    private Across() {}

    /** {@code collector.submitModel(model, state, pose, type, light, overlay, outline)}, as this release takes it. */
    @SuppressWarnings({"unchecked", "rawtypes"})
    public static void submitModel(OrderedSubmitNodeCollector collector, Model model, Object state, PoseStack pose,
            RenderType type, int light, int overlay, int outline) {
        if (SUBMIT_WITH_CRUMBLING == null) {
            collector.submitModel(model, state, pose, type, light, overlay, outline);
        } else {
            submitModel(collector, model, state, pose, type, light, overlay, outline, null);
        }
    }

    /** The submit of 26.1 and 26.2, with its crumbling overlay ({@code crumbling}, null for none). */
    public static void submitModel(OrderedSubmitNodeCollector collector, Model<?> model, Object state, PoseStack pose,
            RenderType type, int light, int overlay, int outline, Object crumbling) {
        if (SUBMIT_WITH_CRUMBLING == null) {
            throw new IllegalStateException("No submitModel with a crumbling overlay in this release");
        }
        try {
            SUBMIT_WITH_CRUMBLING.invoke(collector, model, state, pose, type, light, overlay, outline, crumbling);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable e) {
            throw new IllegalStateException(e);
        }
    }

    /** {@code screen} set as the game's next screen. */
    public static void setScreen(Minecraft minecraft, Screen screen) {
        if (SET_SCREEN == null) {
            minecraft.gui.setScreen(screen);
            return;
        }
        try {
            SET_SCREEN.invoke(minecraft, screen);
        } catch (RuntimeException | Error e) {
            throw e;
        } catch (Throwable e) {
            throw new IllegalStateException(e);
        }
    }

    private static MethodHandle submitWithCrumbling() {
        try {
            Class<?> crumbling = Class.forName(CRUMBLING, false, OrderedSubmitNodeCollector.class.getClassLoader());
            return MethodHandles.lookup().findVirtual(OrderedSubmitNodeCollector.class, "submitModel",
                    MethodType.methodType(void.class, Model.class, Object.class, PoseStack.class, RenderType.class,
                            int.class, int.class, int.class, crumbling));
        } catch (ReflectiveOperationException e) {
            return null;
        }
    }

    private static MethodHandle setScreen() {
        try {
            return MethodHandles.lookup().findVirtual(Minecraft.class, "setScreen",
                    MethodType.methodType(void.class, Screen.class));
        } catch (ReflectiveOperationException e) {
            return null;
        }
    }
}
