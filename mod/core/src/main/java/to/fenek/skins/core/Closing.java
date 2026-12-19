package to.fenek.skins.core;

/**
 * How long the game may take to close. From 26.1 the game ends itself 15 seconds after
 * closing starts, while the world may still be saving: on a slow phone that cut a save
 * short and wrote a crash report ("Client shutdown watchdog"). The game is given this
 * long instead.
 */
public final class Closing {
    public static final long SECONDS = 120;

    private Closing() {}
}
