package to.fenek.skins.core;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

/**
 * What a launcher account wears: a skin, a cape, cosmetics and trophies, or
 * some of them.
 */
public final class Profile {
    public final String nick;
    public final Texture skin;
    public final Texture cape;
    /** Never null; empty when none. Trophies are last, {@link Decor#trophy} set. */
    public final List<Decor> decor;

    Profile(String nick, Texture skin, Texture cape) {
        this(nick, skin, cape, Collections.<Decor>emptyList());
    }

    Profile(String nick, Texture skin, Texture cape, List<Decor> decor) {
        this.nick = nick;
        this.skin = skin;
        this.cape = cape;
        this.decor = Collections.unmodifiableList(new ArrayList<Decor>(decor));
    }

    /**
     * A profile from the service's JSON for the nick asked about, or null if it is broken,
     * names another nick or wears nothing. A broken skin or cape is left out on its own.
     */
    static Profile parse(String asked, JsonElement element) {
        if (element == null || !element.isJsonObject()) {
            return null;
        }
        JsonObject json = element.getAsJsonObject();
        JsonElement nick = json.get("nick");
        if (nick == null || !nick.isJsonPrimitive() || !Nicks.valid(nick.getAsString())
                || !Nicks.key(nick.getAsString()).equals(Nicks.key(asked))) {
            return null;
        }
        Texture skin = Texture.parse(Rules.Kind.SKIN, json.get("skin"));
        Texture cape = Texture.parse(Rules.Kind.CAPE, json.get("cape"));
        List<Decor> decor = new ArrayList<Decor>();
        JsonElement list = json.get("decor");
        if (list != null && list.isJsonArray()) {
            JsonArray items = list.getAsJsonArray();
            for (int i = 0; i < items.size() && decor.size() < Decor.MAX_WORN; i++) {
                Decor one = Decor.parse(items.get(i));
                if (one != null) {
                    decor.add(one);
                }
            }
        }
        // Trophies come after, drawn like cosmetics: one per place.
        JsonElement trophies = json.get("trophies");
        if (trophies != null && trophies.isJsonArray()) {
            JsonArray items = trophies.getAsJsonArray();
            List<String> places = new ArrayList<String>();
            for (int i = 0; i < items.size() && places.size() < Trophies.PLACES.length; i++) {
                Decor one = Trophies.parse(items.get(i));
                if (one != null && !places.contains(one.id)) {
                    places.add(one.id);
                    decor.add(one);
                }
            }
        }
        return skin == null && cape == null && decor.isEmpty() ? null
                : new Profile(nick.getAsString(), skin, cape, decor);
    }

    public boolean sameAs(Profile other) {
        return other != null && same(skin, other.skin) && same(cape, other.cape) && decor.equals(other.decor);
    }

    private static boolean same(Texture a, Texture b) {
        return a == null ? b == null : a.equals(b);
    }
}
