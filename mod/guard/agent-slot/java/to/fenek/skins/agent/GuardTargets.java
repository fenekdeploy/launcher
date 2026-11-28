package to.fenek.skins.agent;

import to.fenek.skins.game.GuardSwaps;
import java.util.function.Consumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.TickingBlockEntity;

/**
 * What the guard swaps in the game with no loader ({@link GuardAgent}), 1.21.5
 * on: in threes, the game's method, the call in it and the hook it becomes.
 */
final class GuardTargets {
    private GuardTargets() {}

    /** Never called, only read: remapping the jar rewrites these calls to the released game's names. */
    @SuppressWarnings({"rawtypes", "unchecked", "ConstantConditions"})
    static void targets(Level level, Consumer tick, TickingBlockEntity ticking, BlockEntityTicker ticker,
            Inventory inventory, ItemStack stack) {
        level.guardEntityTick(null, (Entity) null);
        tick.accept(null);
        GuardSwaps.entity(null, null, null);
        ticking.tick();
        ticker.tick(null, null, null, (BlockEntity) null);
        GuardSwaps.block(null, null, null, null, null, null);
        inventory.tick();
        stack.inventoryTick(null, null, (EquipmentSlot) null);
        GuardSwaps.item(null, null, null, null, null);
    }
}
