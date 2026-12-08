package to.fenek.skins.game;

import net.minecraft.resources.Identifier;
import to.fenek.skins.core.Decor;
import to.fenek.skins.core.DecorModel;

/** One cosmetic a player wears, ready to draw: its model and registered frames. */
public final class WornDecor {
    public final Decor decor;
    public final DecorModel model;
    final Identifier[] frames;

    WornDecor(Decor decor, DecorModel model, Identifier[] frames) {
        this.decor = decor;
        this.model = model;
        this.frames = frames;
    }

    /** The frame showing now. */
    public Identifier frame(long now) {
        return frames[decor.texture.frameAt(now)];
    }
}
