package to.fenek.skins.agent;

import java.util.ArrayList;
import java.util.function.Consumer;

/** Targets only a nested class can name: a method of its superclass's own, through super. */
final class NestedTargets {
    private NestedTargets() {}

    static void hook(Consumer<Object> consumer, Object value, Object list) {}

    @SuppressWarnings("serial")
    abstract static class Inside extends ArrayList<Object> {
        void targets(Consumer<Object> consumer) {
            super.clear();
            consumer.accept(null);
            hook(null, null, null);
        }
    }
}
