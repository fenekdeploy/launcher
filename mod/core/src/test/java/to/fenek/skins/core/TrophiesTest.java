package to.fenek.skins.core;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertTrue;

import com.google.gson.JsonParser;
import java.io.IOException;
import java.net.URL;
import java.net.URLClassLoader;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class TrophiesTest {
    @Test
    void aProfileWearsItsTrophiesAfterItsCosmetics() {
        Profile p = Profile.parse("Kira", new JsonParser().parse("{\"nick\":\"Kira\",\"trophies\":["
                + "{\"item\":\"minecraft:cake\",\"place\":\"hip_left\",\"form\":\"charm\"},"
                + "{\"item\":\"minecraft:cake\",\"place\":\"hip_left\",\"form\":\"charm\"},"
                + "{\"item\":\"create:wrench\",\"place\":\"back\",\"form\":\"back\"},"
                + "{\"item\":\"minecraft:bell\",\"place\":\"back\",\"form\":\"charm\"},"
                + "{\"item\":\"minecraft:../../x\",\"place\":\"hip_right\",\"form\":\"charm\"},"
                + "{\"item\":\"minecraft:bell\",\"place\":\"knee\",\"form\":\"charm\"},"
                + "{\"item\":\"minecraft:bell\",\"place\":\"hat\"},"
                + "{\"item\":\"Minecraft:Bell\",\"place\":\"hip_right\",\"form\":\"charm\"},"
                + "{\"place\":\"hip_right\"}, 7, null]}"));
        assertNotNull(p);
        assertEquals(2, p.decor.size());
        assertEquals("minecraft:cake", p.decor.get(0).trophy);
        assertEquals("waist", p.decor.get(0).slot);
        assertEquals("back", p.decor.get(1).slot);
        // Another place or item is another model; the same item shares its texture.
        Decor left = Trophies.of("minecraft:cake", "hip_left");
        Decor right = Trophies.of("minecraft:cake", "hip_right");
        assertEquals(left.texture, right.texture);
        assertTrue(!left.model.equals(right.model));
        assertTrue(p.sameAs(Profile.parse("Kira", new JsonParser().parse("{\"nick\":\"Kira\",\"trophies\":["
                + "{\"item\":\"minecraft:cake\",\"place\":\"hip_left\",\"form\":\"charm\"},"
                + "{\"item\":\"create:wrench\",\"place\":\"back\",\"form\":\"back\"}]}"))));
    }

    @Test
    void anItemWithoutAPictureShowsTheMedal() {
        Decor d = Trophies.of("nobody:nothing_here", "hip_right");
        Trophies.Icon icon = Trophies.icon(d.trophy);
        assertEquals(Trophies.medal().width, icon.image.width);
        assertTrue(!icon.block);
        DecorModel model = Trophies.model(d);
        assertNotNull(model);
        assertTrue(model.uses(DecorModel.Part.BODY));
        byte[] png = Trophies.png(d);
        Png.Image tex = Png.decode(png, 64);
        assertEquals(Trophies.TEX, tex.width);
    }

    @Test
    void thePictureComesFromTheGamesFiles(@TempDir Path dir) throws IOException {
        // A 32-pixel two-frame strip: the top square, drawn at 16.
        int[] argb = new int[32 * 64];
        for (int y = 0; y < 32; y++) {
            for (int x = 8; x < 24; x++) {
                argb[y * 32 + x] = 0xFF336699;
            }
        }
        Path file = dir.resolve("assets/fenektest/textures/item/star_00.png");
        Files.createDirectories(file.getParent());
        Files.write(file, Png.encode(32, 64, argb));
        // A block: its side, and its top beside it.
        int[] side = new int[16 * 16];
        java.util.Arrays.fill(side, 0xFF00AA00);
        Path block = dir.resolve("assets/fenektest/textures/block/turf_side.png");
        Files.createDirectories(block.getParent());
        Files.write(block, Png.encode(16, 16, side));
        java.util.Arrays.fill(side, 0xFF00FF00);
        Files.write(dir.resolve("assets/fenektest/textures/block/turf_top.png"), Png.encode(16, 16, side));
        ClassLoader before = Thread.currentThread().getContextClassLoader();
        try (URLClassLoader loader = new URLClassLoader(new URL[] {dir.toUri().toURL()}, null)) {
            Thread.currentThread().setContextClassLoader(loader);
            Trophies.Icon icon = Trophies.icon("fenektest:star");
            assertEquals(16, icon.image.width);
            assertEquals(16, icon.image.height);
            assertEquals(0xFF336699, icon.image.argb[8]);
            assertEquals(0, icon.image.argb[0]);
            assertTrue(!icon.block);
            assertSame(icon, Trophies.icon("fenektest:star"));
            // A charm: chain, ring and one solid rectangle pushed out.
            assertEquals(3, Trophies.modelJson(icon, "hip_left").getAsJsonArray("boxes").size());
            // On the back: the rectangle and the strap's two halves.
            assertEquals(3, Trophies.modelJson(icon, "back").getAsJsonArray("boxes").size());
            Trophies.Icon turf = Trophies.icon("fenektest:turf");
            assertTrue(turf.block);
            assertEquals(0xFF00FF00, turf.top.argb[0]);
            // A block: a cube on a chain.
            assertEquals(3, Trophies.modelJson(turf, "hip_right").getAsJsonArray("boxes").size());
            Png.Image tex = Png.decode(Trophies.png(Trophies.of("fenektest:turf", "hip_right")), 64);
            assertEquals(0xFF00AA00, tex.argb[0]);
            assertEquals(0xFF00FF00, tex.argb[16]);
            assertNotNull(Trophies.model(Trophies.of("fenektest:star", "back")));
        } finally {
            Thread.currentThread().setContextClassLoader(before);
        }
    }

    /** The respawn anchor, the crafter: no texture is named after the item, its model names them. */
    @Test
    void aBlockWithoutATextureOfItsNameIsFoundByItsModel(@TempDir Path dir) throws IOException {
        write(dir, "items/anchor.json", "{\"model\":{\"type\":\"minecraft:select\",\"cases\":[{\"model\":{\"model\":\"fenektest:block/no\"}}],"
                + "\"fallback\":{\"type\":\"minecraft:model\",\"model\":\"fenektest:block/anchor_0\"}}}");
        write(dir, "models/block/anchor_0.json", "{\"parent\":\"block/cube_bottom_top\",\"textures\":"
                + "{\"side\":\"#a\",\"a\":\"fenektest:block/anchor_side0\",\"top\":{\"sprite\":\"fenektest:block/anchor_up\"}}}");
        write(dir, "models/item/wrench.json", "{\"parent\":\"item/handheld\",\"textures\":{\"layer0\":\"fenektest:item/tools/wrench\"}}");
        write(dir, "models/item/loop.json", "{\"parent\":\"fenektest:item/loop\",\"textures\":{\"side\":\"#side\"}}");
        write(dir, "models/item/climbs.json", "{\"parent\":\"block/block\",\"textures\":{\"side\":\"fenektest:../anchor\"}}");
        write(dir, "models/item/junk.json", "{\"textures\":[1]");
        write(dir, "models/item/head.json", "{\"parent\":\"block/block\",\"textures\":{\"particle\":\"fenektest:block/anchor_up\"}}");
        paint(dir, "block/anchor_side0", 0xFF220044);
        paint(dir, "block/anchor_up", 0xFF8800FF);
        paint(dir, "item/tools/wrench", 0xFF999999);
        ClassLoader before = Thread.currentThread().getContextClassLoader();
        try (URLClassLoader loader = new URLClassLoader(new URL[] {dir.toUri().toURL()}, null)) {
            Thread.currentThread().setContextClassLoader(loader);
            Trophies.Icon anchor = Trophies.icon("fenektest:anchor");
            assertTrue(anchor.block);
            assertEquals(0xFF220044, anchor.image.argb[0]);
            assertEquals(0xFF8800FF, anchor.top.argb[0]);
            Trophies.Icon wrench = Trophies.icon("fenektest:wrench");
            assertTrue(!wrench.block);
            assertEquals(0xFF999999, wrench.image.argb[0]);
            for (String odd : new String[] {"loop", "climbs", "junk", "head"}) {
                assertEquals(Trophies.medal().height, Trophies.icon("fenektest:" + odd).image.height, odd);
            }
        } finally {
            Thread.currentThread().setContextClassLoader(before);
        }
    }

    /** A sensor is half a cube; a rod's side is no cube at all. */
    @Test
    void aLowBlockIsALowCubeAndARodIsFlat(@TempDir Path dir) throws IOException {
        int[] low = new int[256];
        int[] rod = new int[256];
        for (int i = 0; i < 256; i++) {
            low[i] = i < 128 ? 0 : 0xFF123456;
            rod[i] = i % 16 < 3 ? 0xFF654321 : 0;
        }
        Path block = Files.createDirectories(dir.resolve("assets/fenektest/textures/block"));
        Files.write(block.resolve("low.png"), Png.encode(16, 16, low));
        Files.write(block.resolve("rod.png"), Png.encode(16, 16, rod));
        ClassLoader before = Thread.currentThread().getContextClassLoader();
        try (URLClassLoader loader = new URLClassLoader(new URL[] {dir.toUri().toURL()}, null)) {
            Thread.currentThread().setContextClassLoader(loader);
            Trophies.Icon sensor = Trophies.icon("fenektest:low");
            assertTrue(sensor.block);
            com.google.gson.JsonObject cube = Trophies.modelJson(sensor, "hip_right").getAsJsonArray("boxes").get(2)
                    .getAsJsonObject();
            assertEquals(-11.9f, cube.getAsJsonArray("pivot").get(1).getAsFloat(), 0.001f);
            assertEquals(-0.5f, cube.getAsJsonArray("from").get(1).getAsFloat(), 0.001f);
            assertEquals(8, cube.getAsJsonArray("uv").get(0).getAsJsonArray().get(1).getAsInt());
            assertTrue(!Trophies.icon("fenektest:rod").block);
            assertEquals(3, Trophies.icon("fenektest:rod").image.width);
        } finally {
            Thread.currentThread().setContextClassLoader(before);
        }
    }

    private static void write(Path dir, String name, String text) throws IOException {
        Path file = dir.resolve("assets/fenektest/" + name);
        Files.createDirectories(file.getParent());
        Files.write(file, text.getBytes(java.nio.charset.StandardCharsets.UTF_8));
    }

    private static void paint(Path dir, String name, int colour) throws IOException {
        Path file = dir.resolve("assets/fenektest/textures/" + name + ".png");
        Files.createDirectories(file.getParent());
        int[] argb = new int[16 * 16];
        java.util.Arrays.fill(argb, colour);
        Files.write(file, Png.encode(16, 16, argb));
    }

    @Test
    void aBusyIconStaysWithinTheBoxes() {
        int[] argb = new int[16 * 16];
        for (int i = 0; i < argb.length; i++) {
            argb[i] = (i + i / 16) % 2 == 0 ? 0xFFFFFFFF : 0;
        }
        Trophies.Icon checker = new Trophies.Icon(new Png.Image(16, 16, argb), null, false);
        for (String place : Trophies.PLACES) {
            assertEquals(DecorModel.MAX_BOXES, Trophies.modelJson(checker, place).getAsJsonArray("boxes").size());
            assertNotNull(DecorModel.parse(Trophies.modelJson(checker, place)));
        }
        List<float[]> faces = new ArrayList<>();
        DecorModel.parse(Trophies.modelJson(new Trophies.Icon(Trophies.medal(), null, false), "hip_right"))
                .emit(0, null, (part, xyz, uv, normal) -> faces.add(xyz));
        assertTrue(faces.size() > 6);
        assertNull(Trophies.of("minecraft:cake", "pocket"));
        assertNull(Trophies.of("minecraft:cake", "hat"));
    }
}
