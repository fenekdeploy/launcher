package to.fenek.skins.game;

/**
 * The calls the agent's guard swaps in ({@code GuardTargets}) in 1.7.10 to 1.12.2
 * with no loader: each takes what the game's call took and the object making it, and goes
 * through the Forge jar's {@link GuardHooks}, which the coremod calls there. The game's
 * objects come as {@code Object}, as there.
 */
public final class GuardSwaps {
    private GuardSwaps() {}

    /** {@code World.updateEntities}'s {@code world.updateEntity(entity)}. */
    public static void entity(Object world, Object entity, Object self) {
        GuardHooks.entity(world, entity);
    }

    /** {@code World.updateEntities}'s tick of a block entity. */
    public static void block(Object tickable, Object world) {
        GuardHooks.block(tickable);
    }

    /** {@code InventoryPlayer.decrementAnimations}'s {@code stack.updateAnimation(world, holder, slot, selected)}. */
    public static void item(Object stack, Object world, Object holder, int slot, boolean selected, Object inventory) {
        GuardHooks.item(stack, world, holder, slot, selected);
    }
}
