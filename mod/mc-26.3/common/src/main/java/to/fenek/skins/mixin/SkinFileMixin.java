package to.fenek.skins.mixin;

import java.util.Optional;
import net.minecraft.resources.Identifier;
import net.minecraft.server.packs.resources.ReloadableResourceManager;
import net.minecraft.server.packs.resources.Resource;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.Textures;

/** Another mod that asks the game for a skin of ours by its name gets the picture. */
@Mixin(ReloadableResourceManager.class)
abstract class SkinFileMixin {
    @Inject(method = "getResource", at = @At("HEAD"), cancellable = true, require = 0)
    private void fenekskins$skin(Identifier id, CallbackInfoReturnable<Optional<Resource>> cir) {
        if (FenekSkins.ID.equals(id.getNamespace())) {
            Optional<Resource> skin = Textures.resource(id);
            if (skin.isPresent()) {
                cir.setReturnValue(skin);
            }
        }
    }
}
