package to.fenek.skins.mixin;

import to.fenek.skins.game.GuardHooks;
import net.minecraft.world.entity.Entity;
import net.minecraft.world.entity.player.Inventory;
import net.minecraft.world.item.ItemStack;
import net.minecraft.world.level.Level;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * An inventory item's tick through the guard, in fenekskins.guard.mixins.json: the
 * shape of 1.14 to 1.21.4, where an item ticks with its slot number and whether it is held.
 */
@Mixin(value = Inventory.class, priority = 500)
abstract class GuardItemMixin {
    @Redirect(method = "tick", at = @At(value = "INVOKE",
        target = "Lnet/minecraft/world/item/ItemStack;inventoryTick(Lnet/minecraft/world/level/Level;"
            + "Lnet/minecraft/world/entity/Entity;IZ)V"))
    private void fenekskins$guardItem(ItemStack stack, Level level, Entity holder, int slot, boolean selected) {
        GuardHooks.item(stack, level, holder, () -> stack.inventoryTick(level, holder, slot, selected));
    }
}
