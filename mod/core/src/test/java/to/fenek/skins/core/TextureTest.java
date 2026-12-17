package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotEquals;

import to.fenek.skins.core.Rules.Kind;
import org.junit.jupiter.api.Test;

class TextureTest {
    private static final String HASH = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    @Test
    void onePngWornAsSkinAndCapeIsRegisteredTwice() {
        // 64×64 is one frame as a skin and two as a cape: one key would hand the cape the
        // skin's single frame.
        Texture skin = new Texture(Kind.SKIN, HASH, 64, 64, Rules.frames(Kind.SKIN, 64, 64), new int[0], false);
        Texture cape = new Texture(Kind.CAPE, HASH, 64, 64, Rules.frames(Kind.CAPE, 64, 64), new int[] {100}, false);
        assertEquals(1, skin.frames);
        assertEquals(2, cape.frames);
        assertNotEquals(skin.key(), cape.key());
        assertEquals(skin.key(), new Texture(Kind.SKIN, HASH, 64, 64, 1, new int[0], true).key());
    }
}
