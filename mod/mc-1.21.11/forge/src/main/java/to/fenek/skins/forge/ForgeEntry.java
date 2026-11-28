package to.fenek.skins.forge;

import to.fenek.skins.game.FenekSkins;
import net.minecraftforge.api.distmarker.Dist;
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
            FenekSkins.start(FMLPaths.GAMEDIR.get(), version);
        }
    }
}
