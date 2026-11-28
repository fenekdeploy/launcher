package to.fenek.skins.mixin;

import to.fenek.skins.game.RestartScreen;
import net.minecraft.client.Minecraft;
import net.minecraft.client.gui.Gui;
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;

/** "Connection lost" from a room world that restarts becomes "The world is restarting…"; 26.x sets screens through {@link Gui}. */
@Mixin(Gui.class)
abstract class RestartMixin {
    @ModifyVariable(method = "setScreen", at = @At("HEAD"), argsOnly = true, require = 0)
    private Screen fenekskins$restart(Screen next) {
        return RestartScreen.instead(Minecraft.getInstance(), next);
    }
}
