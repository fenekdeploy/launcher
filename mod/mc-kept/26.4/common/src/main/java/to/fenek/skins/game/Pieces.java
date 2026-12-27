package to.fenek.skins.game;

import java.util.Optional;
import java.util.function.Consumer;
import net.minecraft.network.chat.Component;

/** The pieces of a line as the game draws them: from 26.4 it reads a line up to a set number of pieces. */
final class Pieces {
    private Pieces() {}

    static void each(Component line, Consumer<String> to) {
        line.visitWithoutResult(piece -> {
            to.accept(piece);
            return Optional.empty();
        });
    }
}
