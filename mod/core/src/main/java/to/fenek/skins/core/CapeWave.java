package to.fenek.skins.core;

/**
 * How a cape bends as it waves: the game draws it as one stiff board, the mod as
 * {@link #ROWS} strips one under another, each turned a little from the one above. The bend
 * is a function of the moment and the player's movement only, so it needs nothing kept
 * between frames and every player sees the same cape.
 */
public final class CapeWave {
    private CapeWave() {}

    /** Strips of a cape: one per row of its 16 rows of pixels. */
    public static final int ROWS = 16;
    /** The largest turn between two strips, in degrees. */
    public static final float MAX_BEND = 6f;

    /**
     * Fills {@code bends} with the turn of each strip from the one above it, in degrees
     * about the cape's width (positive lifts it backwards). Strip 0 hangs from the
     * shoulders as the game turns the whole cape, so its turn is 0.
     *
     * @param walk how fast the player walks, 0 (still) to 1 (running), as the game counts it
     * @param flap the game's own lift of the whole cape in degrees, which grows with speed
     * @param ticks the player's age in game ticks with the frame's fraction
     */
    public static void bends(float walk, float flap, float ticks, float[] bends) {
        float speed = clamp(Float.isNaN(walk) ? 0f : walk, 0f, 1f);
        float lift = clamp(Float.isNaN(flap) ? 0f : flap, 0f, 90f);
        float time = Float.isNaN(ticks) || Float.isInfinite(ticks) ? 0f : ticks % 100_000f;
        float amplitude = 0.6f + 3f * speed;
        float pace = 0.15f + 0.25f * speed;
        // Moving, the cloth curls back a little along its length; lifted high by the
        // game, its lower end falls back under its own weight.
        float curl = 1.2f * speed - 0.015f * lift;
        for (int i = 0; i < bends.length; i++) {
            if (i == 0) {
                bends[i] = 0f;
                continue;
            }
            float wave = amplitude * (float) Math.sin(time * pace - i * 0.55f);
            bends[i] = clamp(wave + curl, -MAX_BEND, MAX_BEND);
        }
    }

    /** Takes the cape's faces one by one. */
    public interface Faces {
        /**
         * @param xyz four corners in the cape part's own space: pixels, y down
         * @param uv the corners' places in the texture, 0 to 1
         * @param normal the face's direction, y down
         */
        void face(float[] xyz, float[] uv, float[] normal);
    }

    /** The cape's box, 10 by 16 by 1, in its 64 by 32 texture. */
    private static final float[] X = {-5f, 5f};
    private static final float[] Z = {-1f, 0f};
    /**
     * The sides of a one-row box as the game's own box lays them out: the direction, the four
     * corners (each an x, a y and a z, 0 the smaller) and the texture's columns and rows from
     * the strip's own row.
     */
    private static final int[][] SIDES = {
        {0, -1, 0, 1, 0, 1, 0, 0, 1, 0, 0, 0, 1, 0, 0, 1, 0, 11, 1},
        {-1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0, 1, 0, 0, 1, 1, 2},
        {0, 0, -1, 1, 0, 0, 0, 0, 0, 0, 1, 0, 1, 1, 0, 1, 1, 11, 2},
        {1, 0, 0, 1, 0, 1, 1, 0, 0, 1, 1, 0, 1, 1, 1, 11, 1, 12, 2},
        {0, 0, 1, 0, 0, 1, 1, 0, 1, 1, 1, 1, 0, 1, 1, 12, 1, 22, 2},
    };
    /** The hem, the last strip's lower face. */
    private static final int[] HEM = {0, 1, 0, 1, 1, 0, 0, 1, 0, 0, 1, 1, 1, 1, 1, 11, 1, 21, 0};

    /**
     * The cape's faces with these bends, for releases whose own model parts can't be cut into
     * strips: strip after strip, each hanging from the last one's lower edge.
     */
    public static void faces(float[] bends, Faces out) {
        double turn = 0;
        float y = 0f;
        float z = 0f;
        for (int row = 0; row < bends.length; row++) {
            if (row > 0) {
                y += (float) Math.cos(turn);
                z += (float) Math.sin(turn);
            }
            turn += Math.toRadians(bends[row]);
            float cos = (float) Math.cos(turn);
            float sin = (float) Math.sin(turn);
            for (int[] side : SIDES) {
                face(side, row, y, z, cos, sin, out);
            }
            if (row == bends.length - 1) {
                face(HEM, 0, y, z, cos, sin, out);
            }
        }
    }

    private static void face(int[] side, int row, float y, float z, float cos, float sin, Faces out) {
        float[] xyz = new float[12];
        for (int k = 0; k < 4; k++) {
            float down = side[4 + k * 3];
            float back = Z[side[5 + k * 3]];
            xyz[k * 3] = X[side[3 + k * 3]];
            xyz[k * 3 + 1] = y + down * cos - back * sin;
            xyz[k * 3 + 2] = z + down * sin + back * cos;
        }
        float left = side[15] / 64f;
        float top = (side[16] + row) / 32f;
        float right = side[17] / 64f;
        float bottom = (side[18] + row) / 32f;
        out.face(xyz, new float[] {right, top, left, top, left, bottom, right, bottom},
                new float[] {side[0], side[1] * cos - side[2] * sin, side[1] * sin + side[2] * cos});
    }

    private static float clamp(float value, float min, float max) {
        return value < min ? min : value > max ? max : value;
    }
}
