package to.fenek.skins.game;

import to.fenek.skins.guard.Guard;
import net.minecraft.item.Item;
import net.minecraft.item.ItemStack;
import net.minecraft.tileentity.TileEntity;
import net.minecraft.util.ITickable;
import net.minecraft.util.math.BlockPos;
import net.minecraft.world.World;

/**
 * What {@code GuardHooks} needs in 1.9.4 to 1.12.2 with no loader: the Forge jar's
 * {@code GuardGame}, but for the dimension, whose number is Forge's own there.
 */
final class GuardGame {
    private GuardGame() {}

    /** The block entity's own tick. */
    static void tick(Object tickable) {
        ((ITickable) tickable).update();
    }

    /** Where the block entity is: x, y and z, or null. */
    static int[] at(TileEntity entity) {
        BlockPos pos = entity.getPos();
        return pos == null ? null : new int[] {pos.getX(), pos.getY(), pos.getZ()};
    }

    /** The item's registry id ({@code minecraft:clock}). */
    static String itemId(ItemStack stack) {
        return String.valueOf(Item.REGISTRY.getNameForObject(stack.getItem()));
    }

    /** The world's dimension as an id ({@code minecraft:the_nether}). */
    static String dimension(World world) {
        return world.provider == null ? null : Guard.legacyDimension(world.provider.getDimensionType().getId());
    }
}
