package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertArrayEquals;
import static org.junit.jupiter.api.Assertions.assertNull;

import java.awt.image.BufferedImage;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.util.Arrays;
import javax.imageio.ImageIO;
import org.junit.jupiter.api.Test;

class PngTest {
    static byte[] png(int width, int height) {
        try {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            ImageIO.write(new BufferedImage(width, height, BufferedImage.TYPE_INT_ARGB), "png", out);
            return out.toByteArray();
        } catch (IOException e) {
            throw new IllegalStateException(e);
        }
    }

    @Test
    void readsTheHeader() {
        assertArrayEquals(new int[] {64, 32}, Png.size(png(64, 32)));
        assertArrayEquals(new int[] {512, 4096}, Png.size(png(512, 4096)));
    }

    @Test
    void refusesJunk() {
        byte[] good = png(64, 64);
        assertNull(Png.size(null));
        assertNull(Png.size(new byte[0]));
        assertNull(Png.size(Arrays.copyOf(good, 20)));
        assertNull(Png.size("GIF89a not a png at all, just text".getBytes()));
        byte[] wrongChunk = good.clone();
        wrongChunk[12] = 'X';
        assertNull(Png.size(wrongChunk));
        byte[] negative = good.clone();
        negative[16] = (byte) 0x80;
        assertNull(Png.size(negative));
    }

    @Test
    void decodesWhatItEncodesAndWhatImageIoWrites() throws IOException {
        int[] argb = new int[16 * 12];
        for (int i = 0; i < argb.length; i++) {
            argb[i] = i % 5 == 0 ? 0 : 0xFF000000 | i * 0x010203;
        }
        Png.Image back = Png.decode(Png.encode(16, 12, argb), 16);
        assertArrayEquals(argb, back.argb);
        // Another writer's filters and a palette image both read the same pixels.
        BufferedImage rgba = new BufferedImage(16, 12, BufferedImage.TYPE_INT_ARGB);
        rgba.setRGB(0, 0, 16, 12, argb, 0, 16);
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        ImageIO.write(rgba, "png", out);
        assertArrayEquals(argb, Png.decode(out.toByteArray(), 16).argb);
        // Two bits a pixel, with a see-through colour.
        java.awt.image.IndexColorModel colours = new java.awt.image.IndexColorModel(2, 4,
                new byte[] {0, (byte) 255, 0, 10}, new byte[] {0, (byte) 255, 0, 20},
                new byte[] {0, (byte) 255, (byte) 200, 30}, new byte[] {(byte) 255, (byte) 255, (byte) 255, 0});
        BufferedImage indexed = new BufferedImage(10, 3, BufferedImage.TYPE_BYTE_BINARY, colours);
        indexed.setRGB(1, 1, 0xFFFFFFFF);
        indexed.setRGB(2, 1, 0xFF0000C8);
        out.reset();
        ImageIO.write(indexed, "png", out);
        Png.Image two = Png.decode(out.toByteArray(), 16);
        org.junit.jupiter.api.Assertions.assertEquals(0xFFFFFFFF, two.argb[11]);
        org.junit.jupiter.api.Assertions.assertEquals(0xFF0000C8, two.argb[12]);
        org.junit.jupiter.api.Assertions.assertEquals(0xFF000000, two.argb[0]);
    }

    @Test
    void refusesWhatItCannotDecode() {
        byte[] good = Png.encode(4, 4, new int[16]);
        assertNull(Png.decode(good, 3));
        assertNull(Png.decode(Arrays.copyOf(good, good.length - 20), 16));
        byte[] interlaced = good.clone();
        interlaced[28] = 1;
        assertNull(Png.decode(interlaced, 16));
        byte[] sixteenBit = good.clone();
        sixteenBit[24] = 16;
        assertNull(Png.decode(sixteenBit, 16));
        assertNull(Png.decode("not a png".getBytes(), 16));
    }
}
