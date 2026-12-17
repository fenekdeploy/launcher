package to.fenek.link;

import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.Optional;
import net.neoforged.fml.common.Mod;

/**
 * NeoForge's entry point (META-INF/neoforge.mods.toml, mods.toml before NeoForge 20.5). It
 * checks {@code FMLEnvironment} for a dedicated server and reaches NeoForge's mod list by
 * reflection.
 */
@Mod("fenek_link")
public final class NeoForgeEntry {
    public NeoForgeEntry() {
        if (!isDedicatedServer()) return;
        Path dir = Paths.get("").toAbsolutePath();
        String game = null;
        try {
            Class<?> paths = Class.forName("net.neoforged.fml.loading.FMLPaths");
            Object gameDir = paths.getField("GAMEDIR").get(null);
            dir = (Path) gameDir.getClass().getMethod("get").invoke(gameDir);
        } catch (ReflectiveOperationException | RuntimeException e) {
            dir = Paths.get("").toAbsolutePath();
        }
        String loaderVersion = null;
        try {
            Class<?> list = Class.forName("net.neoforged.fml.ModList");
            Object mods = list.getMethod("get").invoke(null);
            game = version(list, mods, "minecraft");
            loaderVersion = version(list, mods, "neoforge");
        } catch (ReflectiveOperationException | RuntimeException e) {
            game = null;
        }
        FenekLink.start("neoforge", loaderVersion, dir, game, true, new Runnable() {
            @Override
            public void run() {
                Joins.neoforge();
            }
        });
    }

    /** True only when NeoForge reports `DEDICATED_SERVER` via `getDist()` (21.9+) or `dist` (20.2–21.8). */
    static boolean isDedicatedServer() {
        try {
            Class<?> env = Class.forName("net.neoforged.fml.loading.FMLEnvironment");
            Object dist;
            try {
                dist = env.getMethod("getDist").invoke(null);
            } catch (NoSuchMethodException e) {
                dist = env.getField("dist").get(null);
            }
            return "DEDICATED_SERVER".equals(String.valueOf(dist));
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            return false;
        }
    }

    /** The version of a mod NeoForge lists; null when there is none. */
    private static String version(Class<?> list, Object mods, String id) throws ReflectiveOperationException {
        Object found = ((Optional<?>) list.getMethod("getModContainerById", String.class)
                .invoke(mods, id)).orElse(null);
        if (found == null) return null;
        Object info = FabricEntry.method(found, "getModInfo").invoke(found);
        return String.valueOf(FabricEntry.method(info, "getVersion").invoke(info));
    }
}
