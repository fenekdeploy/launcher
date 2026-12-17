package to.fenek.link;

import java.util.ArrayList;
import java.util.List;
import java.util.Locale;
import java.util.Set;

/**
 * Who the server turns away with a hint, only where it knows for sure what a
 * player lacks: a vanilla game has no mods at all, and a game from Fenek names each of
 * its mods in the game's own mod list (`minecraft:mod_list`, 26.4 on). Any other game is
 * let in as always, and its loader judges it.
 */
final class Gate {
    /** The entry a game from Fenek puts in its mod list, before one entry per mod. */
    static final String FENEK = "fenek:launcher";
    static final String MOD_PREFIX = "fenek:mods/";

    private Gate() {}

    /** The mods the player lacks, in the server's order; empty when it lets them in. */
    static List<Need.Mod> missing(String brand, Set<String> entries, List<Need.Mod> need) {
        List<Need.Mod> out = new ArrayList<>();
        if (need.isEmpty()) return out;
        boolean vanilla = brand != null && "vanilla".equals(brand.trim().toLowerCase(Locale.ROOT));
        boolean fenek = entries.contains(FENEK);
        if (!vanilla && !fenek) return out;
        for (Need.Mod mod : need) {
            if (vanilla || !entries.contains(MOD_PREFIX + mod.id)) out.add(mod);
        }
        return out;
    }
}
