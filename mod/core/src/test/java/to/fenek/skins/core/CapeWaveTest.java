package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertTrue;

import org.junit.jupiter.api.Test;

class CapeWaveTest {
    @Test
    void theTopStripHangsAsTheGameTurnsIt() {
        float[] bends = new float[CapeWave.ROWS];
        CapeWave.bends(1f, 40f, 123.4f, bends);
        assertEquals(0f, bends[0]);
    }

    @Test
    void everyBendStaysSmall() {
        float[] bends = new float[CapeWave.ROWS];
        float[][] inputs = {
            {0f, 0f, 0f}, {1f, 90f, 5000f}, {5f, 1e9f, -3f}, {-2f, -50f, 1e30f},
            {Float.NaN, Float.NaN, Float.NaN}, {Float.POSITIVE_INFINITY, Float.NEGATIVE_INFINITY, Float.POSITIVE_INFINITY},
        };
        for (float[] in : inputs) {
            CapeWave.bends(in[0], in[1], in[2], bends);
            for (float bend : bends) {
                assertTrue(Math.abs(bend) <= CapeWave.MAX_BEND, "bend " + bend);
                assertTrue(!Float.isNaN(bend));
            }
        }
    }

    @Test
    void theSameMomentBendsTheSame() {
        float[] a = new float[CapeWave.ROWS];
        float[] b = new float[CapeWave.ROWS];
        CapeWave.bends(0.5f, 20f, 77.25f, a);
        CapeWave.bends(0.5f, 20f, 77.25f, b);
        assertArrayEquals(a, b);
    }

    @Test
    void runningWavesMoreThanStandingStill() {
        float still = 0;
        float running = 0;
        float[] bends = new float[CapeWave.ROWS];
        for (int t = 0; t < 200; t++) {
            CapeWave.bends(0f, 0f, t, bends);
            still += spread(bends);
            CapeWave.bends(1f, 0f, t, bends);
            running += spread(bends);
        }
        assertTrue(running > still * 2, still + " " + running);
    }

    private static float spread(float[] bends) {
        float min = Float.MAX_VALUE;
        float max = -Float.MAX_VALUE;
        for (int i = 1; i < bends.length; i++) {
            min = Math.min(min, bends[i]);
            max = Math.max(max, bends[i]);
        }
        return max - min;
    }
}
