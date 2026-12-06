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

    private static float clamp(float value, float min, float max) {
        return value < min ? min : value > max ? max : value;
    }
}
