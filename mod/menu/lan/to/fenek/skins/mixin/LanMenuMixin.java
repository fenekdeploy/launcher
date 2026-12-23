package to.fenek.skins.mixin;

import to.fenek.skins.game.InviteMenu;
import net.minecraft.client.gui.screens.ShareToLanScreen;
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/** "Invite a friend over the internet" on the "Open to LAN" screen ({@link InviteMenu}). */
@Mixin(ShareToLanScreen.class)
abstract class LanMenuMixin {
    @Inject(method = "init()V", at = @At("TAIL"), require = 0)
    private void fenekskins$invite(CallbackInfo info) {
        InviteMenu.lan((Screen) (Object) this);
    }
}
