package to.fenek.skins.game;

import to.fenek.skins.guard.Guard;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.dimension.DimensionType;

/**
 * The dimension's id for {@link GuardHooks} from 1.14 to 1.15.2, where a level has a type of
 * dimension. The Forge jar for 1.15.2 also runs on 1.16.1 to 1.16.4, which have a key
 * instead: a method this jar cannot name when it is built, so it is found by its SRG name.
 */
final class GuardDimension {
    private static final String KEY = "func_234923_W_";

    private GuardDimension() {}

    static String of(Level level) {
        try {
            return Typed.of(level);
        } catch (LinkageError before) {
            try {
                return Guard.dimension(Level.class.getMethod(KEY).invoke(level));
            } catch (ReflectiveOperationException e) {
                return null;
            }
        }
    }

    /** Apart, so 1.16 looks for the types it lacks only when this is called. */
    private static final class Typed {
        static String of(Level level) {
            return String.valueOf(DimensionType.getName(level.getDimension().getType()));
        }
    }
}
