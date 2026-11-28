package to.fenek.skins.agent;

import to.fenek.skins.game.GuardSwaps;
import java.util.function.Consumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.TickableBlockEntity;

/**
 * What the guard swaps in the game with no loader ({@link GuardAgent}), 1.16 to
 * 1.16.5: in threes, the game's method, the call in it and the hook it becomes. The level
 * ticks each tickable block entity itself.
 */
final class GuardTargets {
    private GuardTargets() {}

    /** Never called: remapping the jar rewrites these calls to the released game's names. */
    @SuppressWarnings({"rawtypes", "unchecked", "ConstantConditions"})
    static void targets(Level level, Consumer tick, TickableBlockEntity tickable, Inventory inventory,
            ItemStack stack) {
        level.guardEntityTick(null, (Entity) null);
        tick.accept(null);
        GuardSwaps.entity(null, null, null);
        level.tickBlockEntities();
        tickable.tick();
        GuardSwaps.block(null, null);
        inventory.tick();
        stack.inventoryTick(null, null, 0, false);
        GuardSwaps.item(null, null, null, 0, false, null);
    }
}
