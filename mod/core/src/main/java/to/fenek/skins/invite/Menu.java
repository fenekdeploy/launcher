package to.fenek.skins.invite;

import to.fenek.skins.shot.Shots;
import to.fenek.skins.texts.Words;

/**
 * The buttons in the game's own menus that open "Invite friends" in the launcher: in
 * the pause menu and on the "Open to LAN" screen. The launcher names the ones it wants in
 * {@code -Dfenekskins.menu} ({@code pause}, {@code lan}, with a comma between them); a launcher
 * that cannot answer them names none. They are shown only in the player's own world, and only
 * where the door can open.
 */
public final class Menu {
    public static final String PROPERTY = "fenekskins.menu";
    public static final String PAUSE = "pause";
    public static final String LAN = "lan";

    /** How a button's words change, from any thread. */
    public interface Label {
        void say(String text);
    }

    private Menu() {}

    /** Whether this button is to be on its screen now. */
    public static boolean shown(String button) {
        return wanted(button) && Invite.playable();
    }

    private static boolean wanted(String button) {
        return named(System.getProperty(PROPERTY), button);
    }

    static boolean named(String wanted, String button) {
        if (wanted == null) {
            return false;
        }
        for (String word : wanted.split(",", 8)) {
            if (word.equals(button)) {
                return true;
            }
        }
        return false;
    }

    /** The button's words in the game's language. */
    public static String text(String button, String lang) {
        return Words.get(lang, LAN.equals(button) ? "invite.internet" : "invite.friends");
    }

    /** A press: the launcher comes to the front with the window; the button says so if it does not. */
    public static void press(String lang, final Label label) {
        Shots.invite(lang, new Shots.Chat() {
            @Override
            public void say(String text) {
                label.say(text);
            }
        });
    }
}
