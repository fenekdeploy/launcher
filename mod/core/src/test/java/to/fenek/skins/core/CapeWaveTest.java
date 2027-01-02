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

    @Test
    void aStraightCapeIsTheGamesOwnBox() {
        int[] count = {0};
        float[] low = {99f, 99f, 99f};
        float[] high = {-99f, -99f, -99f};
        CapeWave.faces(new float[CapeWave.ROWS], (xyz, uv, normal) -> {
            count[0]++;
            for (int k = 0; k < 4; k++) {
                for (int axis = 0; axis < 3; axis++) {
                    low[axis] = Math.min(low[axis], xyz[k * 3 + axis]);
                    high[axis] = Math.max(high[axis], xyz[k * 3 + axis]);
                }
                if (normal[2] == -1f) {
                    // The front's pixels: columns 1 to 11 from the left, a row below the box's top.
                    assertEquals((1f + 5f + xyz[k * 3]) / 64f, uv[k * 2], 1e-5);
                    assertEquals((1f + xyz[k * 3 + 1]) / 32f, uv[k * 2 + 1], 1e-5);
                    assertEquals(-1f, xyz[k * 3 + 2], 1e-5);
                }
            }
        });
        assertEquals(CapeWave.ROWS * 5 + 1, count[0]);
        assertArrayEquals(new float[] {-5f, 0f, -1f}, low, 1e-4f);
        assertArrayEquals(new float[] {5f, 16f, 0f}, high, 1e-4f);
    }

    @Test
    void theStripsHangTogetherHoweverTheyBend() {
        float[] bends = new float[CapeWave.ROWS];
        CapeWave.bends(1f, 0f, 31.7f, bends);
        // The back's lower corners of a strip are the next one's upper corners.
        java.util.List<float[]> backs = new java.util.ArrayList<>();
        CapeWave.faces(bends, (xyz, uv, normal) -> {
            assertEquals(1.0, Math.sqrt(normal[0] * normal[0] + normal[1] * normal[1] + normal[2] * normal[2]), 1e-4);
            if (uv[2] == 12f / 64f) {
                backs.add(xyz);
            }
        });
        assertEquals(CapeWave.ROWS, backs.size());
        for (int row = 1; row < backs.size(); row++) {
            float[] above = backs.get(row - 1);
            float[] below = backs.get(row);
            assertEquals(above[10], below[1], 1e-4, "row " + row);
            assertEquals(above[11], below[2], 1e-4, "row " + row);
        }
    }
}
