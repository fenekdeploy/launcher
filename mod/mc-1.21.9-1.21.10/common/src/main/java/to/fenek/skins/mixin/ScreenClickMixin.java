package to.fenek.skins.mixin;

import to.fenek.skins.game.ShotLine;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Style;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** A click on [Copy] or [To a friend] after the screenshot line goes to the launcher, not to the game. */
@Mixin(Screen.class)
abstract class ScreenClickMixin {
    @Inject(method = "handleComponentClicked", at = @At("HEAD"), cancellable = true)
    private void fenekskins$shot(Style style, CallbackInfoReturnable<Boolean> cir) {
        if (style != null && ShotLine.ours(style.getClickEvent())) {
            cir.setReturnValue(true);
        }
    }
}
