package to.fenek.skins.game;

import to.fenek.skins.guard.Guard;
import java.lang.reflect.Method;
import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.loader.api.MappingResolver;
import net.minecraft.world.level.Level;

/**
 * The dimension's id for {@link GuardHooks} in the Fabric jar for 1.15.2 to 1.20.1: a level's
 * key, which came with 1.16; 1.15.2 has a type of dimension, gone by 1.20.1, which this jar is
 * built against, so it is found by its intermediary names.
 */
final class GuardDimension {
    private static final String READER = "net.minecraft.class_4538";
    private static final String DIMENSION = "net.minecraft.class_2869";
    private static final String TYPE = "net.minecraft.class_2874";
    private static final String ID = "net.minecraft.class_2960";

    private GuardDimension() {}

    static String of(Level level) {
        try {
            return Guard.dimension(level.dimension());
        } catch (NoSuchMethodError before) {
            try {
                Object dimension = method(READER, "method_8597", "()L" + slashed(DIMENSION) + ";").invoke(level);
                Object type = method(DIMENSION, "method_12460", "()L" + slashed(TYPE) + ";").invoke(dimension);
                return String.valueOf(method(TYPE, "method_12485",
                    "(L" + slashed(TYPE) + ";)L" + slashed(ID) + ";", TYPE).invoke(null, type));
            } catch (ReflectiveOperationException | RuntimeException e) {
                return null;
            }
        }
    }

    private static String slashed(String name) {
        return name.replace('.', '/');
    }

    private static Method method(String owner, String name, String desc, String... takes)
        throws ReflectiveOperationException {
        MappingResolver names = FabricLoader.getInstance().getMappingResolver();
        Class<?>[] types = new Class<?>[takes.length];
        for (int i = 0; i < takes.length; i++) {
            types[i] = type(names, takes[i]);
        }
        return type(names, owner).getMethod(names.mapMethodName("intermediary", owner, name, desc), types);
    }

    private static Class<?> type(MappingResolver names, String name) throws ClassNotFoundException {
        return Class.forName(names.mapClassName("intermediary", name), false, GuardDimension.class.getClassLoader());
    }
}
