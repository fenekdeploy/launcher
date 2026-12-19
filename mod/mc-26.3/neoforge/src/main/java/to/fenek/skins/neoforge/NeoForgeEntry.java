package to.fenek.skins.neoforge;

import java.util.LinkedHashMap;
import java.util.Map;
import to.fenek.skins.core.LoadedMods;
import to.fenek.skins.game.FenekSkins;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.ModList;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.loading.FMLPaths;

/** NeoForge starts Fenek Skins here, on the client only. */
@Mod(value = FenekSkins.ID, dist = Dist.CLIENT)
public final class NeoForgeEntry {
    public NeoForgeEntry(ModContainer mod) {
        // For the game's own mod list a Fenek Link server reads (26.4 on, ModListMixin).
        // A release whose list reads otherwise only names no mods.
        try {
            Map<String, String> loaded = new LinkedHashMap<>();
            ModList.get().getMods().forEach(each -> loaded.put(each.getModId(), each.getVersion().toString()));
            LoadedMods.set(loaded);
        } catch (RuntimeException | LinkageError e) {
            // The game's mod list then has no mods of ours to name.
        }
        FenekSkins.start(FMLPaths.GAMEDIR.get(), mod.getModInfo().getVersion().toString());
    }
}
