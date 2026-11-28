package to.fenek.skins.touch;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.util.Arrays;
import org.junit.jupiter.api.Test;

class SlotsTest {
    /** A container screen with the fields the game's has, in no particular order. */
    static class Screen {
        protected int titleLabelX = 8;
        protected int quickCraftingButton;
        protected int topPos;
        protected int imageWidth = 176;
        protected int inventoryLabelY;
        protected int leftPos;
        protected int imageHeight = 166;
        protected int titleLabelY = 6;
        protected static int SLOT_SIZE = 18;
        protected long snapbackTime = 400;

        Screen(int width, int height, boolean book) {
            leftPos = (width - imageWidth) / 2 + (book ? Slots.BOOK : 0);
            topPos = (height - imageHeight) / 2;
            inventoryLabelY = imageHeight - 94;
        }
    }

    /** Something else open at the same time. */
    static class Other {}

    @Test
    void theSlotsAreSaidWhereTheGameDrawsThem() {
        Screen screen = new Screen(427, 240, false);
        assertEquals("427 240 133 54 151 54", Slots.line(screen, Screen.class, new int[] {427, 240}, new int[] {8, 17, 26, 17}));
        Screen book = new Screen(427, 240, true);
        assertEquals("427 240 210 54", Slots.line(book, Screen.class, new int[] {427, 240}, new int[] {8, 17}));
    }

    @Test
    void anUnsureOrStrangeAnswerSaysNothing() {
        Screen screen = new Screen(427, 240, false);
        int[] gui = {427, 240};
        int[] one = {8, 17};
        assertNull(Slots.line(null, Screen.class, gui, one));
        assertNull(Slots.line(new Other(), Screen.class, gui, one));
        assertNull(Slots.line(screen, null, gui, one));
        assertNull(Slots.line(screen, Screen.class, null, one));
        assertNull(Slots.line(screen, Screen.class, new int[] {427}, one));
        assertNull(Slots.line(screen, Screen.class, new int[] {0, 240}, one));
        assertNull(Slots.line(screen, Screen.class, new int[] {427, -5}, one));
        assertNull(Slots.line(screen, Screen.class, gui, null));
        assertNull(Slots.line(screen, Screen.class, gui, new int[] {8}));
        assertNull(Slots.line(screen, Screen.class, gui, new int[0]));
        // A slot off the screen is left out; with none left, nothing is said.
        assertNull(Slots.line(screen, Screen.class, gui, new int[] {9000, 17}));
        assertEquals("427 240 133 54", Slots.line(screen, Screen.class, gui, new int[] {8, 17, -500, 0}));
        // A picture moved somewhere the game would not put it is not guessed at.
        screen.leftPos = 3;
        assertNull(Slots.line(screen, Screen.class, gui, one));
    }

    @Test
    void twoFittingPlacesAreNotGuessedBetween() {
        // Two pairs of sizes that both fit, giving different corners.
        assertNull(Slots.origin(Arrays.asList(176, 166, 125, 37, 200, 120, 113, 60), 427, 240));
        // The same corner found twice is still one answer.
        assertArrayEquals(new int[] {125, 37}, Slots.origin(Arrays.asList(176, 166, 125, 37, 125), 427, 240));
        assertNull(Slots.origin(Arrays.asList(8, 6, 0, 0), 427, 240));
    }

    @Test
    void manySlotsAreCut() {
        Screen screen = new Screen(427, 240, false);
        int[] local = new int[2000];
        String line = Slots.line(screen, Screen.class, new int[] {427, 240}, local);
        assertEquals(2 + 2 * Slots.MOST, line.split(" ").length);
    }
}
