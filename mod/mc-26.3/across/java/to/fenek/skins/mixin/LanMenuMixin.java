package to.fenek.skins.mixin;

import to.fenek.skins.game.LanMenu;
import net.minecraft.client.gui.screens.Screen;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Pseudo;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * "Invite a friend over the internet" on the screen that opens a world to LAN ({@link LanMenu}).
 * One jar runs on three of them: 26.1's "Open to LAN", 26.2's "LAN Options" and the "World
 * Options" from 26.3 on. A release has only its own.
 */
@Pseudo
@Mixin(targets = {"net.minecraft.client.gui.screens.ShareToLanScreen",
        "net.minecraft.client.gui.screens.MultiplayerOptionsScreen",
        "net.minecraft.client.gui.screens.WorldOptionsScreen"}, remap = false)
abstract class LanMenuMixin {
    @Inject(method = "init()V", at = @At("TAIL"), require = 0, remap = false)
    private void fenekskins$invite(CallbackInfo info) {
        LanMenu.show((Screen) (Object) this);
    }
}
