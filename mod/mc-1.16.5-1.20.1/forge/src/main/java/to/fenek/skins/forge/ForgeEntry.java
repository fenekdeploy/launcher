package to.fenek.skins.forge;

import to.fenek.skins.game.FenekSkins;
import net.minecraftforge.api.distmarker.Dist;
import net.minecraftforge.fml.ModLoadingContext;
import net.minecraftforge.fml.common.Mod;
import net.minecraftforge.fml.loading.FMLEnvironment;
import net.minecraftforge.fml.loading.FMLPaths;

/** Forge (1.14.4 to 1.20.1) starts Fenek Skins here; on a server it does nothing. */
@Mod(FenekSkins.ID)
public final class ForgeEntry {
    public ForgeEntry() {
        if (FMLEnvironment.dist == Dist.CLIENT) {
            String version = ModLoadingContext.get().getActiveContainer().getModInfo().getVersion().toString();
            FenekSkins.start(FMLPaths.GAMEDIR.get(), version);
        }
    }
}
