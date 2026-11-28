package to.fenek.skins.mixin;

import to.fenek.skins.game.ShotLine;
import net.minecraft.client.gui.screens.Screen;
import net.minecraft.network.chat.Style;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/**
 * A click on [Copy] or [To a friend] after the screenshot line goes to the launcher, not to the
 * game. Before 1.16 the screen takes a click by its component, not its style, so there this
 * hook is not put in (and the chat hook adds no words: {@code ShotLine.clickable}).
 */
@Mixin(Screen.class)
abstract class ScreenClickMixin {
    @Inject(method = "handleComponentClicked(Lnet/minecraft/network/chat/Style;)Z", at = @At("HEAD"),
            cancellable = true, require = 0)
    private void fenekskins$shot(Style style, CallbackInfoReturnable<Boolean> cir) {
        if (style != null && ShotLine.ours(style.getClickEvent())) {
            cir.setReturnValue(true);
        }
    }
}
