package to.fenek.skins.mixin;

import to.fenek.skins.game.GuardHooks;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityType;
import net.minecraft.world.level.block.entity.TickableBlockEntity;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * A block entity's tick through the guard, in fenekskins.guard.mixins.json: the
 * shape of 1.14 to 1.16.5, where the level ticks each tickable block entity itself.
 */
@Mixin(value = Level.class, priority = 500)
abstract class GuardBlockEntityMixin {
    @Redirect(method = "tickBlockEntities", at = @At(value = "INVOKE",
        target = "Lnet/minecraft/world/level/block/entity/TickableBlockEntity;tick()V"))
    private void fenekskins$guardBlock(TickableBlockEntity tickable) {
        BlockEntity entity = (BlockEntity) tickable;
        GuardHooks.block((Level) (Object) this, entity.getBlockPos(),
            () -> String.valueOf(BlockEntityType.getKey(entity.getType())), tickable::tick);
    }
}
