package to.fenek.skins.mixin;

import to.fenek.skins.game.InviteMenu;
import net.minecraft.client.gui.screens.PauseScreen;
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** "Invite friends" in the pause menu ({@link InviteMenu}). */
@Mixin(PauseScreen.class)
abstract class PauseMenuMixin {
    @Inject(method = "init()V", at = @At("TAIL"), require = 0)
    private void fenekskins$invite(CallbackInfo info) {
        InviteMenu.pause((Screen) (Object) this);
    }
}
