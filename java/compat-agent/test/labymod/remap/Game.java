package net.minecraft.client;

/** The same class of the game by the names the running game has. */
public class Game {
    public String label;

    public static String echo(String s) {
        return s;
    }

    public String name(int i) {
        return label + i;
    }
}
