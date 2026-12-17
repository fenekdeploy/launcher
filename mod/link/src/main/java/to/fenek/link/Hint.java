package to.fenek.link;

import java.util.List;

/** The words a player sees when the server turns them away for missing mods. */
final class Hint {
    /** Names shown before "and N more". */
    static final int SHOWN = 2;
    private static final String SITE = "fenek.to/play/";

    private Hint() {}

    static String text(String language, List<Need.Mod> missing, String play) {
        String mods;
        if (missing.size() == 1) {
            mods = missing.get(0).name;
        } else if (missing.size() <= SHOWN + 1) {
            mods = Words.get(language, "link.two")
                    .replace("{first}", joined(missing, missing.size() - 1))
                    .replace("{last}", missing.get(missing.size() - 1).name);
        } else {
            mods = Words.get(language, "link.more")
                    .replace("{first}", joined(missing, SHOWN))
                    .replace("{count}", String.valueOf(missing.size() - SHOWN));
        }
        String key = missing.size() == 1 ? "link.missingOne" : "link.missing";
        return Words.get(language, key).replace("{link}", SITE + play).replace("{mods}", mods);
    }

    private static String joined(List<Need.Mod> mods, int count) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < count; i++) {
            if (i > 0) out.append(", ");
            out.append(mods.get(i).name);
        }
        return out.toString();
    }
}
