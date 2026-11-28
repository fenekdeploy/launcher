package to.fenek.skins.mixin;

import to.fenek.skins.game.InviteHost;
import to.fenek.skins.invite.Invite;
import java.net.SocketAddress;
import net.minecraft.server.network.ServerConnectionListener;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/** A single-player world starts its in-memory connection: the world the invite door is for. */
@Mixin(ServerConnectionListener.class)
abstract class ServerConnectionListenerMixin {
    @Inject(method = "startMemoryChannel", at = @At("RETURN"))
    private void fenekskins$local(CallbackInfoReturnable<SocketAddress> cir) {
        Invite.local(cir.getReturnValue(), this, InviteHost.MIXIN);
    }
}
