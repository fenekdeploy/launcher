package to.fenek.skins.forge;

import to.fenek.skins.game.FenekSkins;
import java.lang.reflect.Constructor;
import java.lang.reflect.Method;
import java.util.function.BiPredicate;
import java.util.function.Supplier;
import net.minecraftforge.api.distmarker.Dist;
import net.minecraftforge.fml.ModLoadingContext;
import net.minecraftforge.fml.common.Mod;
import net.minecraftforge.fml.loading.FMLEnvironment;
import net.minecraftforge.fml.loading.FMLPaths;
import org.apache.commons.lang3.tuple.Pair;

/** Forge (1.14.4 to 1.20.1) starts Fenek Skins here; on a server it does nothing. */
@Mod(FenekSkins.ID)
public final class ForgeEntry {
    public ForgeEntry() {
        anyServer();
        if (FMLEnvironment.dist == Dist.CLIENT) {
            String version = ModLoadingContext.get().getActiveContainer().getModInfo().getVersion().toString();
            FenekSkins.start(FMLPaths.GAMEDIR.get(), version);
        }
    }

    /**
     * Servers without the mod are not marked incompatible. `displayTest` in mods.toml says so
     * from Forge 1.18.2 on; before it only code can, through an API each Forge generation
     * names differently, so it is found by name.
     */
    private static void anyServer() {
        BiPredicate<String, Boolean> any = (remote, fromServer) -> true;
        ModLoadingContext context = ModLoadingContext.get();
        try {
            // 1.17 on: IExtensionPoint.DisplayTest.
            Class<?> point = Class.forName("net.minecraftforge.fml.IExtensionPoint$DisplayTest");
            String ignore = constant("net.minecraftforge.network.NetworkConstants",
                    "net.minecraftforge.fmllegacy.network.FMLNetworkConstants");
            Supplier<String> suggested = () -> ignore;
            Constructor<?> make = point.getConstructor(Supplier.class, BiPredicate.class);
            Object test = make.newInstance(suggested, any);
            Method register = ModLoadingContext.class.getMethod("registerExtensionPoint", Class.class, Supplier.class);
            Supplier<Object> extension = () -> test;
            register.invoke(context, point, extension);
            return;
        } catch (ClassNotFoundException e) {
            // Before 1.17: ExtensionPoint.DISPLAYTEST below.
        } catch (ReflectiveOperationException | RuntimeException e) {
            return;
        }
        try {
            Class<?> points = Class.forName("net.minecraftforge.fml.ExtensionPoint");
            Object displayTest = points.getField("DISPLAYTEST").get(null);
            String ignore = constant("net.minecraftforge.fml.network.FMLNetworkConstants");
            Supplier<String> suggested = () -> ignore;
            Supplier<Object> extension = () -> Pair.of(suggested, any);
            Method register = ModLoadingContext.class.getMethod("registerExtensionPoint", points, Supplier.class);
            register.invoke(context, displayTest, extension);
        } catch (ReflectiveOperationException | RuntimeException e) {
            // Without it a server list only marks servers without the mod; play still works.
        }
    }

    private static String constant(String... classes) throws ReflectiveOperationException {
        for (String name : classes) {
            try {
                return (String) Class.forName(name).getField("IGNORESERVERONLY").get(null);
            } catch (ClassNotFoundException e) {
                // The next generation's name.
            }
        }
        throw new ClassNotFoundException("IGNORESERVERONLY");
    }
}
