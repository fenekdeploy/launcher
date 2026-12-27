package to.fenek.skins.game;

import to.fenek.skins.guard.Guard;
import net.minecraft.entity.Entity;
import net.minecraft.entity.EntityList;
import net.minecraft.entity.player.EntityPlayer;
import net.minecraft.item.Item;
import net.minecraft.item.ItemStack;
import net.minecraft.nbt.NBTTagCompound;
import net.minecraft.tileentity.TileEntity;
import net.minecraft.world.World;
import org.apache.logging.log4j.LogManager;
import org.apache.logging.log4j.Logger;

/**
 * The game side of "Stop the broken thing" ({@link Guard}) on Forge 1.7.10:
 * {@code GuardTransformer} calls these in place of an entity's, a block entity's and an
 * inventory item's tick. Only in the game's own server (a singleplayer world or one opened
 * to LAN): the client's copies of things on any server tick as before. A block entity
 * ticks through its own {@code updateEntity} here and is stopped by its world and place.
 *
 * <p>The game's objects come as {@code Object}, so the transformer needs no class names of
 * a release; the ids these games give ({@code Pig}, {@code Chest}) go through
 * {@link Guard#legacyId}.
 */
public final class GuardHooks {
    private static final Logger LOG = LogManager.getLogger("Fenek Skins");

    private GuardHooks() {}

    /** {@code world.updateEntity(entity)}, unless it was stopped; a throw stops it when the guard can. */
    public static void entity(Object world, Object thing) {
        World level = (World) world;
        Entity entity = (Entity) thing;
        Guard guard = Guard.get();
        if (guard == null || level.isRemote || entity instanceof EntityPlayer) {
            level.updateEntity(entity);
            return;
        }
        if (guard.stopped(entity.getUniqueID())) {
            return;
        }
        try {
            level.updateEntity(entity);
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
        World level = entity == null ? null : entity.getWorldObj();
        if (guard == null || level == null || level.isRemote) {
            ((TileEntity) tickable).updateEntity();
            return;
        }
        int[] at = {entity.xCoord, entity.yCoord, entity.zCoord};
        long place = Guard.legacyPlace(at[0], at[1], at[2]);
        if (guard.stoppedBlock(level, place) && guard.sameBlock(level, place, blockId(entity))) {
            return;
        }
        try {
            entity.updateEntity();
        } catch (Throwable error) {
            String id = blockId(entity);
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.BLOCK, Guard.place(level, place), id,
                    dimension(level), at[0], at[1], at[2], error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken block entity instead of crashing: {} ({})", id, Guard.cause(error));
        }
    }

    /** {@code stack.updateAnimation(world, holder, slot, selected)}, unless it was stopped. */
    public static void item(Object stack, Object world, Object holder, int slot, boolean selected) {
        ItemStack item = (ItemStack) stack;
        World level = (World) world;
        Entity entity = (Entity) holder;
        Guard guard = Guard.get();
        if (guard == null || level == null || level.isRemote) {
            item.updateAnimation(level, entity, slot, selected);
            return;
        }
        if (guard.stoppedItem(item)) {
            return;
        }
        try {
            item.updateAnimation(level, entity, slot, selected);
        } catch (Throwable error) {
            String id = itemId(item);
            if (!Guard.stoppable(error) || !guard.stop(Guard.Kind.ITEM, item, id, dimension(level),
                    entity.posX, entity.posY, entity.posZ, error)) {
                throw Guard.rethrow(error);
            }
            LOG.warn("Stopped a broken item instead of crashing: {} ({})", id, Guard.cause(error));
        }
    }

    /** The world's dimension as an id ({@code minecraft:the_nether}). */
    static String dimension(World world) {
        return world.provider == null ? null : Guard.legacyDimension(world.provider.dimensionId);
    }

    /** The entity's name ({@code Pig}, {@code mod.Name}) as an id; a broken one may throw. */
    static String entityId(Entity entity) {
        try {
            return Guard.legacyId(EntityList.getEntityString(entity));
        } catch (Throwable e) {
            return Guard.legacyId(entity.getClass().getSimpleName());
        }
    }

    /** The block entity's saved id ({@code Chest}, {@code minecraft:chest}). */
    static String blockId(TileEntity entity) {
        try {
            NBTTagCompound tag = new NBTTagCompound();
            entity.writeToNBT(tag);
            return Guard.legacyId(tag.getString("id"));
        } catch (Throwable e) {
            return Guard.legacyId(entity.getClass().getSimpleName());
        }
    }

    /** The item's registry id ({@code minecraft:clock}). */
    static String itemId(ItemStack stack) {
        try {
            return Guard.legacyId(String.valueOf(Item.itemRegistry.getNameForObject(stack.getItem())));
        } catch (Throwable e) {
            return Guard.legacyId(stack.getItem() == null ? null : stack.getItem().getClass().getSimpleName());
        }
    }
}
