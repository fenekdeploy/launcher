package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

class LooksTest {
    @Test
    void theLauncherNamesThePartsToLeaveOut() {
        assertArrayEquals(new boolean[] {false, false, false}, Looks.read(null));
        assertArrayEquals(new boolean[] {false, false, false}, Looks.read("hat,,cape wings"));
        assertArrayEquals(new boolean[] {true, false, true}, Looks.read("cape, Decor"));
        assertArrayEquals(new boolean[] {true, true, true}, Looks.read("all"));
    }

    @Test
    void aFailedPartIsOffAndTheOthersStay() {
        int[] drawn = {0};
        assertTrue(Looks.draw(Looks.Part.GLOW, () -> drawn[0]++));
        // An error of a mod built for another game version is a LinkageError.
        assertFalse(Looks.draw(Looks.Part.GLOW, () -> {
            throw new NoSuchMethodError("x");
        }));
        assertFalse(Looks.draw(Looks.Part.GLOW, () -> drawn[0]++));
        assertTrue(Looks.draw(Looks.Part.CAPE, () -> drawn[0]++));
        assertTrue(drawn[0] == 2);
    }
}
