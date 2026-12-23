package addon;

import java.lang.annotation.Retention;
import java.lang.annotation.RetentionPolicy;

/** Stands in for a mixin's annotations, which say where its code goes in the game. */
@Retention(RetentionPolicy.RUNTIME)
public @interface Where {
    String value();
}
