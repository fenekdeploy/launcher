package to.fenek.skins.fabric;

import to.fenek.skins.game.FenekSkins;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.loader.api.FabricLoader;

/** Fabric (and Quilt, which runs Fabric mods) start Fenek Skins here. */
public final class FabricEntry implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        String version = FabricLoader.getInstance()
                .getModContainer(FenekSkins.ID)
                .map(mod -> mod.getMetadata().getVersion().getFriendlyString())
                .orElse("unknown");
        FenekSkins.start(FabricLoader.getInstance().getGameDir(), version);
    }
}
