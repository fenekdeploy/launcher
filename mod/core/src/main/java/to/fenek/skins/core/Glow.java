package to.fenek.skins.core;

import java.util.zip.CRC32;

/**
 * Glow masks: which pixels of a skin or cape glow in the dark and
 * how much, 0 (lit by the world as usual) to 15 (as bright as in full light). The mask rides
 * in the texture's own PNG, in the private chunk {@code fkGl}, one level per pixel of the
 * whole strip, so every frame of an animation has its own. The chunk is a version byte, then
 * runs: a level and how many pixels in a row have it (LEB128). Everything is checked: the
 * chunk's CRC, one chunk only, levels, runs that add up to the picture exactly. The same
 * format is written by shared/skin-recipe's glow.rs.
 */
public final class Glow {
    public static final int FULL = 15;
    private static final int VERSION = 1;
    private static final int MAX_CHUNK = 512 * 1024;
    private static final byte[] SIGNATURE = {(byte) 0x89, 'P', 'N', 'G', '\r', '\n', 0x1A, '\n'};

    private Glow() {}

    /**
     * The levels of a PNG {@code width}×{@code height} large, one per pixel, or null when it has
     * no mask, nothing in it glows, or anything about it breaks the rules.
     */
    public static byte[] mask(byte[] png, int width, int height) {
        long pixels = (long) width * height;
        if (png == null || width <= 0 || height <= 0 || pixels > Rules.MAX_PIXELS) {
            return null;
        }
        int[] chunk = find(png);
        if (chunk == null) {
            return null;
        }
        byte[] levels = decode(png, chunk[0], chunk[1], (int) pixels);
        if (levels == null) {
            return null;
        }
        for (byte level : levels) {
            if (level != 0) {
                return levels;
            }
        }
        return null;
    }

    /**
     * A frame's glow as ARGB: the frame's own colour with the level as its alpha (15 is the
     * pixel's own) where it glows, nothing elsewhere: a glow is never more solid than its pixel. {@code levels} is
     * one per pixel of {@code argb}, both the frame's size. Null when nothing in it glows.
     */
    public static int[] frame(int[] argb, byte[] levels) {
        if (argb == null || levels == null || argb.length != levels.length) {
            return null;
        }
        int[] out = new int[argb.length];
        boolean any = false;
        for (int i = 0; i < argb.length; i++) {
            int level = levels[i];
            int alpha = level > 0 ? level * 17 * (argb[i] >>> 24) / 255 : 0;
            if (alpha > 0) {
                out[i] = alpha << 24 | (argb[i] & 0xFFFFFF);
                any = true;
            }
        }
        return any ? out : null;
    }

    /** Levels as ARGB alphas, for the pixel work a skin frame gets (the format before 1.8). */
    public static int[] asAlpha(byte[] levels, int from, int count) {
        int[] out = new int[count];
        for (int i = 0; i < count; i++) {
            out[i] = (levels[from + i] & 0xFF) << 24;
        }
        return out;
    }

    /** Alphas made by {@link #asAlpha} back as levels. */
    public static byte[] fromAlpha(int[] argb) {
        byte[] out = new byte[argb.length];
        for (int i = 0; i < argb.length; i++) {
            out[i] = (byte) Math.min(FULL, argb[i] >>> 24);
        }
        return out;
    }

    /** Offset and length of the one glow chunk's data, or null if there is none or two. */
    static int[] find(byte[] png) {
        if (png.length < SIGNATURE.length) {
            return null;
        }
        for (int i = 0; i < SIGNATURE.length; i++) {
            if (png[i] != SIGNATURE[i]) {
                return null;
            }
        }
        int at = SIGNATURE.length;
        int[] found = null;
        while (true) {
            if (png.length - at < 12) {
                return null;
            }
            long length = int32(png, at) & 0xFFFFFFFFL;
            if (length > png.length - at - 12) {
                return null;
            }
            int len = (int) length;
            boolean glow = png[at + 4] == 'f' && png[at + 5] == 'k' && png[at + 6] == 'G' && png[at + 7] == 'l';
            boolean end = png[at + 4] == 'I' && png[at + 5] == 'E' && png[at + 6] == 'N' && png[at + 7] == 'D';
            if (glow) {
                if (found != null || len > MAX_CHUNK) {
                    return null;
                }
                CRC32 crc = new CRC32();
                crc.update(png, at + 4, 4 + len);
                if ((int) crc.getValue() != int32(png, at + 8 + len)) {
                    return null;
                }
                found = new int[] {at + 8, len};
            }
            at += 12 + len;
            if (end) {
                return found;
            }
        }
    }

    /** The levels in a chunk's data, or null if it is not a mask of exactly this many pixels. */
    static byte[] decode(byte[] data, int from, int length, int pixels) {
        if (length < 1 || data[from] != VERSION) {
            return null;
        }
        byte[] out = new byte[pixels];
        int filled = 0;
        int at = from + 1;
        int end = from + length;
        while (at < end) {
            int level = data[at++] & 0xFF;
            if (level > FULL) {
                return null;
            }
            long run = 0;
            int shift = 0;
            while (true) {
                if (at >= end) {
                    return null;
                }
                int b = data[at++] & 0xFF;
                run |= (long) (b & 0x7F) << shift;
                if ((b & 0x80) == 0) {
                    break;
                }
                shift += 7;
                if (shift > 28) {
                    return null;
                }
            }
            if (run < 1 || run > pixels - filled) {
                return null;
            }
            if (level != 0) {
                java.util.Arrays.fill(out, filled, filled + (int) run, (byte) level);
            }
            filled += (int) run;
        }
        return filled == pixels ? out : null;
    }

    private static int int32(byte[] b, int at) {
        return (b[at] & 0xFF) << 24 | (b[at + 1] & 0xFF) << 16 | (b[at + 2] & 0xFF) << 8 | (b[at + 3] & 0xFF);
    }
}
