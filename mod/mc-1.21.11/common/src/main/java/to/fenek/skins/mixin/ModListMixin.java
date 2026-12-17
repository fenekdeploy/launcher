package to.fenek.skins.mixin;

import net.minecraft.client.Minecraft;
import org.spongepowered.asm.mixin.Mixin;

/**
 * The game's own mod list comes with 26.4 (`mc-kept/26.4/screen` fills it); these
 * releases have none, so the class the shared mixin config names is empty here.
 */
@Mixin(Minecraft.class)
abstract class ModListMixin {}
