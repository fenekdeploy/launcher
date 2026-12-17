package to.fenek.link;

import java.lang.reflect.Method;
import java.nio.file.Path;
import java.nio.file.Paths;
import net.fabricmc.api.DedicatedServerModInitializer;

/** Fabric's entry point (fabric.mod.json, servers only); Fabric Loader is reached by reflection. */
public final class FabricEntry implements DedicatedServerModInitializer {
    @Override
    public void onInitializeServer() {
        Path dir = Paths.get("").toAbsolutePath();
        String game = null;
        String loaderVersion = null;
        try {
            Class<?> type = Class.forName("net.fabricmc.loader.api.FabricLoader");
            Object loader = type.getMethod("getInstance").invoke(null);
            dir = (Path) type.getMethod("getGameDir").invoke(loader);
            game = version(type, loader, "minecraft");
            loaderVersion = version(type, loader, "fabricloader");
        } catch (ReflectiveOperationException | RuntimeException e) {
            game = null;
        }
        FenekLink.start("fabric", loaderVersion, dir, game, true, new Runnable() {
            @Override
            public void run() {
                Joins.fabric();
            }
        });
    }

    /** The version of a mod Fabric Loader knows, as it shows it; null when there is none. */
    private static String version(Class<?> type, Object loader, String id) throws ReflectiveOperationException {
        Object container = ((java.util.Optional<?>) type.getMethod("getModContainer", String.class)
                .invoke(loader, id)).orElse(null);
        if (container == null) return null;
        Object metadata = method(container, "getMetadata").invoke(container);
        Object version = method(metadata, "getVersion").invoke(metadata);
        return (String) method(version, "getFriendlyString").invoke(version);
    }

    /**
     * A method by name as one of the object's public types declares it: the loaders hand out
     * objects of their own non-public classes behind public interfaces and classes.
     */
    static Method method(Object target, String name, Class<?>... parameters) throws NoSuchMethodException {
        java.util.ArrayDeque<Class<?>> types = new java.util.ArrayDeque<>();
        types.add(target.getClass());
        while (!types.isEmpty()) {
            Class<?> type = types.poll();
            if (java.lang.reflect.Modifier.isPublic(type.getModifiers())) {
                try {
                    return type.getMethod(name, parameters);
                } catch (NoSuchMethodException e) {
                    // look further up
                }
            }
            if (type.getSuperclass() != null) types.add(type.getSuperclass());
            types.addAll(java.util.Arrays.asList(type.getInterfaces()));
        }
        throw new NoSuchMethodException(name);
    }
}
