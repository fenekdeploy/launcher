package to.fenek.skins.mixin;

import java.util.LinkedHashMap;
import java.util.Map;
import net.minecraft.network.protocol.common.custom.ModListPayload;
import net.minecraft.network.protocol.common.custom.PropertyMap;
import net.minecraft.resources.Identifier;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Inject;
import org.spongepowered.asm.mixin.injection.callback.CallbackInfoReturnable;
import to.fenek.skins.core.LoadedMods;

/**
 * The game's own mod list (`minecraft:mod_list`, 26.4 on), empty in the game itself,
 * names the game's mods when it joins a server: `fenek:launcher`, then
 * `fenek:mods/<id>` with the mod's version, each as the loader names it. A Fenek Link
 * server tells a Fenek player which of its mods they lack by these; any other server
 * only keeps them in its debug info. Ids and versions only, nothing of the player.
 */
@Mixin(ModListPayload.class)
abstract class ModListMixin {
    @Inject(method = "createClient", at = @At("RETURN"), cancellable = true, require = 0)
    private static void fenekskins$mods(CallbackInfoReturnable<ModListPayload> answer) {
        Map<Identifier, PropertyMap> entries = new LinkedHashMap<>(answer.getReturnValue().entries());
        Identifier version = Identifier.fromNamespaceAndPath("fenek", "version");
        entries.put(Identifier.fromNamespaceAndPath("fenek", "launcher"), new PropertyMap(Map.of(version, "1")));
        for (String[] mod : LoadedMods.entries()) {
            Identifier id = Identifier.tryBuild("fenek", "mods/" + mod[0]);
            if (id != null && !entries.containsKey(id)) entries.put(id, new PropertyMap(Map.of(version, mod[1])));
        }
        answer.setReturnValue(new ModListPayload(entries));
    }
}
