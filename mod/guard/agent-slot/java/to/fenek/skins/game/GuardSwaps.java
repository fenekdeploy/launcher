package to.fenek.skins.game;

import java.util.function.Consumer;
import net.minecraft.core.BlockPos;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.EquipmentSlot;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.TickingBlockEntity;
import net.minecraft.world.level.block.state.BlockState;

/**
 * The calls the agent's guard swaps in ({@code GuardTargets}), 1.21.5 on: each
 * takes what the game's call took and the object making it, and goes through
 * {@link GuardHooks} as the loaders' Mixins do.
 */
public final class GuardSwaps {
    private GuardSwaps() {}

    /** {@code Level.guardEntityTick}'s {@code tick.accept(entity)}. */
    public static void entity(Consumer<?> tick, Object entity, Level level) {
        GuardHooks.entity(level, tick, entity);
    }

    /** The chunk's bound ticker's {@code ticker.tick(level, pos, state, entity)}. */
    @SuppressWarnings({"rawtypes", "unchecked"})
    public static void block(BlockEntityTicker ticker, Level level, BlockPos pos, BlockState state, BlockEntity entity,
            Object ticking) {
        GuardHooks.block(level, pos, ((TickingBlockEntity) ticking)::getType,
            () -> ticker.tick(level, pos, state, entity));
    }

    /** {@code Inventory.tick}'s {@code stack.inventoryTick(level, holder, slot)}. */
    public static void item(ItemStack stack, Level level, Entity holder, EquipmentSlot slot, Inventory inventory) {
        GuardHooks.item(stack, level, holder, () -> stack.inventoryTick(level, holder, slot));
    }
}
