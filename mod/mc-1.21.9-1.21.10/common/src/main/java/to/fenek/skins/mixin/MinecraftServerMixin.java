package to.fenek.skins.mixin;

import to.fenek.skins.invite.Invite;
import net.minecraft.server.MinecraftServer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** A guest the invite door passed is not checked with Mojang; every other login is. */
@Mixin(MinecraftServer.class)
abstract class MinecraftServerMixin {
    @Inject(method = "usesAuthentication", at = @At("RETURN"), cancellable = true)
    private void fenekskins$auth(CallbackInfoReturnable<Boolean> cir) {
        cir.setReturnValue(Invite.auth(cir.getReturnValueZ()));
    }
}
