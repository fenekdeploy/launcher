package to.fenek.skins.game;

import to.fenek.skins.guard.Guard;
import net.minecraft.world.level.Level;

/** The dimension's id for {@link GuardHooks}, from 1.16 on, where a level has a key. */
final class GuardDimension {
    private GuardDimension() {}

    static String of(Level level) {
        return Guard.dimension(level.dimension());
    }
}
