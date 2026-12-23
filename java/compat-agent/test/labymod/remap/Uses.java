package addon;

/**
 * An addon class that uses the game: LabyMod's remapped copy names the game's class and
 * members otherwise (GAME, FIELD, STATIC and METHOD stand for them), and nothing else.
 */
public class Uses {
    @Where("the start")
    public static String use(GAME game) {
        GAME other = new GAME();
        other.FIELD = "kept";
        Runnable later = () -> System.out.println(other.FIELD);
        later.run();
        return GAME.STATIC("text") + game.METHOD(1) + other.FIELD;
    }
}
