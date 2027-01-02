package to.fenek.skins.mixin;

import to.fenek.skins.invite.Invite;
import net.minecraft.server.players.NameAndId;
import net.minecraft.server.players.PlayerList;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/**
 * A guest of the invite door is never an operator, even one the host made or "Open to
 * LAN" with commands allowed for all; the server asks this before any right.
 * First of all mods: one for "Open to LAN" answers at the start of the method, and nothing
 * after it is asked.
 */
@Mixin(value = PlayerList.class, priority = 500)
abstract class PlayerListMixin {
    @Inject(method = "isOp", at = @At("HEAD"), cancellable = true)
    private void fenekskins$op(NameAndId profile, CallbackInfoReturnable<Boolean> cir) {
        if (Invite.guest(profile.name())) {
            cir.setReturnValue(false);
        }
    }
}
