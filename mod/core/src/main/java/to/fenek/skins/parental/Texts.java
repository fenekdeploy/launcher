package to.fenek.skins.parental;

import to.fenek.skins.texts.Words;

/** The parental control's few words in the game, in the game's language ({@link Words}). */
public final class Texts {
    private Texts() {}

    /** "5 minutes left". */
    public static String fiveMinutesLeft(String code) {
        return Words.get(code, "parental.fiveMinutesLeft");
    }

    /** "1 minute left". */
    public static String oneMinuteLeft(String code) {
        return Words.get(code, "parental.oneMinuteLeft");
    }

    /** What a hidden link turns into: "[link hidden]". */
    public static String linkHidden(String code) {
        return Words.get(code, "parental.linkHidden");
    }

    /** What a scammer's line turns into: "Hidden: looks like a scam". */
    public static String scamHidden(String code) {
        return Words.get(code, "parental.scamHidden");
    }
}
