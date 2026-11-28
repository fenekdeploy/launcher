package to.fenek.skins.agent;

import to.fenek.skins.game.GuardSwaps;
import net.minecraft.entity.player.InventoryPlayer;
import net.minecraft.item.ItemStack;
import net.minecraft.util.ITickable;
import net.minecraft.world.World;

/**
 * What the guard swaps in the game with no loader ({@link GuardAgent}), 1.8.9 to
 * 1.12.2, where a block entity ticks through {@code ITickable}: in threes, the game's
 * method, the call in it and the hook it becomes, as the Forge jar's coremod swaps them.
 */
final class GuardTargets {
    private GuardTargets() {}

    /** Never called, only read: remapping the jar rewrites these calls to the released game's names. */
    @SuppressWarnings("ConstantConditions")
    static void targets(World world, ITickable tickable, InventoryPlayer inventory, ItemStack stack) {
        world.updateEntities();
        world.updateEntity(null);
        GuardSwaps.entity(null, null, null);
        world.updateEntities();
        tickable.update();
        GuardSwaps.block(null, null);
        inventory.decrementAnimations();
        stack.updateAnimation(null, null, 0, false);
        GuardSwaps.item(null, null, null, 0, false, null);
    }
}
