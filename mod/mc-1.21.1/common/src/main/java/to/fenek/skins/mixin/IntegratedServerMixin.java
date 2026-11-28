package to.fenek.skins.mixin;

import to.fenek.skins.invite.Invite;
import net.minecraft.client.server.IntegratedServer;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** While the invite door is open the world counts as open to the network: no pause, no second "Open to LAN". */
@Mixin(IntegratedServer.class)
abstract class IntegratedServerMixin {
    @Inject(method = "isPublished", at = @At("RETURN"), cancellable = true)
    private void fenekskins$published(CallbackInfoReturnable<Boolean> cir) {
        cir.setReturnValue(Invite.published(cir.getReturnValueZ()));
    }
}
