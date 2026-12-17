package to.fenek.link;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.regex.Pattern;

/**
 * What the server catalog answers a sent list: whether the pack of this very list
 * is made, the mods a player cannot join without (by the list's ids and the catalog's
 * names), and the name of the server's play link. Kept only in its shape and bounds.
 */
final class Need {
    private static final Pattern ID = Pattern.compile("[a-z0-9_.-]{1,64}");
    private static final Pattern PLAY = Pattern.compile("[a-z0-9-]{1,63}");

    /** One mod a player needs. */
    static final class Mod {
        final String id;
        final String name;

        Mod(String id, String name) {
            this.id = id;
            this.name = name;
        }
    }

    final boolean ready;
    final List<Mod> mods;
    final String play;

    Need(boolean ready, List<Mod> mods, String play) {
        this.ready = ready;
        this.mods = Collections.unmodifiableList(mods);
        this.play = play;
    }

    /** The answer read, or null when it is not one the catalog gives. */
    static Need read(String answer) {
        try {
            JsonElement parsed = new JsonParser().parse(answer);
            if (!parsed.isJsonObject()) return null;
            JsonObject object = parsed.getAsJsonObject();
            JsonElement ready = object.get("ready");
            JsonElement play = object.get("play");
            JsonElement need = object.get("need");
            if (ready == null || !ready.isJsonPrimitive() || !ready.getAsJsonPrimitive().isBoolean()) return null;
            if (play == null || !play.isJsonPrimitive() || !play.getAsJsonPrimitive().isString()) return null;
            String link = play.getAsString();
            if (!PLAY.matcher(link).matches()) return null;
            if (need == null || !need.isJsonArray()) return null;
            JsonArray all = need.getAsJsonArray();
            if (all.size() > FenekLink.MAX_MODS) return null;
            List<Mod> mods = new ArrayList<>();
            for (JsonElement one : all) {
                if (!one.isJsonObject()) return null;
                String id = text(one.getAsJsonObject(), "id");
                String name = text(one.getAsJsonObject(), "name");
                if (id == null || !ID.matcher(id).matches() || name == null || !nameOk(name)) return null;
                mods.add(new Mod(id, name));
            }
            return new Need(ready.getAsBoolean(), mods, link);
        } catch (RuntimeException e) {
            return null;
        }
    }

    private static boolean nameOk(String name) {
        if (name.trim().isEmpty() || name.codePointCount(0, name.length()) > 64) return false;
        for (int i = 0; i < name.length(); i++) {
            if (Character.isISOControl(name.charAt(i))) return false;
        }
        return true;
    }

    private static String text(JsonObject object, String key) {
        JsonElement value = object.get(key);
        return value != null && value.isJsonPrimitive() && value.getAsJsonPrimitive().isString()
                ? value.getAsString()
                : null;
    }
}
