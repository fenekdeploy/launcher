package to.fenek.skins.core;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;

/**
 * A cosmetic's model as skins.lapi.sh hands it out: bones hung from the player's head,
 * body or arms, boxes with a texture square per face, and an animation. Everything is in the
 * model's own space as Blockbench shows it (pixels, y up, the player facing -z); the game's
 * side hangs it on its part with y flipped and asks {@link #emit} for the faces of the moment.
 * Pure arithmetic, no game classes, so every release draws the same item the same way.
 */
public final class DecorModel {
    public static final int MAX_BYTES = 64 * 1024;
    static final int MAX_BONES = 32;
    static final int MAX_BOXES = 64;
    static final int MAX_KEYS = 512;
    /** No part of an item reaches further than this from where it hangs, in pixels. */
    static final float MAX_REACH = 64f;

    /** The game's parts a bone may hang from. */
    public enum Part {
        HEAD, BODY, RIGHT_ARM, LEFT_ARM
    }

    /** Where a face's corners go: one call per face, corners in drawing order. */
    public interface Faces {
        /**
         * One square face. {@code xyz} holds four corners (x, y, z each) relative to the part's
         * pivot in pixels, y up; {@code uv} four texture spots in 0..1 of one frame;
         * {@code normal} the face's outward direction.
         */
        void face(Part part, float[] xyz, float[] uv, float[] normal);
    }

    final int texWidth;
    final int texHeight;
    final int[] boneParent;
    final Part[] bonePart;
    final float[][] bonePivot;
    final float[][] boneRot;
    final int[] boxBone;
    final float[][] boxPivot;
    final float[][] boxRot;
    final float[][] boxFrom;
    final float[][] boxTo;
    /** Per box, six faces (east, west, up, down, south, north) of four numbers, or null. */
    final float[][][] boxUv;
    final float animLength;
    final Track[] tracks;

    static final class Track {
        final int bone;
        final boolean rotation;
        /** Per key: time, x, y, z, smooth (1) or straight (0). */
        final float[][] keys;

        Track(int bone, boolean rotation, float[][] keys) {
            this.bone = bone;
            this.rotation = rotation;
            this.keys = keys;
        }
    }

    private DecorModel(int texWidth, int texHeight, int[] boneParent, Part[] bonePart, float[][] bonePivot,
            float[][] boneRot, int[] boxBone, float[][] boxPivot, float[][] boxRot, float[][] boxFrom,
            float[][] boxTo, float[][][] boxUv, float animLength, Track[] tracks) {
        this.texWidth = texWidth;
        this.texHeight = texHeight;
        this.boneParent = boneParent;
        this.bonePart = bonePart;
        this.bonePivot = bonePivot;
        this.boneRot = boneRot;
        this.boxBone = boxBone;
        this.boxPivot = boxPivot;
        this.boxRot = boxRot;
        this.boxFrom = boxFrom;
        this.boxTo = boxTo;
        this.boxUv = boxUv;
        this.animLength = animLength;
        this.tracks = tracks;
    }

    /** A model from the service's JSON, or null if anything in it breaks the rules. */
    public static DecorModel parse(JsonElement element) {
        try {
            JsonObject json = element.getAsJsonObject();
            if (json.get("v").getAsInt() != 1) {
                return null;
            }
            JsonArray tex = json.getAsJsonArray("tex");
            int texWidth = tex.get(0).getAsInt();
            int texHeight = tex.get(1).getAsInt();
            if (!Rules.width(texWidth) || texHeight != texWidth) {
                return null;
            }
            JsonArray bones = json.getAsJsonArray("bones");
            int nb = bones.size();
            if (nb < 1 || nb > MAX_BONES) {
                return null;
            }
            int[] boneParent = new int[nb];
            Part[] bonePart = new Part[nb];
            float[][] bonePivot = new float[nb][];
            float[][] boneRot = new float[nb][];
            for (int i = 0; i < nb; i++) {
                JsonObject b = bones.get(i).getAsJsonObject();
                JsonElement parent = b.get("parent");
                boneParent[i] = parent == null || parent.isJsonNull() ? -1 : parent.getAsInt();
                // A parent comes before its children, so the chain always ends.
                if (boneParent[i] < -1 || boneParent[i] >= i) {
                    return null;
                }
                bonePart[i] = part(b.get("attach").getAsString());
                if (bonePart[i] == null || (boneParent[i] >= 0 && bonePart[boneParent[i]] != bonePart[i])) {
                    return null;
                }
                bonePivot[i] = vec(b.get("pivot"), MAX_REACH);
                boneRot[i] = vec(b.get("rot"), 7f);
                if (bonePivot[i] == null || boneRot[i] == null) {
                    return null;
                }
            }
            JsonArray boxes = json.getAsJsonArray("boxes");
            int nx = boxes.size();
            if (nx < 1 || nx > MAX_BOXES) {
                return null;
            }
            int[] boxBone = new int[nx];
            float[][] boxPivot = new float[nx][];
            float[][] boxRot = new float[nx][];
            float[][] boxFrom = new float[nx][];
            float[][] boxTo = new float[nx][];
            float[][][] boxUv = new float[nx][6][];
            for (int i = 0; i < nx; i++) {
                JsonObject b = boxes.get(i).getAsJsonObject();
                boxBone[i] = b.get("bone").getAsInt();
                if (boxBone[i] < 0 || boxBone[i] >= nb) {
                    return null;
                }
                boxPivot[i] = vec(b.get("pivot"), MAX_REACH);
                boxRot[i] = vec(b.get("rot"), 7f);
                boxFrom[i] = vec(b.get("from"), MAX_REACH);
                boxTo[i] = vec(b.get("to"), MAX_REACH);
                if (boxPivot[i] == null || boxRot[i] == null || boxFrom[i] == null || boxTo[i] == null) {
                    return null;
                }
                JsonArray uv = b.getAsJsonArray("uv");
                if (uv.size() != 6) {
                    return null;
                }
                for (int f = 0; f < 6; f++) {
                    JsonElement face = uv.get(f);
                    if (face.isJsonNull()) {
                        continue;
                    }
                    JsonArray square = face.getAsJsonArray();
                    if (square.size() != 4) {
                        return null;
                    }
                    float[] s = new float[4];
                    for (int k = 0; k < 4; k++) {
                        s[k] = square.get(k).getAsFloat();
                        float max = k % 2 == 0 ? texWidth : texHeight;
                        if (!(s[k] >= 0f && s[k] <= max)) {
                            return null;
                        }
                    }
                    boxUv[i][f] = s;
                }
            }
            float animLength = 0f;
            Track[] tracks = new Track[0];
            JsonElement anim = json.get("anim");
            if (anim != null && !anim.isJsonNull()) {
                JsonObject a = anim.getAsJsonObject();
                animLength = a.get("length").getAsFloat();
                if (!(animLength > 0f && animLength <= 60f)) {
                    return null;
                }
                JsonArray list = a.getAsJsonArray("tracks");
                tracks = new Track[list.size()];
                int keys = 0;
                for (int t = 0; t < tracks.length; t++) {
                    JsonObject track = list.get(t).getAsJsonObject();
                    int bone = track.get("bone").getAsInt();
                    String ch = track.get("ch").getAsString();
                    if (bone < 0 || bone >= nb || !(ch.equals("rot") || ch.equals("pos"))) {
                        return null;
                    }
                    JsonArray ks = track.getAsJsonArray("keys");
                    keys += ks.size();
                    if (ks.size() < 1 || keys > MAX_KEYS) {
                        return null;
                    }
                    float[][] out = new float[ks.size()][];
                    float last = -1f;
                    for (int k = 0; k < out.length; k++) {
                        JsonArray key = ks.get(k).getAsJsonArray();
                        if (key.size() != 5) {
                            return null;
                        }
                        float[] v = new float[5];
                        for (int j = 0; j < 5; j++) {
                            v[j] = key.get(j).getAsFloat();
                        }
                        float limit = ch.equals("rot") ? 7f : MAX_REACH;
                        if (!(v[0] >= last && v[0] <= animLength) || !within(v[1], limit) || !within(v[2], limit)
                                || !within(v[3], limit)) {
                            return null;
                        }
                        last = v[0];
                        out[k] = v;
                    }
                    tracks[t] = new Track(bone, ch.equals("rot"), out);
                }
            }
            return new DecorModel(texWidth, texHeight, boneParent, bonePart, bonePivot, boneRot, boxBone, boxPivot,
                    boxRot, boxFrom, boxTo, boxUv, animLength, tracks);
        } catch (RuntimeException e) {
            return null;
        }
    }

    private static Part part(String name) {
        if (name.equals("head")) {
            return Part.HEAD;
        }
        if (name.equals("body")) {
            return Part.BODY;
        }
        if (name.equals("right_arm")) {
            return Part.RIGHT_ARM;
        }
        if (name.equals("left_arm")) {
            return Part.LEFT_ARM;
        }
        return null;
    }

    private static boolean within(float v, float limit) {
        return v >= -limit && v <= limit;
    }

    private static float[] vec(JsonElement element, float limit) {
        JsonArray a = element.getAsJsonArray();
        if (a.size() != 3) {
            return null;
        }
        float[] out = new float[3];
        for (int i = 0; i < 3; i++) {
            out[i] = a.get(i).getAsFloat();
            if (!within(out[i], limit)) {
                return null;
            }
        }
        return out;
    }

    /** The parts this item hangs from, so the game's side asks only for those. */
    public boolean uses(Part part) {
        for (Part p : bonePart) {
            if (p == part) {
                return true;
            }
        }
        return false;
    }

    // Corners of each face (east, west, up, down, south, north) as signs of x, y, z, in the
    // order the texture's corners (u1 v1, u2 v1, u1 v2, u2 v2) go on them.
    private static final int[][][] CORNERS = {
        {{1, 1, 1}, {1, 1, -1}, {1, -1, 1}, {1, -1, -1}},
        {{-1, 1, -1}, {-1, 1, 1}, {-1, -1, -1}, {-1, -1, 1}},
        {{-1, 1, -1}, {1, 1, -1}, {-1, 1, 1}, {1, 1, 1}},
        {{-1, -1, 1}, {1, -1, 1}, {-1, -1, -1}, {1, -1, -1}},
        {{-1, 1, 1}, {1, 1, 1}, {-1, -1, 1}, {1, -1, 1}},
        {{1, 1, -1}, {-1, 1, -1}, {1, -1, -1}, {-1, -1, -1}},
    };
    private static final float[][] NORMALS = {
        {1, 0, 0}, {-1, 0, 0}, {0, 1, 0}, {0, -1, 0}, {0, 0, 1}, {0, 0, -1},
    };
    /**
     * The order the corners are drawn in: round the face, so that on the game's part (y down)
     * the face's front looks out as the game's own boxes do. The game itself draws both sides,
     * but Iris works a face's normal out of this order, and its shaders then light the item
     * from the sun's side or from the other one.
     */
    private static final int[] LOOP = {0, 1, 3, 2};

    /**
     * Every face of the item at this moment ({@code seconds} since anything, looping), for
     * these parts only (null: all).
     */
    public void emit(double seconds, Part only, Faces out) {
        int nb = boneParent.length;
        float[][] bones = new float[nb][];
        float[] add = new float[6];
        for (int i = 0; i < nb; i++) {
            pose(seconds, i, add);
            float[] m = boneParent[i] < 0 ? identity() : bones[boneParent[i]].clone();
            translate(m, bonePivot[i][0] + add[3], bonePivot[i][1] + add[4], bonePivot[i][2] + add[5]);
            rotate(m, boneRot[i][0] + add[0], boneRot[i][1] + add[1], boneRot[i][2] + add[2]);
            bones[i] = m;
        }
        float[] xyz = new float[12];
        float[] uv = new float[8];
        float[] normal = new float[3];
        float[] corner = new float[3];
        for (int b = 0; b < boxBone.length; b++) {
            Part part = bonePart[boxBone[b]];
            if (only != null && part != only) {
                continue;
            }
            float[] m = bones[boxBone[b]].clone();
            translate(m, boxPivot[b][0], boxPivot[b][1], boxPivot[b][2]);
            rotate(m, boxRot[b][0], boxRot[b][1], boxRot[b][2]);
            float[] lo = boxFrom[b];
            float[] hi = boxTo[b];
            for (int f = 0; f < 6; f++) {
                float[] square = boxUv[b][f];
                if (square == null) {
                    continue;
                }
                for (int k = 0; k < 4; k++) {
                    int c = LOOP[k];
                    int[] sign = CORNERS[f][c];
                    for (int a = 0; a < 3; a++) {
                        corner[a] = sign[a] > 0 ? Math.max(lo[a], hi[a]) : Math.min(lo[a], hi[a]);
                    }
                    apply(m, corner, xyz, k * 3, 1f);
                    uv[k * 2] = (c % 2 == 0 ? square[0] : square[2]) / texWidth;
                    uv[k * 2 + 1] = (c < 2 ? square[1] : square[3]) / texHeight;
                }
                apply(m, NORMALS[f], normal, 0, 0f);
                out.face(part, xyz, uv, normal);
            }
        }
    }

    /** A bone's added turn (x, y, z) and move (x, y, z) at this moment. */
    void pose(double seconds, int bone, float[] out) {
        java.util.Arrays.fill(out, 0f);
        if (tracks.length == 0) {
            return;
        }
        float t = (float) (seconds % animLength);
        for (Track track : tracks) {
            if (track.bone != bone) {
                continue;
            }
            int at = track.rotation ? 0 : 3;
            float[][] keys = track.keys;
            for (int a = 0; a < 3; a++) {
                out[at + a] += sample(keys, t, a + 1);
            }
        }
    }

    /** One axis of a track at time t: held before the first key and after the last. */
    static float sample(float[][] keys, float t, int axis) {
        int n = keys.length;
        if (t <= keys[0][0]) {
            return keys[0][axis];
        }
        if (t >= keys[n - 1][0]) {
            return keys[n - 1][axis];
        }
        int i = 0;
        while (i + 1 < n && keys[i + 1][0] <= t) {
            i++;
        }
        float[] a = keys[i];
        float[] b = keys[i + 1];
        float span = b[0] - a[0];
        float s = span <= 0f ? 1f : (t - a[0]) / span;
        if (a[4] == 0f && b[4] == 0f) {
            return a[axis] + (b[axis] - a[axis]) * s;
        }
        float p0 = keys[Math.max(i - 1, 0)][axis];
        float p3 = keys[Math.min(i + 2, n - 1)][axis];
        float p1 = a[axis];
        float p2 = b[axis];
        float s2 = s * s;
        float s3 = s2 * s;
        return 0.5f * (2f * p1 + (-p0 + p2) * s + (2f * p0 - 5f * p1 + 4f * p2 - p3) * s2
                + (-p0 + 3f * p1 - 3f * p2 + p3) * s3);
    }

    // 3×4 matrices, row-major: [r00 r01 r02 tx, r10 r11 r12 ty, r20 r21 r22 tz].

    static float[] identity() {
        return new float[] {1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0};
    }

    static void translate(float[] m, float x, float y, float z) {
        m[3] += m[0] * x + m[1] * y + m[2] * z;
        m[7] += m[4] * x + m[5] * y + m[6] * z;
        m[11] += m[8] * x + m[9] * y + m[10] * z;
    }

    /** Turns by Z, then Y, then X (the matrix Rz·Ry·Rx), as Blockbench does. */
    static void rotate(float[] m, float x, float y, float z) {
        if (x == 0f && y == 0f && z == 0f) {
            return;
        }
        float cx = (float) Math.cos(x);
        float sx = (float) Math.sin(x);
        float cy = (float) Math.cos(y);
        float sy = (float) Math.sin(y);
        float cz = (float) Math.cos(z);
        float sz = (float) Math.sin(z);
        // R = Rz * Ry * Rx
        float[] r = {
            cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx,
            sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx,
            -sy, cy * sx, cy * cx,
        };
        for (int row = 0; row < 3; row++) {
            float a = m[row * 4];
            float b = m[row * 4 + 1];
            float c = m[row * 4 + 2];
            m[row * 4] = a * r[0] + b * r[3] + c * r[6];
            m[row * 4 + 1] = a * r[1] + b * r[4] + c * r[7];
            m[row * 4 + 2] = a * r[2] + b * r[5] + c * r[8];
        }
    }

    /** A point (w 1) or a direction (w 0) through the matrix, into {@code out} at {@code at}. */
    static void apply(float[] m, float[] p, float[] out, int at, float w) {
        out[at] = m[0] * p[0] + m[1] * p[1] + m[2] * p[2] + m[3] * w;
        out[at + 1] = m[4] * p[0] + m[5] * p[1] + m[6] * p[2] + m[7] * w;
        out[at + 2] = m[8] * p[0] + m[9] * p[1] + m[10] * p[2] + m[11] * w;
    }
}
