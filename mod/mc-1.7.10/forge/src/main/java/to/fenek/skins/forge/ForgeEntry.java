package to.fenek.skins.forge;

import to.fenek.skins.game.FenekSkins;
import cpw.mods.fml.common.Mod;
import cpw.mods.fml.common.event.FMLPreInitializationEvent;

/** Forge starts Fenek Skins here; the coremod's hooks do nothing until then. */
@Mod(modid = FenekSkins.ID, name = "Fenek Skins", acceptableRemoteVersions = "*",
        useMetadata = true)
public final class ForgeEntry {
    @Mod.EventHandler
    public void preInit(FMLPreInitializationEvent event) {
        FenekSkins.start(event.getModConfigurationDirectory().toPath().getParent(),
                event.getModMetadata().version);
    }
}
