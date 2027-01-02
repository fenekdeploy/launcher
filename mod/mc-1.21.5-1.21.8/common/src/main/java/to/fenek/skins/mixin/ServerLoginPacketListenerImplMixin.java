package to.fenek.skins.mixin;

import to.fenek.skins.invite.Invite;
import net.minecraft.server.network.ServerLoginPacketListenerImpl;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfo;

/**
 * Names the login the game is about to check, for {@link MinecraftServerMixin}. Not a
 * redirect of the check itself: mods for playing over the internet redirect it, and only one
 * redirect of a call can stand.
 */
@Mixin(ServerLoginPacketListenerImpl.class)
abstract class ServerLoginPacketListenerImplMixin {
    @Inject(method = "handleHello", at = @At("HEAD"))
    private void fenekskins$login(CallbackInfo ci) {
        Invite.login(this);
    }

    @Inject(method = "handleHello", at = @At("RETURN"))
    private void fenekskins$checked(CallbackInfo ci) {
        Invite.login(null);
    }
}
