package to.fenek.skins.core;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import com.google.gson.JsonPrimitive;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.util.HashMap;
import java.util.Map;
import java.util.concurrent.ConcurrentHashMap;
import java.util.regex.Pattern;

/**
 * Trophies the game builds from its own item: a tool carried on the back, or on a hip a
 * small cube for a block and a keychain charm for anything else. (Items that make no sense to
 * wear as they are, a sword or a bucket, come from the skins service as trophy items, drawn like
 * any cosmetic.) The profile names only the item, the place and the shape; the mod reads the
 * item's picture from the game's own files (the game's or a mod's jar) and builds the model the
 * launcher's stage builds, so every release shows it the same way. An item whose picture is not
 * found shows a medal.
 */
public final class Trophies {
    /** An item ID as the skins service checks it: a namespace and a path, nothing that climbs. */
    private static final Pattern ITEM = Pattern.compile("[a-z0-9_.-]{1,64}:[a-z0-9_/.-]{1,128}");
    /** The places a built trophy sits, in the order the service lists them. */
    static final String[] PLACES = {"back", "hip_right", "hip_left"};
    /** The largest icon side used; a larger one is drawn smaller. */
    static final int MAX_SIDE = 16;
    /** The side of the texture the icon sits in, the smallest a cosmetic's may have. */
    static final int TEX = 64;
    private static final int MAX_ICON_BYTES = 64 * 1024;
    /** The largest icon file side read (an HD pack's 512 strip is already too much). */
    private static final int MAX_READ_SIDE = 256;
    /** Where the plain colours sit in the texture: strap leather, chain, ring gold. */
    private static final int LEATHER_U = 48;
    private static final int CHAIN_U = 52;
    private static final int GOLD_U = 56;

    private Trophies() {}

    /** One worn trophy from the service's JSON, or null if anything in it breaks the rules. */
    static Decor parse(JsonElement element) {
        try {
            JsonObject json = element.getAsJsonObject();
            String item = json.get("item").getAsString();
            String place = json.get("place").getAsString();
            String form = json.get("form").getAsString();
            if (!form.equals(place.equals("back") ? "back" : "charm")) {
                return null;
            }
            return of(item, place);
        } catch (RuntimeException e) {
            return null;
        }
    }

    /** A trophy of this item at this place, as a cosmetic the layers draw; null when odd. */
    static Decor of(String item, String place) {
        if (!ITEM.matcher(item).matches() || item.contains("..") || item.contains("//") || item.endsWith("/")
                || slotOf(place) == null) {
            return null;
        }
        String texture = Api.sha256(("trophy|" + item).getBytes(StandardCharsets.UTF_8));
        String model = Api.sha256(("trophy|" + item + "|" + place).getBytes(StandardCharsets.UTF_8));
        return new Decor("trophy_" + place, slotOf(place), model,
                new Texture(Rules.Kind.DECOR, texture, TEX, TEX, 1, new int[0], false), item);
    }

    private static String slotOf(String place) {
        if (place.equals("back")) {
            return "back";
        }
        if (place.equals("hip_right") || place.equals("hip_left")) {
            return "waist";
        }
        return null;
    }

    private static String placeOf(Decor decor) {
        return decor.id.substring("trophy_".length());
    }

    /** An item's picture as read: its icon (a block's side), a block's top, and whether it is a block. */
    static final class Icon {
        final Png.Image image;
        final Png.Image top;
        final boolean block;

        Icon(Png.Image image, Png.Image top, boolean block) {
            this.image = image;
            this.top = top;
            this.block = block;
        }
    }

    /** Pictures by item, read once: the game's files do not change while it runs. */
    private static final Map<String, Icon> ICONS = new ConcurrentHashMap<>();

    /** The picture of a trophy's item: its own, or the medal. */
    static Icon icon(String item) {
        Icon known = ICONS.get(item);
        if (known == null) {
            known = read(item);
            if (known == null) {
                known = new Icon(medal(), null, false);
            }
            if (ICONS.size() > 256) {
                ICONS.clear();
            }
            ICONS.put(item, known);
        }
        return known;
    }

    /** The texture a trophy's model reads: the icon, a block's top beside it, the plain colours. */
    public static byte[] png(Decor decor) {
        Icon icon = icon(decor.trophy);
        int[] argb = new int[TEX * TEX];
        paste(argb, icon.image, 0);
        paste(argb, icon.top != null ? icon.top : icon.image, MAX_SIDE);
        fill(argb, LEATHER_U, 0xFF7A5230);
        fill(argb, CHAIN_U, 0xFFA8A8B4);
        fill(argb, GOLD_U, 0xFFE6B43C);
        return Png.encode(TEX, TEX, argb);
    }

    private static void paste(int[] argb, Png.Image image, int u) {
        for (int y = 0; y < image.height; y++) {
            System.arraycopy(image.argb, y * image.width, argb, y * TEX + u, image.width);
        }
    }

    private static void fill(int[] argb, int u, int colour) {
        for (int y = 0; y < 4; y++) {
            for (int x = u; x < u + 4; x++) {
                argb[y * TEX + x] = colour;
            }
        }
    }

    /** A trophy's model. */
    public static DecorModel model(Decor decor) {
        return DecorModel.parse(modelJson(icon(decor.trophy), placeOf(decor)));
    }

    /**
     * The model for a place: on the back the icon one pixel deep, slanted, on a strap across the
     * chest; on a hip a block as a small cube on a chain, anything else as a charm on a ring.
     * Every box hangs from the body; +x is the player's left.
     */
    static JsonObject modelJson(Icon icon, String place) {
        JsonArray boxes = new JsonArray();
        JsonArray bones = new JsonArray();
        bones.add(bone("body", -1, new float[] {0, 0, 0}, 0));
        float[] leather = solid(LEATHER_U);
        float[] chain = solid(CHAIN_U);
        float[] gold = solid(GOLD_U);
        if (place.equals("back")) {
            bones.add(bone("body", 0, new float[] {-0.5f, -4.5f, 3.6f}, -0.35f));
            boxes.add(box(0, new float[] {0.2f, -5.2f, -2.45f}, new float[] {0.9f, 12.8f, 0.3f}, -0.63f, leather));
            boxes.add(box(0, new float[] {0.2f, -5.2f, 2.45f}, new float[] {0.9f, 12.8f, 0.3f}, 0.63f, leather));
            pushOut(boxes, 1, icon.image, 7.0f, 0.45f);
        } else {
            float x = place.equals("hip_left") ? 2.9f : -2.9f;
            boxes.add(box(0, new float[] {x, -10.6f, -2.55f}, new float[] {0.3f, 0.9f, 0.3f}, 0, chain));
            if (icon.block) {
                boxes.add(box(0, new float[] {x, -11.25f, -2.55f}, new float[] {0.6f, 0.3f, 0.3f}, 0, chain));
                // A low block (a sensor, a slab) leaves the top of its side's picture empty.
                int low = Math.min(emptyRows(icon.image) * MAX_SIDE / icon.image.height, MAX_SIDE - 1);
                float tall = 2.0f * (MAX_SIDE - low) / MAX_SIDE;
                float[] side = {0, low, MAX_SIDE, MAX_SIDE};
                float[] top = {MAX_SIDE, 0, 2 * MAX_SIDE, MAX_SIDE};
                float[] front = {MAX_SIDE, low, 0, MAX_SIDE};
                boxes.add(box(0, new float[] {x, -11.4f - tall / 2, -2.75f}, new float[] {2.0f, tall, 2.0f}, 0,
                        side, side, top, top, side, front));
            } else {
                boxes.add(box(0, new float[] {x, -10.3f, -2.4f}, new float[] {1.4f, 0.3f, 0.3f}, 0, gold));
                bones.add(bone("body", 0, new float[] {x, -12.4f, -2.7f}, 0));
                pushOut(boxes, 1, icon.image, 2.4f, 0.4f);
            }
        }
        JsonObject json = new JsonObject();
        json.addProperty("v", 1);
        JsonArray tex = new JsonArray();
        tex.add(new JsonPrimitive(TEX));
        tex.add(new JsonPrimitive(TEX));
        json.add("tex", tex);
        json.add("bones", bones);
        json.add("boxes", boxes);
        return json;
    }

    private static float[] solid(int u) {
        return new float[] {u + 1, 1, u + 3, 3};
    }

    /** A box around `centre` of `size`, turned by `roll` about z; faces east, west, up, down, south, north. */
    private static JsonObject box(int bone, float[] centre, float[] size, float roll, float[]... faces) {
        JsonObject box = new JsonObject();
        box.addProperty("bone", bone);
        box.add("pivot", vec(centre[0], centre[1], centre[2]));
        box.add("rot", vec(0, 0, roll));
        box.add("from", vec(-size[0] / 2, -size[1] / 2, -size[2] / 2));
        box.add("to", vec(size[0] / 2, size[1] / 2, size[2] / 2));
        JsonArray uv = new JsonArray();
        for (int i = 0; i < 6; i++) {
            float[] f = faces.length == 1 ? faces[0] : faces[i];
            uv.add(square((int) f[0], (int) f[1], (int) f[2], (int) f[3]));
        }
        box.add("uv", uv);
        return box;
    }

    /**
     * The icon one pixel deep, `side` wide, around its bone: a box for each rectangle of solid
     * pixels (runs of a row, joined with the same run of the rows below).
     */
    private static void pushOut(JsonArray boxes, int bone, Png.Image p, float side, float depth) {
        float s = side / Math.max(p.width, p.height);
        boolean[] used = new boolean[p.width * p.height];
        for (int y = 0; y < p.height && boxes.size() < DecorModel.MAX_BOXES; y++) {
            int x = 0;
            while (x < p.width && boxes.size() < DecorModel.MAX_BOXES) {
                if (!solid(p, x, y) || used[y * p.width + x]) {
                    x++;
                    continue;
                }
                int x0 = x;
                while (x < p.width && solid(p, x, y) && !used[y * p.width + x]) {
                    x++;
                }
                int x1 = x;
                int y1 = y + 1;
                while (y1 < p.height && sameRun(p, used, x0, x1, y1)) {
                    y1++;
                }
                for (int yy = y; yy < y1; yy++) {
                    for (int xx = x0; xx < x1; xx++) {
                        used[yy * p.width + xx] = true;
                    }
                }
                float hw = (x1 - x0) / 2f * s;
                float hh = (y1 - y) / 2f * s;
                JsonObject box = new JsonObject();
                box.addProperty("bone", bone);
                box.add("pivot", vec(-((x0 + x1) / 2f - p.width / 2f) * s, (p.height / 2f - (y + y1) / 2f) * s, 0));
                box.add("rot", vec(0, 0, 0));
                box.add("from", vec(-hw, -hh, -depth / 2));
                box.add("to", vec(hw, hh, depth / 2));
                JsonArray uv = new JsonArray();
                // East, west, up, down, south (the back, mirrored), north (the front).
                uv.add(square(x0, y, x0 + 1, y1));
                uv.add(square(x1 - 1, y, x1, y1));
                uv.add(square(x0, y, x1, y + 1));
                uv.add(square(x0, y1 - 1, x1, y1));
                uv.add(square(x1, y, x0, y1));
                uv.add(square(x0, y, x1, y1));
                box.add("uv", uv);
                boxes.add(box);
            }
        }
    }

    private static boolean sameRun(Png.Image p, boolean[] used, int x0, int x1, int y) {
        if ((x0 > 0 && solid(p, x0 - 1, y) && !used[y * p.width + x0 - 1])
                || (x1 < p.width && solid(p, x1, y) && !used[y * p.width + x1])) {
            return false; // The row's run is wider: it makes its own box.
        }
        for (int x = x0; x < x1; x++) {
            if (!solid(p, x, y) || used[y * p.width + x]) {
                return false;
            }
        }
        return true;
    }

    /** The rows without a solid pixel above a picture's first one. */
    private static int emptyRows(Png.Image p) {
        for (int i = 0; i < p.width * p.height; i++) {
            if (solid(p, i % p.width, i / p.width)) {
                return i / p.width;
            }
        }
        return p.height;
    }

    /** A block's cube, or its side alone when that is mostly holes (a rod): a cube of it falls apart. */
    private static Icon cube(Png.Image side, Png.Image top) {
        int first = emptyRows(side);
        int count = 0;
        for (int i = first * side.width; i < side.width * side.height; i++) {
            count += solid(side, i % side.width, i / side.width) ? 1 : 0;
        }
        return count * 2 > (side.height - first) * side.width ? new Icon(side, top, true)
                : new Icon(trimmed(side), null, false);
    }

    /** A picture without the empty edges around it: a rod is drawn in its texture's corner. */
    private static Png.Image trimmed(Png.Image p) {
        int left = p.width;
        int right = -1;
        int up = p.height;
        int down = -1;
        for (int y = 0; y < p.height; y++) {
            for (int x = 0; x < p.width; x++) {
                if (solid(p, x, y)) {
                    left = Math.min(left, x);
                    right = Math.max(right, x);
                    up = Math.min(up, y);
                    down = Math.max(down, y);
                }
            }
        }
        if (right < 0) {
            return p;
        }
        int width = right - left + 1;
        int[] argb = new int[width * (down - up + 1)];
        for (int y = up; y <= down; y++) {
            System.arraycopy(p.argb, y * p.width + left, argb, (y - up) * width, width);
        }
        return new Png.Image(width, down - up + 1, argb);
    }

    private static boolean solid(Png.Image p, int x, int y) {
        return (p.argb[y * p.width + x] >>> 24) > 16;
    }

    private static JsonObject bone(String attach, int parent, float[] pivot, float roll) {
        JsonObject b = new JsonObject();
        b.addProperty("attach", attach);
        if (parent >= 0) {
            b.addProperty("parent", parent);
        } else {
            b.add("parent", com.google.gson.JsonNull.INSTANCE);
        }
        b.add("pivot", vec(pivot[0], pivot[1], pivot[2]));
        b.add("rot", vec(0, 0, roll));
        return b;
    }

    private static JsonArray vec(float x, float y, float z) {
        JsonArray a = new JsonArray();
        a.add(new JsonPrimitive(x));
        a.add(new JsonPrimitive(y));
        a.add(new JsonPrimitive(z));
        return a;
    }

    private static JsonArray square(int u1, int v1, int u2, int v2) {
        JsonArray a = new JsonArray();
        a.add(new JsonPrimitive(u1));
        a.add(new JsonPrimitive(v1));
        a.add(new JsonPrimitive(u2));
        a.add(new JsonPrimitive(v2));
        return a;
    }

    /** The item's picture from the game's files, or null when none is found or it breaks. */
    private static Icon read(String item) {
        int colon = item.indexOf(':');
        String ns = item.substring(0, colon);
        String path = item.substring(colon + 1);
        String[] items = {"item/" + path, "item/" + path + "_00", "items/" + path, "items/" + path + "_00"};
        for (String one : items) {
            Png.Image image = picture(ns, one);
            if (image != null) {
                return new Icon(image, null, false);
            }
        }
        Icon modelled = fromModel(item);
        if (modelled != null) {
            return modelled;
        }
        String[] blocks = {"block/" + path, "block/" + path + "_side", "block/" + path + "_front", "blocks/" + path};
        for (String one : blocks) {
            Png.Image image = picture(ns, one);
            if (image != null) {
                Png.Image top = picture(ns, "block/" + path + "_top");
                if (top == null) {
                    top = picture(ns, "blocks/" + path + "_top");
                }
                return cube(image, grass(item, top));
            }
        }
        return null;
    }

    /** Models followed up a chain of parents, and `#name` texture references, at most. */
    private static final int MAX_CHAIN = 8;
    /** A plains meadow's green: the game's file of a grass block's top is grey. */
    private static final int GRASS = 0x79C05A;

    private static Png.Image grass(String item, Png.Image top) {
        // The block's name before 1.13 was the plant's after it, which has no top.
        if (top == null || !item.equals("minecraft:grass_block") && !item.equals("minecraft:grass")) {
            return top;
        }
        int[] argb = new int[top.argb.length];
        for (int i = 0; i < argb.length; i++) {
            int c = top.argb[i];
            int r = (c >> 16 & 0xFF) * (GRASS >> 16 & 0xFF) / 255;
            int g = (c >> 8 & 0xFF) * (GRASS >> 8 & 0xFF) / 255;
            int b = (c & 0xFF) * (GRASS & 0xFF) / 255;
            argb[i] = c & 0xFF000000 | r << 16 | g << 8 | b;
        }
        return new Png.Image(top.width, top.height, argb);
    }

    /**
     * What an item's model names, as the launcher finds it: a block's own faces, also where no
     * texture is named after the block (the respawn anchor, the crafter). Null when the model is
     * missing, drawn by code or junk.
     */
    private static Icon fromModel(String item) {
        try {
            JsonObject named = json(item, "items");
            String model = named == null ? null : modelIn(named.get("model"), 0);
            if (model == null) {
                model = item.replaceFirst(":", ":item/");
            }
            boolean block = false;
            Map<String, String> textures = new HashMap<>();
            for (int i = 0; i < MAX_CHAIN && model != null; i++) {
                JsonObject one = json(id(model), "models");
                if (one == null) {
                    break;
                }
                if (one.has("textures")) {
                    for (Map.Entry<String, JsonElement> e : one.getAsJsonObject("textures").entrySet()) {
                        // 26.x: an object naming the picture beside how it is drawn.
                        JsonElement texture = e.getValue().isJsonObject()
                                ? e.getValue().getAsJsonObject().get("sprite") : e.getValue();
                        if (texture != null && texture.isJsonPrimitive() && !textures.containsKey(e.getKey())) {
                            textures.put(e.getKey(), texture.getAsString());
                        }
                    }
                }
                model = one.has("parent") ? one.get("parent").getAsString() : null;
                block |= model != null && id(model).contains(":block/");
            }
            Png.Image flat = named(textures, "layer0");
            if (flat != null) {
                return new Icon(flat, null, false);
            }
            Png.Image side = block ? named(textures, "front", "north", "side", "all", "texture") : null;
            return side == null ? null : cube(side, grass(item, named(textures, "top", "up", "end")));
        } catch (RuntimeException e) {
            return null;
        }
    }

    /** The model a 1.21.4+ `items/` file names: the first one in it, a choice's fallback before its cases. */
    private static String modelIn(JsonElement element, int depth) {
        if (element == null || depth > MAX_CHAIN) {
            return null;
        }
        if (element.isJsonPrimitive()) {
            return element.getAsString();
        }
        if (element.isJsonArray()) {
            for (JsonElement one : element.getAsJsonArray()) {
                String model = one.isJsonObject() ? modelIn(one, depth + 1) : null;
                if (model != null) {
                    return model;
                }
            }
            return null;
        }
        JsonObject json = element.getAsJsonObject();
        for (String key : new String[] {"model", "base", "fallback", "on_false", "on_true", "cases", "entries", "models"}) {
            String model = modelIn(json.get(key), depth + 1);
            if (model != null) {
                return model;
            }
        }
        return null;
    }

    /** The picture of the first of these texture names the model has. */
    private static Png.Image named(Map<String, String> textures, String... keys) {
        for (String key : keys) {
            String at = textures.get(key);
            for (int i = 0; i < MAX_CHAIN && at != null && at.startsWith("#"); i++) {
                at = textures.get(at.substring(1));
            }
            if (at != null && ITEM.matcher(id(at)).matches() && !at.contains("..")) {
                String full = id(at);
                int colon = full.indexOf(':');
                Png.Image image = picture(full.substring(0, colon), full.substring(colon + 1));
                if (image != null) {
                    return image;
                }
            }
        }
        return null;
    }

    private static String id(String name) {
        return name.indexOf(':') < 0 ? "minecraft:" + name : name;
    }

    /** A model file of the game's or a mod's, or null. */
    private static JsonObject json(String id, String folder) {
        if (!ITEM.matcher(id).matches() || id.contains("..")) {
            return null;
        }
        int colon = id.indexOf(':');
        byte[] file = resource("assets/" + id.substring(0, colon) + "/" + folder + "/" + id.substring(colon + 1) + ".json");
        if (file == null) {
            return null;
        }
        JsonElement json = new JsonParser().parse(new String(file, StandardCharsets.UTF_8));
        return json.isJsonObject() ? json.getAsJsonObject() : null;
    }

    private static Png.Image picture(String ns, String name) {
        byte[] png = resource("assets/" + ns + "/textures/" + name + ".png");
        Png.Image image = png == null ? null : Png.decode(png, MAX_READ_SIDE);
        return image == null ? null : fit(image);
    }

    private static byte[] resource(String name) {
        ClassLoader[] loaders = {Trophies.class.getClassLoader(), Thread.currentThread().getContextClassLoader()};
        for (ClassLoader loader : loaders) {
            if (loader == null) {
                continue;
            }
            try (InputStream in = loader.getResourceAsStream(name)) {
                if (in == null) {
                    continue;
                }
                ByteArrayOutputStream out = new ByteArrayOutputStream();
                byte[] buf = new byte[4096];
                int n;
                while ((n = in.read(buf)) > 0) {
                    out.write(buf, 0, n);
                    if (out.size() > MAX_ICON_BYTES) {
                        return null;
                    }
                }
                return out.toByteArray();
            } catch (IOException | RuntimeException e) {
                // The next loader, or the medal.
            }
        }
        return null;
    }

    /** The top square (the first frame of a moving one), at most {@link #MAX_SIDE} a side. */
    static Png.Image fit(Png.Image image) {
        int side = Math.min(image.width, image.height);
        int out = Math.min(side, MAX_SIDE);
        int[] argb = new int[out * out];
        for (int y = 0; y < out; y++) {
            for (int x = 0; x < out; x++) {
                argb[y * out + x] = image.argb[(y * side / out) * image.width + x * side / out];
            }
        }
        return new Png.Image(out, out, argb);
    }

    // The medal: our own picture, for an item whose icon the game's files do not have.
    private static final String[] MEDAL = {
        "..rr..bb..", "..rrr.bb..", "...rrbb...", "....rb....", "...yyyy...", "..yYYYYy..", ".yYyyyyYy.",
        ".yYyYYyYy.", ".yYyYYyYy.", ".yYyyyyYy.", "..yYYYYy..", "...yyyy...",
    };

    static Png.Image medal() {
        int h = MEDAL.length;
        int w = MEDAL[0].length();
        int[] argb = new int[w * h];
        for (int y = 0; y < h; y++) {
            for (int x = 0; x < w; x++) {
                char c = MEDAL[y].charAt(x);
                argb[y * w + x] = c == 'r' ? 0xFFC8423A
                        : c == 'b' ? 0xFF3A6EC8
                        : c == 'y' ? 0xFFB8862B
                        : c == 'Y' ? 0xFFF2C94C
                        : 0;
            }
        }
        return new Png.Image(w, h, argb);
    }
}
