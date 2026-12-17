package to.fenek.skins.core;

import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.regex.Pattern;

/**
 * The mods the game runs with, as its loader names them, for the game's own mod list
 * (`minecraft:mod_list`, 26.4 on) that a server reads when the player joins: a
 * Fenek Link server tells a Fenek player which of its mods they lack. Only ids and
 * versions, the loader's own; a loader's entry point fills it once.
 */
public final class LoadedMods {
    /** As a mod id goes into an identifier's path, and as Fenek Link reads it. */
    private static final Pattern ID = Pattern.compile("[a-z0-9_.-]{1,64}");
    /** The game takes up to 8192 entries; one is the launcher's own. */
    static final int MAX = 4096;
    private static volatile Map<String, String> mods = Collections.emptyMap();

    private LoadedMods() {}

    /** The loader's mods as id and version, each id once; ids not fit for a list are left out. */
    public static void set(Map<String, String> loaded) {
        Map<String, String> kept = new LinkedHashMap<String, String>();
        for (Map.Entry<String, String> mod : loaded.entrySet()) {
            if (kept.size() >= MAX) break;
            String id = mod.getKey();
            if (id == null || !ID.matcher(id).matches()) continue;
            kept.put(id, version(mod.getValue()));
        }
        mods = Collections.unmodifiableMap(kept);
    }

    /** The ids and versions to name, in the loader's order; empty before a loader filled it. */
    public static List<String[]> entries() {
        List<String[]> out = new ArrayList<String[]>();
        for (Map.Entry<String, String> mod : mods.entrySet()) {
            out.add(new String[] {mod.getKey(), mod.getValue()});
        }
        return out;
    }

    /** Printable, at most 64 characters, or `unknown`. */
    static String version(String version) {
        if (version == null || version.isEmpty() || version.length() > 64) return "unknown";
        for (int i = 0; i < version.length(); i++) {
            char c = version.charAt(i);
            if (c < ' ' || c > '~') return "unknown";
        }
        return version;
    }
}
