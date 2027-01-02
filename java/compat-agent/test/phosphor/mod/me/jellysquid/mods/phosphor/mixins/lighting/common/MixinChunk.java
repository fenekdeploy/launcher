package me.jellysquid.mods.phosphor.mixins.lighting.common;

import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;
import org.spongepowered.asm.mixin.injection.Redirect;
import org.spongepowered.asm.mixin.injection.Slice;

public abstract class MixinChunk {
    public static class Vanilla {
        @Deprecated
        @ModifyVariable(
                method = {"setBlockState"},
                at = @At(value = "STORE", ordinal = 1),
                index = 13,
                name = "flag",
                slice = @Slice(from = @At(value = "FIELD", ordinal = 1), to = @At("INVOKE")),
                allow = 1)
        public boolean changed(boolean flag) {
            return false;
        }

        @Redirect(slice = @Slice(from = @At("FIELD")))
        public void redirected() {}
    }
}
