package to.fenek.skins.mixin;

import com.mojang.blaze3d.platform.ClientShutdownWatchdog;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.injection.Constant;
import org.spongepowered.asm.mixin.injection.ModifyConstant;
import to.fenek.skins.core.Closing;

/** The world has {@link Closing#SECONDS} to save while the game closes, not 15 seconds. */
@Mixin(ClientShutdownWatchdog.class)
abstract class ClientShutdownWatchdogMixin {
    @ModifyConstant(method = "<clinit>", constant = @Constant(longValue = 15L), require = 0)
    private static long fenekskins$closing(long seconds) {
        return Math.max(seconds, Closing.SECONDS);
    }
}
