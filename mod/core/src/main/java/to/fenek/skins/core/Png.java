package to.fenek.skins.core;

import java.io.ByteArrayOutputStream;
import java.util.zip.CRC32;
import java.util.zip.DataFormatException;
import java.util.zip.Deflater;
import java.util.zip.Inflater;

/**
 * The size a PNG declares, read from its header before anything decodes it; and a small
 * decoder and encoder for the trophies' icons, which need no game or desktop classes.
 */
public final class Png {
    private static final byte[] SIGNATURE = {(byte) 0x89, 'P', 'N', 'G', '\r', '\n', 0x1A, '\n'};

    private Png() {}

    /** Width and height from the IHDR chunk, or null if this is not a PNG. */
    public static int[] size(byte[] png) {
        if (png == null || png.length < 33) {
            return null;
        }
        for (int i = 0; i < SIGNATURE.length; i++) {
            if (png[i] != SIGNATURE[i]) {
                return null;
            }
        }
        if (int32(png, 8) != 13
                || png[12] != 'I'
                || png[13] != 'H'
                || png[14] != 'D'
                || png[15] != 'R') {
            return null;
        }
        int width = int32(png, 16);
        int height = int32(png, 20);
        return width > 0 && height > 0 ? new int[] {width, height} : null;
    }

    /** Decoded pixels: ARGB, row by row. */
    public static final class Image {
        public final int width;
        public final int height;
        public final int[] argb;

        Image(int width, int height, int[] argb) {
            this.width = width;
            this.height = height;
            this.argb = argb;
        }
    }

    /**
     * The pixels of a small PNG (8-bit or palette, not interlaced, at most {@code maxSide}
     * a side), or null for anything else or anything broken.
     */
    public static Image decode(byte[] png, int maxSide) {
        int[] size = size(png);
        if (size == null || size[0] > maxSide || size[1] > maxSide) {
            return null;
        }
        int width = size[0];
        int height = size[1];
        int depth = png[24] & 0xFF;
        int type = png[25] & 0xFF;
        if (png[26] != 0 || png[27] != 0 || png[28] != 0) {
            return null; // Another compression, filter method or interlacing.
        }
        int channels;
        switch (type) {
            case 0: channels = 1; break;
            case 2: channels = 3; break;
            case 3: channels = 1; break;
            case 4: channels = 2; break;
            case 6: channels = 4; break;
            default: return null;
        }
        if (type == 3 ? !(depth == 1 || depth == 2 || depth == 4 || depth == 8) : depth != 8) {
            return null;
        }
        int[] palette = null;
        byte[] alpha = null;
        ByteArrayOutputStream data = new ByteArrayOutputStream();
        int at = 8;
        while (at + 12 <= png.length) {
            int length = int32(png, at);
            if (length < 0 || length > png.length - at - 12) {
                return null;
            }
            String kind = new String(png, at + 4, 4, java.nio.charset.StandardCharsets.US_ASCII);
            int body = at + 8;
            if (kind.equals("PLTE")) {
                if (length % 3 != 0 || length > 768) {
                    return null;
                }
                palette = new int[length / 3];
                for (int i = 0; i < palette.length; i++) {
                    palette[i] = 0xFF000000 | (png[body + i * 3] & 0xFF) << 16
                            | (png[body + i * 3 + 1] & 0xFF) << 8 | (png[body + i * 3 + 2] & 0xFF);
                }
            } else if (kind.equals("tRNS") && type == 3) {
                alpha = java.util.Arrays.copyOfRange(png, body, body + Math.min(length, 256));
            } else if (kind.equals("IDAT")) {
                data.write(png, body, length);
            } else if (kind.equals("IEND")) {
                break;
            }
            at = body + length + 4;
        }
        if (type == 3 && palette == null) {
            return null;
        }
        int bits = channels * depth;
        int stride = (width * bits + 7) / 8;
        int step = Math.max(1, bits / 8);
        byte[] raw = new byte[(stride + 1) * height];
        Inflater inflater = new Inflater();
        try {
            inflater.setInput(data.toByteArray());
            int got = 0;
            while (got < raw.length && !inflater.finished()) {
                int n = inflater.inflate(raw, got, raw.length - got);
                if (n == 0 && (inflater.needsInput() || inflater.needsDictionary())) {
                    break;
                }
                got += n;
            }
            if (got != raw.length) {
                return null;
            }
        } catch (DataFormatException e) {
            return null;
        } finally {
            inflater.end();
        }
        byte[] prev = new byte[stride];
        byte[] row = new byte[stride];
        int[] argb = new int[width * height];
        for (int y = 0; y < height; y++) {
            int filter = raw[y * (stride + 1)] & 0xFF;
            System.arraycopy(raw, y * (stride + 1) + 1, row, 0, stride);
            for (int i = 0; i < stride; i++) {
                int a = i >= step ? row[i - step] & 0xFF : 0;
                int b = prev[i] & 0xFF;
                int c = i >= step ? prev[i - step] & 0xFF : 0;
                int add;
                switch (filter) {
                    case 0: add = 0; break;
                    case 1: add = a; break;
                    case 2: add = b; break;
                    case 3: add = (a + b) / 2; break;
                    case 4: add = paeth(a, b, c); break;
                    default: return null;
                }
                row[i] = (byte) (row[i] + add);
            }
            for (int x = 0; x < width; x++) {
                int p;
                if (type == 3) {
                    int index = (row[x * depth / 8] & 0xFF) >> (8 - depth - (x * depth) % 8) & ((1 << depth) - 1);
                    if (index >= palette.length) {
                        return null;
                    }
                    int alphaOf = alpha != null && index < alpha.length ? alpha[index] & 0xFF : 0xFF;
                    p = palette[index] & 0xFFFFFF | alphaOf << 24;
                } else {
                    int o = x * channels;
                    int r = row[o] & 0xFF;
                    if (type == 0) {
                        p = 0xFF000000 | r << 16 | r << 8 | r;
                    } else if (type == 4) {
                        p = (row[o + 1] & 0xFF) << 24 | r << 16 | r << 8 | r;
                    } else {
                        int g = row[o + 1] & 0xFF;
                        int bl = row[o + 2] & 0xFF;
                        int al = type == 6 ? row[o + 3] & 0xFF : 0xFF;
                        p = al << 24 | r << 16 | g << 8 | bl;
                    }
                }
                argb[y * width + x] = p;
            }
            byte[] swap = prev;
            prev = row;
            row = swap;
        }
        return new Image(width, height, argb);
    }

    private static int paeth(int a, int b, int c) {
        int p = a + b - c;
        int pa = Math.abs(p - a);
        int pb = Math.abs(p - b);
        int pc = Math.abs(p - c);
        return pa <= pb && pa <= pc ? a : pb <= pc ? b : c;
    }

    /** An 8-bit RGBA PNG of these ARGB pixels. */
    public static byte[] encode(int width, int height, int[] argb) {
        byte[] raw = new byte[(width * 4 + 1) * height];
        int o = 0;
        for (int y = 0; y < height; y++) {
            raw[o++] = 0;
            for (int x = 0; x < width; x++) {
                int p = argb[y * width + x];
                raw[o++] = (byte) (p >> 16);
                raw[o++] = (byte) (p >> 8);
                raw[o++] = (byte) p;
                raw[o++] = (byte) (p >>> 24);
            }
        }
        Deflater deflater = new Deflater();
        ByteArrayOutputStream packed = new ByteArrayOutputStream();
        try {
            deflater.setInput(raw);
            deflater.finish();
            byte[] buf = new byte[4096];
            while (!deflater.finished()) {
                packed.write(buf, 0, deflater.deflate(buf));
            }
        } finally {
            deflater.end();
        }
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(SIGNATURE, 0, SIGNATURE.length);
        byte[] head = new byte[13];
        put32(head, 0, width);
        put32(head, 4, height);
        head[8] = 8;
        head[9] = 6;
        chunk(out, "IHDR", head);
        chunk(out, "IDAT", packed.toByteArray());
        chunk(out, "IEND", new byte[0]);
        return out.toByteArray();
    }

    private static void chunk(ByteArrayOutputStream out, String kind, byte[] body) {
        byte[] head = new byte[8];
        put32(head, 0, body.length);
        byte[] name = kind.getBytes(java.nio.charset.StandardCharsets.US_ASCII);
        System.arraycopy(name, 0, head, 4, 4);
        out.write(head, 0, 8);
        out.write(body, 0, body.length);
        CRC32 crc = new CRC32();
        crc.update(name, 0, 4);
        crc.update(body, 0, body.length);
        byte[] sum = new byte[4];
        put32(sum, 0, (int) crc.getValue());
        out.write(sum, 0, 4);
    }

    private static void put32(byte[] b, int at, int v) {
        b[at] = (byte) (v >>> 24);
        b[at + 1] = (byte) (v >>> 16);
        b[at + 2] = (byte) (v >>> 8);
        b[at + 3] = (byte) v;
    }

    private static int int32(byte[] b, int at) {
        return (b[at] & 0xFF) << 24 | (b[at + 1] & 0xFF) << 16 | (b[at + 2] & 0xFF) << 8 | (b[at + 3] & 0xFF);
    }
}
