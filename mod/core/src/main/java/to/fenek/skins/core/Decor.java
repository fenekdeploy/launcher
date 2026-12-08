package to.fenek.skins.core;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import java.util.regex.Pattern;

/** One cosmetic a player wears: which, the hash of its model, and its texture. */
public final class Decor {
    private static final Pattern ID = Pattern.compile("[a-z0-9_]{1,40}");
    private static final Pattern HASH = Pattern.compile("[0-9a-f]{64}");
    /** No player wears more: one per slot, and three trophy items. */
    public static final int MAX_WORN = 12;

    /** Where it sits: head, face, neck, shoulder, chest, back, waist, arm or tail. */
    private static final Pattern SLOT = Pattern.compile("head|face|neck|shoulder|chest|back|waist|arm|tail");

    public final String id;
    public final String slot;
    public final String model;
    public final Texture texture;
    /**
     * A trophy only: the game's item it shows, whose model and texture the mod makes
     * from the item's own icon instead of fetching them; null for a cosmetic.
     */
    public final String trophy;

    Decor(String id, String slot, String model, Texture texture) {
        this(id, slot, model, texture, null);
    }

    Decor(String id, String slot, String model, Texture texture, String trophy) {
        this.id = id;
        this.slot = slot;
        this.model = model;
        this.texture = texture;
        this.trophy = trophy;
    }

    /** Whether a helmet hides it. */
    public boolean onHead() {
        return slot.equals("head") || slot.equals("face");
    }

    /** Whether elytra take its place. */
    public boolean onBack() {
        return slot.equals("back");
    }

    /** One worn item from the service's JSON, or null if anything in it breaks the rules. */
    static Decor parse(JsonElement element) {
        try {
            JsonObject json = element.getAsJsonObject();
            String id = json.get("id").getAsString();
            String slot = json.get("slot").getAsString();
            String model = json.getAsJsonObject("model").get("hash").getAsString();
            Texture texture = Texture.parse(Rules.Kind.DECOR, json.get("texture"));
            if (!ID.matcher(id).matches() || !SLOT.matcher(slot).matches() || !HASH.matcher(model).matches()
                    || texture == null) {
                return null;
            }
            return new Decor(id, slot, model, texture);
        } catch (RuntimeException e) {
            return null;
        }
    }

    @Override
    public boolean equals(Object o) {
        if (!(o instanceof Decor)) {
            return false;
        }
        Decor d = (Decor) o;
        return id.equals(d.id) && model.equals(d.model) && texture.equals(d.texture);
    }

    @Override
    public int hashCode() {
        return model.hashCode() * 31 + texture.hashCode();
    }
}
