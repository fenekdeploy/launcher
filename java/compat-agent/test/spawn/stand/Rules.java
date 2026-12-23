package stand;

/** Stands in for the game's rules class: the rule registered as the game does it. */
public final class Rules {
    enum Category { MISC }

    static int create(String name, Category category, int value, int lowest, int highest) {
        return value;
    }

    static final int SPAWN = create("spawnChunkRadius", Category.MISC, 2, 0, 32);

    public static void main(String[] args) {
        System.out.println("spawn " + SPAWN);
    }
}
