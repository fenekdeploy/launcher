package to.fenek.skins.mixin;

import to.fenek.skins.game.GuardHooks;
import java.util.function.Consumer;
import net.minecraft.world.level.Level;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.Redirect;

/** An entity's tick through the guard: in fenekskins.guard.mixins.json. */
@Mixin(value = Level.class, priority = 500)
abstract class GuardEntityMixin {
    @Redirect(method = "guardEntityTick",
        at = @At(value = "INVOKE", target = "Ljava/util/function/Consumer;accept(Ljava/lang/Object;)V"))
    private void fenekskins$guardEntity(Consumer<?> tick, Object entity) {
        GuardHooks.entity((Level) (Object) this, tick, entity);
    }
}
