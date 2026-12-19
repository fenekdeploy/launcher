package to.fenek.skins.forge;

import java.util.LinkedHashMap;
import java.util.Map;
import to.fenek.skins.core.LoadedMods;
import to.fenek.skins.game.FenekSkins;
import net.minecraftforge.api.distmarker.Dist;
import net.minecraftforge.fml.ModList;
import net.minecraftforge.fml.common.Mod;
import net.minecraftforge.fml.javafmlmod.FMLJavaModLoadingContext;
import net.minecraftforge.fml.loading.FMLEnvironment;
import net.minecraftforge.fml.loading.FMLPaths;

/** Forge starts Fenek Skins here; on a server it does nothing. */
@Mod(FenekSkins.ID)
public final class ForgeEntry {
    public ForgeEntry(FMLJavaModLoadingContext context) {
        if (FMLEnvironment.dist == Dist.CLIENT) {
            String version = context.getContainer().getModInfo().getVersion().toString();
            // For the game's own mod list a Fenek Link server reads (26.4 on, ModListMixin).
            // A release whose list reads otherwise only names no mods.
            try {
                Map<String, String> loaded = new LinkedHashMap<>();
                ModList.getMods().forEach(mod -> loaded.put(mod.getModId(), mod.getVersion().toString()));
                LoadedMods.set(loaded);
            } catch (RuntimeException | LinkageError e) {
                // The game's mod list then has no mods of ours to name.
            }
            FenekSkins.start(FMLPaths.GAMEDIR.get(), version);
        }
    }
}
