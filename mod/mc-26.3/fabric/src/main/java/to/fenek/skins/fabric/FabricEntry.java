package to.fenek.skins.fabric;

import java.util.LinkedHashMap;
import java.util.Map;
import to.fenek.skins.core.LoadedMods;
import to.fenek.skins.game.FenekSkins;
import net.fabricmc.api.ClientModInitializer;
import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.loader.api.ModContainer;

/** Fabric (and Quilt, which runs Fabric mods) start Fenek Skins here. */
public final class FabricEntry implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        String version = FabricLoader.getInstance()
                .getModContainer(FenekSkins.ID)
                .map(mod -> mod.getMetadata().getVersion().getFriendlyString())
                .orElse("unknown");
        // For the game's own mod list a Fenek Link server reads (26.4 on, ModListMixin).
        Map<String, String> loaded = new LinkedHashMap<>();
        for (ModContainer mod : FabricLoader.getInstance().getAllMods()) {
            loaded.put(mod.getMetadata().getId(), mod.getMetadata().getVersion().getFriendlyString());
        }
        LoadedMods.set(loaded);
        FenekSkins.start(FabricLoader.getInstance().getGameDir(), version);
    }
}
