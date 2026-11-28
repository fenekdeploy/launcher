package to.fenek.skins.agent;

import to.fenek.skins.game.GuardSwaps;
import net.minecraft.entity.player.InventoryPlayer;
import net.minecraft.item.ItemStack;
import net.minecraft.tileentity.TileEntity;
import net.minecraft.world.World;

/**
 * What the guard swaps in the game with no loader ({@link GuardAgent}), 1.7.10,
 * where a block entity ticks through its own {@code updateEntity}: in threes, the game's
 * method, the call in it and the hook it becomes, as the Forge jar's coremod swaps them.
 */
final class GuardTargets {
    private GuardTargets() {}

    /** Never called, only read: remapping the jar rewrites these calls to the released game's names. */
    @SuppressWarnings("ConstantConditions")
    static void targets(World world, TileEntity tile, InventoryPlayer inventory, ItemStack stack) {
        world.updateEntities();
        world.updateEntity(null);
        GuardSwaps.entity(null, null, null);
        world.updateEntities();
        tile.updateEntity();
        GuardSwaps.block(null, null);
        inventory.decrementAnimations();
        stack.updateAnimation(null, null, 0, false);
        GuardSwaps.item(null, null, null, 0, false, null);
    }
}
