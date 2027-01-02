package to.fenek.skins.game;

import java.lang.invoke.MethodHandle;
import java.lang.invoke.MethodHandles;
import java.lang.invoke.MethodType;
import net.fabricmc.loader.api.FabricLoader;
import net.fabricmc.loader.api.MappingResolver;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;

/**
 * A tickable block entity's tick through the guard on Fabric 1.15.2 to 1.16.5: the level's
 * call to it is sent here ({@code FabricGuardPlugin}). The type is gone by 1.20.1, which
 * this jar is built against, so its tick is found by its intermediary name.
 */
public final class TickableGuard {
    private TickableGuard() {}

    /** The game's {@code TickableBlockEntity.tick()}, found once. */
    private static final class Tick {
        static final MethodHandle TICK = find();

        private static MethodHandle find() {
            MappingResolver names = FabricLoader.getInstance().getMappingResolver();
            String owner = names.mapClassName("intermediary", "net.minecraft.class_3000");
            String name = names.mapMethodName("intermediary", "net.minecraft.class_3000", "method_16896", "()V");
            try {
                Class<?> tickable = Class.forName(owner, false, TickableGuard.class.getClassLoader());
                return MethodHandles.publicLookup()
                    .findVirtual(tickable, name, MethodType.methodType(void.class))
                    .asType(MethodType.methodType(void.class, Object.class));
            } catch (ReflectiveOperationException e) {
                throw new IllegalStateException("The guard found no block entity tick", e);
            }
        }
    }

    public static void block(Object tickable) {
        if (!(tickable instanceof BlockEntity)) {
            tick(tickable);
            return;
        }
        BlockEntity entity = (BlockEntity) tickable;
        GuardHooks.block(entity.getLevel(), entity.getBlockPos(),
            () -> String.valueOf(BlockEntityType.getKey(entity.getType())), () -> tick(tickable));
    }

    private static void tick(Object tickable) {
        try {
            Tick.TICK.invokeExact(tickable);
        } catch (Throwable e) {
            throw TickableGuard.<RuntimeException>unchanged(e);
        }
    }

    /** The block entity's own throw, as it was: the guard and the game's crash see it. */
    @SuppressWarnings("unchecked")
    private static <T extends Throwable> T unchanged(Throwable e) throws T {
        throw (T) e;
    }
}
