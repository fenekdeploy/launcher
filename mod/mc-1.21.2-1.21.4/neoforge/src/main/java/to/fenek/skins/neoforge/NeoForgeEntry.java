package to.fenek.skins.neoforge;

import to.fenek.skins.game.FenekSkins;
import net.neoforged.api.distmarker.Dist;
import net.neoforged.fml.ModContainer;
import net.neoforged.fml.common.Mod;
import net.neoforged.fml.loading.FMLPaths;

/** NeoForge starts Fenek Skins here, on the client only. */
@Mod(value = FenekSkins.ID, dist = Dist.CLIENT)
public final class NeoForgeEntry {
    public NeoForgeEntry(ModContainer mod) {
        FenekSkins.start(FMLPaths.GAMEDIR.get(), mod.getModInfo().getVersion().toString());
    }
}
