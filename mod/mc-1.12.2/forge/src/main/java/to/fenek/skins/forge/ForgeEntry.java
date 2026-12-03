package to.fenek.skins.forge;

import to.fenek.skins.game.FenekSkins;
import to.fenek.skins.game.GlowLayer;
import net.minecraft.client.Minecraft;
import net.minecraft.client.renderer.entity.RenderPlayer;
import net.minecraftforge.fml.common.Mod;
import net.minecraftforge.fml.common.event.FMLInitializationEvent;
import net.minecraftforge.fml.common.event.FMLPreInitializationEvent;

/** Forge starts Fenek Skins here; the coremod's hooks do nothing until then. */
@Mod(modid = FenekSkins.ID, name = "Fenek Skins", clientSideOnly = true,
        acceptableRemoteVersions = "*", useMetadata = true)
public final class ForgeEntry {
    @Mod.EventHandler
    public void preInit(FMLPreInitializationEvent event) {
        FenekSkins.start(event.getModConfigurationDirectory().toPath().getParent(),
                event.getModMetadata().version);
    }

    /** By now the game has its player renderers: each gets what glows in the dark. */
    @Mod.EventHandler
    public void init(FMLInitializationEvent event) {
        for (RenderPlayer renderer : Minecraft.getMinecraft().getRenderManager().getSkinMap().values()) {
            GlowLayer.addTo(renderer);
        }
    }
}
