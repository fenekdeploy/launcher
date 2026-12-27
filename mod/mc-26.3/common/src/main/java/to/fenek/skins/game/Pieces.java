package to.fenek.skins.game;

import java.util.Optional;
import java.util.function.Consumer;
import net.minecraft.network.chat.Component;

/** The pieces of a line as the game draws them; 26.4 on have their own (mc-kept/26.4/common). */
final class Pieces {
    private Pieces() {}

    static void each(Component line, Consumer<String> to) {
        line.visit(piece -> {
            to.accept(piece);
            return Optional.empty();
        });
    }
}
