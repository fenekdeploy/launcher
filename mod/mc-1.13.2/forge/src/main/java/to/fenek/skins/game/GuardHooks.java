package to.fenek.skins.game;

import to.fenek.skins.guard.Guard;
import net.minecraft.entity.Entity;
import net.minecraft.entity.EntityType;
import net.minecraft.entity.player.EntityPlayer;
import net.minecraft.item.ItemStack;
import net.minecraft.tileentity.TileEntity;
import net.minecraft.tileentity.TileEntityType;
import net.minecraft.util.ITickable;
import net.minecraft.util.math.BlockPos;
import net.minecraft.world.World;
import net.minecraft.world.dimension.DimensionType;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * The game side of "Stop the broken thing" ({@link Guard}) on 1.13.2: the Forge jar's
 * coremod ({@code fenekskins-guard.js}) and the agent call these in place of an entity's, a
 * block entity's and an inventory item's tick. Only in the game's own server (a singleplayer
 * world or one opened to LAN): the client's copies of things on any server tick as before.
 * The coremod cannot ask whether the guard is on, so without it these only tick the thing.
 */
public final class GuardHooks {
    private static final Logger LOG = LogManager.getLogger("Fenek Skins");

    private GuardHooks() {}

    /** {@code world.tickEntity(entity)}, unless it was stopped; a throw stops it when the guard can. */
    public static void entity(Object world, Object thing) {
        World level = (World) world;
        Entity entity = (Entity) thing;
        Guard guard = Guard.get();
        if (guard == null || level.isRemote || entity instanceof EntityPlayer) {
            level.tickEntity(entity);
            return;
        }
        if (guard.stopped(entity.getUniqueID())) {
            return;
        }
        try {
            level.tickEntity(entity);
        } catch (Throwable error) {
            String id = entityId(entity);
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.ENTITY, entity.getUniqueID(), id,
                    dimension(level), entity.posX, entity.posY, entity.posZ, error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken entity instead of crashing: {} ({})", id, Guard.cause(error));
        }
    }

    /** A block entity's tick, unless it was stopped; a throw stops it when the guard can. */
    public static void block(Object tickable) {
        Guard guard = Guard.get();
        TileEntity entity = tickable instanceof TileEntity ? (TileEntity) tickable : null;
        World level = entity == null ? null : entity.getWorld();
        BlockPos at = entity == null ? null : entity.getPos();
        if (guard == null || level == null || at == null || level.isRemote) {
            ((ITickable) tickable).tick();
            return;
        }
        long place = at.toLong();
        if (guard.stoppedBlock(level, place) && guard.sameBlock(level, place, blockId(entity))) {
            return;
        }
        try {
            ((ITickable) tickable).tick();
        } catch (Throwable error) {
            String id = blockId(entity);
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.BLOCK, Guard.place(level, place), id,
                    dimension(level), at.getX(), at.getY(), at.getZ(), error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken block entity instead of crashing: {} ({})", id, Guard.cause(error));
        }
    }

    /** {@code stack.inventoryTick(world, holder, slot, selected)}, unless it was stopped. */
    public static void item(Object stack, Object world, Object holder, int slot, boolean selected) {
        ItemStack item = (ItemStack) stack;
        World level = (World) world;
        Entity entity = (Entity) holder;
        Guard guard = Guard.get();
        if (guard == null || level == null || level.isRemote) {
            item.inventoryTick(level, entity, slot, selected);
            return;
        }
        if (guard.stoppedItem(item)) {
            return;
        }
        try {
            item.inventoryTick(level, entity, slot, selected);
        } catch (Throwable error) {
            String id = itemId(item);
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.ITEM, item, id, dimension(level),
                    entity.posX, entity.posY, entity.posZ, error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken item instead of crashing: {} ({})", id, Guard.cause(error));
        }
    }

    static String entityId(Entity entity) {
        return String.valueOf(EntityType.getId(entity.getType()));
    }

    static String blockId(TileEntity entity) {
        return String.valueOf(TileEntityType.getId(entity.getType()));
    }

    static String itemId(ItemStack stack) {
        return Guard.idOf(stack.getItem().getTranslationKey());
    }

    static String dimension(World world) {
        return String.valueOf(DimensionType.getKey(world.getDimension().getType()));
    }
}
