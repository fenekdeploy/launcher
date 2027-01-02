package org.spongepowered.asm.mixin.injection;

public @interface Slice {
    At from() default @At("HEAD");

    At to() default @At("TAIL");
}
