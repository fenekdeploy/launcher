package to.fenek.skins.game;

import to.fenek.skins.guard.Guard;
import java.util.function.Consumer;
import java.util.function.Supplier;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EntityType;
import net.minecraft.world.entity.player.Player;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * The game side of "Stop the broken thing" ({@link Guard}): the guard's Mixins call
 * these around an entity's, a block entity's and an inventory item's tick. Only in the
 * game's own server (a singleplayer world or one opened to LAN): the client's copies of
 * things on any server tick as before.
 *
 * <p>Mojang names that 1.14 to 26.x share; the block entity's and the item's Mixins
 * differ by release (block entities: {@code guard/bound} from 1.17, {@code guard/tickable}
 * before; items: {@code guard/slot} from 1.21.5, {@code guard/index} before), and so does
 * the dimension's name ({@code GuardDimension}, {@code guard/type-dimension} before 1.16).
 */
public final class GuardHooks {
    // Log4j, which every release from 1.14 to 26.x has: SLF4J came with 1.17.
    private static final Logger LOG = LogManager.getLogger("Fenek Skins");

    private GuardHooks() {}

    /** An entity's tick, unless it was stopped; a throw stops it when the guard can. */
    @SuppressWarnings("unchecked")
    public static void entity(Level level, Consumer<?> tick, Object thing) {
        Guard guard = Guard.get();
        Entity entity = thing instanceof Entity ? (Entity) thing : null;
        if (guard == null || entity == null || level.isClientSide() || entity instanceof Player) {
            ((Consumer<Object>) tick).accept(thing);
            return;
        }
        if (guard.stopped(entity.getUUID())) {
            return;
        }
        try {
            ((Consumer<Object>) tick).accept(thing);
        } catch (Throwable error) {
            String id = String.valueOf(EntityType.getKey(entity.getType()));
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.ENTITY, entity.getUUID(), id,
                    GuardDimension.of(level), entity.position().x, entity.position().y, entity.position().z, error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken entity instead of crashing: {} ({})", id, Guard.cause(error));
        }
    }

    /**
     * A block entity's tick, unless it was stopped; a throw stops it when the guard can.
     * {@code id} names it, asked only when it threw or was stopped.
     */
    public static void block(Level level, BlockPos pos, Supplier<String> id, Runnable tick) {
        Guard guard = Guard.get();
        if (guard == null || level == null || pos == null || level.isClientSide()) {
            tick.run();
            return;
        }
        if (guard.stoppedBlock(level, pos.asLong()) && guard.sameBlock(level, pos.asLong(), id.get())) {
            return;
        }
        try {
            tick.run();
        } catch (Throwable error) {
            String name = String.valueOf(id.get());
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.BLOCK, Guard.place(level, pos.asLong()),
                    name, GuardDimension.of(level), pos.getX(), pos.getY(), pos.getZ(), error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken block entity instead of crashing: {} ({})", name, Guard.cause(error));
        }
    }

    /**
     * An inventory item's tick ({@code tick}, which the Mixin of the release's shape
     * gives), unless it was stopped; a throw stops it when the guard can.
     */
    public static void item(ItemStack stack, Level level, Entity holder, Runnable tick) {
        Guard guard = Guard.get();
        if (guard == null || level == null || level.isClientSide()) {
            tick.run();
            return;
        }
        if (guard.stoppedItem(stack)) {
            return;
        }
        try {
            tick.run();
        } catch (Throwable error) {
            String id = Guard.idOf(stack.getItem().getDescriptionId());
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.ITEM, stack, id, GuardDimension.of(level),
                    holder.position().x, holder.position().y, holder.position().z, error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken item instead of crashing: {} ({})", id, Guard.cause(error));
        }
    }
}
