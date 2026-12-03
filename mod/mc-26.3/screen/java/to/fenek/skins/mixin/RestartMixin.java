package to.fenek.skins.mixin;

import to.fenek.skins.game.RestartScreen;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Gui;
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;

/**
 * "Connection lost" from a room world that restarts becomes "The world is restarting…"
 * {@link Minecraft} sets screens up to 26.1.2, {@link Gui} from 26.2: each release
 * has one of the two, so the hook is optional in each.
 */
@Mixin({Gui.class, Minecraft.class})
abstract class RestartMixin {
    @ModifyVariable(method = "setScreen(Lnet/minecraft/client/gui/screens/Screen;)V", at = @At("HEAD"), argsOnly = true, require = 0)
    private Screen fenekskins$restart(Screen next) {
        return RestartScreen.instead(Minecraft.getInstance(), next);
    }
}
