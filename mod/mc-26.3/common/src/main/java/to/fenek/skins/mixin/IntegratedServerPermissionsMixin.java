package to.fenek.skins.mixin;

import to.fenek.skins.invite.Invite;
import net.minecraft.client.server.IntegratedServer;
import net.minecraft.server.permissions.LevelBasedPermissionSet;
import net.minecraft.server.players.NameAndId;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;

/**
 * The invite door's guests have no rights, whatever "Open to LAN" gave guests:
 * from 26.3 the integrated server answers a guest's rights itself, without asking whether
 * they are an operator. 26.1 and 26.2 leave it to the server, which asks
 * {@code PlayerList.isOp} ({@link PlayerListMixin}), so there the hook is not put in. Its
 * own Mixin config, fenekskins.guests.mixins.json, which only 26.x's jars name: 1.21.11
 * shares this code but has no such method, and an operator is all a guest can be there.
 */
@Mixin(value = IntegratedServer.class, priority = 500)
abstract class IntegratedServerPermissionsMixin {
    @Inject(method = "getProfilePermissions", at = @At("HEAD"), cancellable = true, require = 0)
    private void fenekskins$permissions(NameAndId profile, CallbackInfoReturnable<LevelBasedPermissionSet> cir) {
        if (Invite.guest(profile.name())) {
            // ALL is level 0, what every player has.
            cir.setReturnValue(LevelBasedPermissionSet.ALL);
        }
    }
}
