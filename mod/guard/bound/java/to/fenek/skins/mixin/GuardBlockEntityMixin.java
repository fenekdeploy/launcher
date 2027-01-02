package to.fenek.skins.mixin;

import to.fenek.skins.game.GuardHooks;
import net.minecraft.core.BlockPos;
import net.minecraft.world.level.Level;
import net.minecraft.world.level.block.entity.BlockEntity;
import net.minecraft.world.level.block.entity.BlockEntityTicker;
import net.minecraft.world.level.block.entity.TickingBlockEntity;
import net.minecraft.world.level.block.state.BlockState;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/**
 * A block entity's tick through the guard, in fenekskins.guard.mixins.json: the
 * shape of 1.17 on, where a chunk's bound ticker ticks it.
 */
@Mixin(targets = "net.minecraft.world.level.chunk.LevelChunk$BoundTickingBlockEntity", priority = 500)
abstract class GuardBlockEntityMixin {
    @Redirect(method = "tick", at = @At(value = "INVOKE",
        target = "Lnet/minecraft/world/level/block/entity/BlockEntityTicker;tick(Lnet/minecraft/world/level/Level;"
            + "Lnet/minecraft/core/BlockPos;Lnet/minecraft/world/level/block/state/BlockState;"
            + "Lnet/minecraft/world/level/block/entity/BlockEntity;)V"))
    @SuppressWarnings({"rawtypes", "unchecked"})
    private void fenekskins$guardBlock(BlockEntityTicker ticker, Level level, BlockPos pos, BlockState state,
            BlockEntity entity) {
        TickingBlockEntity ticking = (TickingBlockEntity) (Object) this;
        GuardHooks.block(level, pos, ticking::getType, () -> ticker.tick(level, pos, state, entity));
    }
}
