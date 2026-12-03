package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.io.ByteArrayOutputStream;
import java.util.Arrays;
import java.util.zip.CRC32;
import org.junit.jupiter.api.Test;

class GlowTest {
    /** A 4×4 mask as shared/skin-recipe's glow.rs writes it: ten dark, two lit, four dark. */
    private static final byte[] MASK = {1, 0, 10, 15, 2, 0, 4};

    /** A real 4×4 PNG with these chunks put in before IEND. */
    private static byte[] withChunks(byte[]... data) {
        byte[] png = PngTest.png(4, 4);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        out.write(png, 0, png.length - 12);
        for (byte[] d : data) {
            chunk(out, "fkGl", d);
        }
        out.write(png, png.length - 12, 12);
        return out.toByteArray();
    }

    private static void chunk(ByteArrayOutputStream out, String type, byte[] data) {
        byte[] head = {(byte) (data.length >>> 24), (byte) (data.length >>> 16), (byte) (data.length >>> 8),
            (byte) data.length};
        out.write(head, 0, 4);
        byte[] kind = type.getBytes(java.nio.charset.StandardCharsets.US_ASCII);
        out.write(kind, 0, 4);
        out.write(data, 0, data.length);
        CRC32 crc = new CRC32();
        crc.update(kind);
        crc.update(data);
        int c = (int) crc.getValue();
        out.write(new byte[] {(byte) (c >>> 24), (byte) (c >>> 16), (byte) (c >>> 8), (byte) c}, 0, 4);
    }

    @Test
    void readsTheMask() {
        byte[] levels = Glow.mask(withChunks(MASK), 4, 4);
        byte[] expected = new byte[16];
        expected[10] = 15;
        expected[11] = 15;
        assertArrayEquals(expected, levels);
    }

    @Test
    void noMaskOrADarkOneIsNone() {
        assertNull(Glow.mask(PngTest.png(4, 4), 4, 4));
        assertNull(Glow.mask(withChunks(new byte[] {1, 0, 16}), 4, 4));
    }

    @Test
    void junkIsRefused() {
        byte[][] junk = {
            {},
            {2, 0, 16}, // another version
            {1, 16, 16}, // a level above 15
            {1, 0, 0, 15, 16}, // an empty run
            {1, 15, 15}, // too few pixels
            {1, 15, 17}, // too many
            {1, 15, (byte) 0x80}, // a number cut short
            {1, 15, (byte) 0xff, (byte) 0xff, (byte) 0xff, (byte) 0xff, 0x7f}, // huge
            {1, 15, (byte) 0x90, (byte) 0x80, (byte) 0x80, (byte) 0x80, (byte) 0x80, 1}, // too long
        };
        for (byte[] data : junk) {
            assertNull(Glow.mask(withChunks(data), 4, 4), Arrays.toString(data));
        }
        // Two chunks, a bad CRC, a size it does not fit, a cut file.
        assertNull(Glow.mask(withChunks(MASK, MASK), 4, 4));
        byte[] bad = withChunks(MASK);
        bad[bad.length - 13] ^= 1;
        assertNull(Glow.mask(bad, 4, 4));
        assertNull(Glow.mask(withChunks(MASK), 8, 2 * 4));
        byte[] good = withChunks(MASK);
        assertNull(Glow.mask(Arrays.copyOf(good, good.length - 1), 4, 4));
        assertNull(Glow.mask(new byte[] {1, 2, 3}, 4, 4));
        assertNull(Glow.mask(good, 0, 4));
        assertNull(Glow.mask(good, 1 << 16, 1 << 16));
    }

    @Test
    void aFrameGlowsInItsOwnColour() {
        int[] argb = {0xFF112233, 0x00445566, 0x80778899, 0xFFAABBCC};
        byte[] levels = {15, 15, 1, 0};
        assertArrayEquals(new int[] {0xFF112233, 0, 0x11778899, 0}, Glow.frame(argb, levels));
        assertNull(Glow.frame(argb, new byte[4]));
        assertNull(Glow.frame(argb, new byte[3]));
    }

    @Test
    void levelsSurviveThePixelWork() {
        byte[] levels = {0, 3, 15, 9};
        assertArrayEquals(levels, Glow.fromAlpha(Glow.asAlpha(levels, 0, 4)));
        assertEquals(15 << 24, Glow.asAlpha(levels, 2, 1)[0]);
    }
}
