package to.fenek.skins.agent;

import to.fenek.skins.game.GuardSwaps;
import net.minecraft.entity.player.InventoryPlayer;
import net.minecraft.item.ItemStack;
import net.minecraft.util.ITickable;
import net.minecraft.world.World;

/**
 * What the guard swaps in the game with no loader ({@link GuardAgent}) in 1.13.2: in
 * threes, the game's method, the call in it and the hook it becomes. The world ticks things
 * as in 1.12.2, under other names.
 */
final class GuardTargets {
    private GuardTargets() {}

    /** Never called, only read: remapping the jar rewrites these calls to the released game's names. */
    @SuppressWarnings("ConstantConditions")
    static void targets(World world, ITickable tickable, InventoryPlayer inventory, ItemStack stack) {
        world.tickEntities();
        world.tickEntity(null);
        GuardSwaps.entity(null, null, null);
        world.tickEntities();
        tickable.tick();
        GuardSwaps.block(null, null);
        inventory.tick();
        stack.inventoryTick(null, null, 0, false);
        GuardSwaps.item(null, null, null, 0, false, null);
    }
}
