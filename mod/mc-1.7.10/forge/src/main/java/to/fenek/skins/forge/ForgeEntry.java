package to.fenek.skins.forge;

import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.probe.Probe;
import cpw.mods.fml.common.FMLCommonHandler;
import cpw.mods.fml.common.Mod;
import cpw.mods.fml.common.event.FMLPreInitializationEvent;

/** Forge starts Fenek Skins here; the coremod's hooks do nothing until then. */
@Mod(modid = FenekSkins.ID, name = "Fenek Skins", acceptableRemoteVersions = "*",
        useMetadata = true)
public final class ForgeEntry {
    @Mod.EventHandler
    public void preInit(FMLPreInitializationEvent event) {
        // A server has none of the game's client classes FenekSkins uses.
        if (!event.getSide().isClient()) {
            return;
        }
        // Forge lets a mod end the game only through itself.
        Probe.endWith(() -> FMLCommonHandler.instance().exitJava(0, true));
        FenekSkins.start(event.getModConfigurationDirectory().toPath().getParent(),
                event.getModMetadata().version);
    }
}
