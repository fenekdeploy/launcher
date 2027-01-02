package org.spongepowered.asm.mixin.injection;

public @interface At {
    String value();

    int ordinal() default -1;
}
