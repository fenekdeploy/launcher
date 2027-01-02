package to.fenek.skins.game;

import java.util.function.Consumer;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.entity.TickableBlockEntity;

/**
 * The calls the agent's guard swaps in ({@code GuardTargets}), 1.14 to 1.16.5: each
 * takes what the game's call took and the object making it, and goes through
 * {@link GuardHooks} as the loaders' Mixins do. Forge's coremod for 1.14.2 to 1.16.4,
 * which have no Mixin, swaps in the same calls.
 */
public final class GuardSwaps {
    private GuardSwaps() {}

    /** {@code Level.guardEntityTick}'s {@code tick.accept(entity)}. */
    public static void entity(Consumer<?> tick, Object entity, Level level) {
        GuardHooks.entity(level, tick, entity);
    }

    /** {@code Level.tickBlockEntities}'s {@code tickable.tick()}. */
    public static void block(Object tickable, Level level) {
        TickableBlockEntity ticking = (TickableBlockEntity) tickable;
        if (!(tickable instanceof BlockEntity)) {
            ticking.tick();
            return;
        }
        BlockEntity entity = (BlockEntity) tickable;
        GuardHooks.block(level, entity.getBlockPos(),
            () -> String.valueOf(BlockEntityType.getKey(entity.getType())), ticking::tick);
    }

    /** {@code Inventory.tick}'s {@code stack.inventoryTick(level, holder, slot, selected)}. */
    public static void item(ItemStack stack, Level level, Entity holder, int slot, boolean selected,
            Inventory inventory) {
        GuardHooks.item(stack, level, holder, () -> stack.inventoryTick(level, holder, slot, selected));
    }
}
