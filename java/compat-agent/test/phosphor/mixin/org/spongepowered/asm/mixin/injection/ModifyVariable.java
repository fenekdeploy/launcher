package org.spongepowered.asm.mixin.injection;

import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

@Retention(RetentionPolicy.RUNTIME)
public @interface ModifyVariable {
    String[] method();

    At at();

    Slice slice() default @Slice(from = @At("NONE"));

    int index() default -1;

    String[] name() default {};

    int allow() default -1;
}
