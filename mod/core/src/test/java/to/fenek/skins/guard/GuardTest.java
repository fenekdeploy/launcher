package to.fenek.skins.guard;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import to.fenek.skins.guard.Guard.Kind;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;
import java.util.UUID;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class GuardTest {
    @TempDir
    Path dir;

    @Test
    void onlyAnAbsoluteFileTurnsItOn() {
        assertNull(Guard.from(null));
        assertNull(Guard.from(""));
        assertNull(Guard.from("guard.jsonl"), "relative");
        assertNull(Guard.from("/a\0b"));
        StringBuilder longer = new StringBuilder(dir.toString());
        while (longer.length() <= 4096) {
            longer.append("/x");
        }
        assertNull(Guard.from(longer.toString()));
        assertNotNull(Guard.from(dir.resolve("guard.jsonl").toString()));
    }

    @Test
    void aStoppedThingIsWrittenOnceAndStaysStopped() throws Exception {
        Path file = dir.resolve("run").resolve("guard.jsonl");
        Guard guard = Guard.from(file.toString());
        assertNotNull(guard);
        UUID crow = UUID.randomUUID();
        assertFalse(guard.stopped(crow));
        assertFalse(guard.stopped(null));
        RuntimeException error = new RuntimeException("secret words", new IllegalStateException("inner"));
        assertTrue(guard.stop(Kind.ENTITY, crow, "alexsmobs:crow", "minecraft:overworld", 10.7, 64, -3.2, error));
        assertTrue(guard.stopped(crow));
        assertTrue(guard.stop(Kind.ENTITY, crow, "alexsmobs:crow", "minecraft:overworld", 10, 64, -3, error), "again");
        assertEquals(1, guard.count());

        Object stack = new Object();
        assertFalse(guard.stoppedItem(stack));
        assertTrue(guard.stop(Kind.ITEM, stack, "minecraft:clock", null, 0, 0, 0, null));
        assertTrue(guard.stoppedItem(stack));
        assertFalse(guard.stoppedItem(new Object()));
        assertFalse(guard.stop(Kind.BLOCK, null, "minecraft:brewing_stand", null, 0, 0, 0, null));

        List<String> lines = Files.readAllLines(file, StandardCharsets.UTF_8);
        assertEquals(2, lines.size());
        String first = lines.get(0);
        assertTrue(first.startsWith("{\"kind\":\"entity\",\"id\":\"alexsmobs:crow\",\"dimension\":\"minecraft:overworld\","
            + "\"x\":10,\"y\":64,\"z\":-4,\"error\":\"java.lang.IllegalStateException\",\"count\":1,\"at\":"), first);
        assertTrue(first.endsWith("}"), first);
        assertFalse(first.contains("secret") || first.contains("inner"), "never the message");
        assertTrue(lines.get(1).startsWith("{\"kind\":\"item\",\"id\":\"minecraft:clock\",\"x\":0,"), lines.get(1));
        try (java.util.stream.Stream<Path> left = Files.list(file.getParent())) {
            assertEquals(1, left.count(), "no temporary file left");
        }
    }

    @Test
    void aBlockEntityIsStoppedByItsPlace() {
        Guard guard = Guard.from(dir.resolve("guard.jsonl").toString());
        assertNotNull(guard);
        Object overworld = "overworld key";
        assertFalse(guard.stoppedBlock(overworld, 42L));
        assertTrue(guard.stop(Kind.BLOCK, Guard.place(overworld, 42L), "minecraft:brewing_stand", "minecraft:overworld",
            1, 2, 3, null));
        assertTrue(guard.stoppedBlock(overworld, 42L));
        assertFalse(guard.stoppedBlock(overworld, 43L));
        assertFalse(guard.stoppedBlock("nether key", 42L));
        assertFalse(guard.stoppedBlock(null, 42L));
        // The same place in a world opened later, or another block put there, ticks.
        assertFalse(guard.stoppedBlock(new String("overworld key"), 42L));
        assertTrue(guard.sameBlock(overworld, 42L, "minecraft:brewing_stand"));
        assertFalse(guard.sameBlock(overworld, 42L, "minecraft:furnace"));
        assertFalse(guard.stoppedBlock(overworld, 42L));
    }

    @Test
    void aHerdOfOneKindIsOneLine() throws Exception {
        Path file = dir.resolve("guard.jsonl");
        Guard guard = Guard.from(file.toString());
        assertNotNull(guard);
        for (int i = 0; i < 300; i++) {
            assertTrue(guard.stop(Kind.ENTITY, UUID.randomUUID(), "minecraft:pig", "minecraft:overworld", i, 70, 0, null));
        }
        assertEquals(300, guard.count());
        List<String> lines = guard.lines();
        assertEquals(1, lines.size());
        assertTrue(lines.get(0).contains("\"x\":0,") && lines.get(0).contains("\"count\":300,"), lines.get(0));
        // The file is written at 256 of the kind; the rest at the game's end.
        assertTrue(Files.readAllLines(file, StandardCharsets.UTF_8).get(0).contains("\"count\":256,"));
    }

    @Test
    void pastTheMostABrokenThingCrashesAgain() throws Exception {
        Path file = dir.resolve("guard.jsonl");
        Guard guard = Guard.from(file.toString());
        assertNotNull(guard);
        for (int i = 0; i < Guard.MOST; i++) {
            assertTrue(guard.stop(Kind.BLOCK, "overworld " + i, "mod:block" + i, "w", i, 0, 0, null));
        }
        assertFalse(guard.stop(Kind.BLOCK, "overworld more", "mod:another", "w", 0, 0, 0, null));
        assertFalse(guard.stopped("overworld more"));
        assertTrue(guard.stop(Kind.BLOCK, "overworld again", "mod:block3", "w", 0, 0, 0, null), "a kind already seen");
        assertTrue(guard.stopped("overworld 3"));
        assertEquals(Guard.MOST, Files.readAllLines(file, StandardCharsets.UTF_8).size());

        Guard many = Guard.from(dir.resolve("many.jsonl").toString());
        assertNotNull(many);
        for (int i = 0; i < Guard.MOST_THINGS; i++) {
            assertTrue(many.stop(Kind.ENTITY, i, "minecraft:pig", null, 0, 0, 0, null));
        }
        assertFalse(many.stop(Kind.ENTITY, -1, "minecraft:pig", null, 0, 0, 0, null));
    }

    @Test
    void wordsAreQuotedPlainAndBounded() {
        assertEquals("\"a\\\"b\\\\c\"", Guard.quote("a\"b\\c"));
        assertEquals("\"ab\"", Guard.quote("a\n\u0000\u202eb\u2066\u061c"));
        assertEquals("\"\"", Guard.quote(null));
        assertEquals("\"x\"", Guard.quote("x\ud83d\ude00"));
        StringBuilder many = new StringBuilder();
        for (int i = 0; i < 1000; i++) {
            many.append('a');
        }
        assertEquals(Guard.MAX_TEXT + 2, Guard.quote(many.toString()).length());
        String json = Guard.start(Kind.BLOCK, "m:\"}", "\n", Double.NaN, Double.POSITIVE_INFINITY, -1e300, null);
        assertTrue(json.contains("\"id\":\"m:\\\"}\",\"dimension\":\"\",\"x\":0,\"y\":30000000,\"z\":-30000000,\"error\":\"\""),
            json);
    }

    @Test
    void aDimensionIsNamedByItsId() {
        assertEquals("minecraft:the_nether", Guard.dimension("ResourceKey[minecraft:dimension / minecraft:the_nether]"));
        assertEquals("other", Guard.dimension("other"));
        assertEquals("null", Guard.dimension(null));
    }

    @Test
    void anItemIsNamedByItsId() {
        assertEquals("minecraft:clock", Guard.idOf("item.minecraft.clock"));
        assertEquals("mod:chest.big", Guard.idOf("block.mod.chest.big"));
        assertEquals("plain", Guard.idOf("plain"));
        assertEquals("item.", Guard.idOf("item."));
        assertEquals("item.x.", Guard.idOf("item.x."));
        assertEquals("null", Guard.idOf(null));
    }

    @Test
    void anOldGamesNamesBecomeIds() {
        assertEquals("pig", Guard.legacyId("Pig"));
        assertEquals("minecraft:chest", Guard.legacyId("minecraft:chest"));
        assertEquals("alexsmobs:crow", Guard.legacyId("alexsmobs.Crow"));
        assertEquals("clock", Guard.legacyId("item.clock"));
        assertEquals("stone", Guard.legacyId("tile.stone"));
        assertEquals("thaumcraft:wand.casting", Guard.legacyId("item.thaumcraft.wand.casting"));
        assertEquals("mod:a_b", Guard.legacyId("mod:a:b"));
        assertEquals("_a", Guard.legacyId(":a"));
        assertEquals("a_b__", Guard.legacyId("A b\u202e\n"));
        assertEquals("unknown", Guard.legacyId(null));
        assertEquals("unknown", Guard.legacyId(""));
        assertEquals(Guard.MAX_TEXT, Guard.legacyId(new String(new char[500]).replace('\0', 'x')).length());
        assertEquals("minecraft:overworld", Guard.legacyDimension(0));
        assertEquals("minecraft:the_nether", Guard.legacyDimension(-1));
        assertEquals("minecraft:the_end", Guard.legacyDimension(1));
        assertEquals("dimension_7", Guard.legacyDimension(7));
        assertEquals("dimension_m2147483648", Guard.legacyDimension(Integer.MIN_VALUE));
        assertEquals(0L, Guard.legacyPlace(0, 0, 0));
        assertEquals(1L << 26, Guard.legacyPlace(0, 1, 0));
        assertEquals(-1L, Guard.legacyPlace(-1, -1, -1));
    }

    @Test
    void outOfMemoryIsNeverStopped() {
        assertTrue(Guard.stoppable(new NullPointerException()));
        assertTrue(Guard.stoppable(new StackOverflowError()));
        assertTrue(Guard.stoppable(new NoSuchMethodError()));
        assertFalse(Guard.stoppable(new OutOfMemoryError()));
        assertFalse(Guard.stoppable(null));
        Exception checked = new java.io.IOException();
        try {
            throw Guard.rethrow(checked);
        } catch (Exception e) {
            assertTrue(e == checked);
        }
    }

    @Test
    void theCauseIsTheDeepestClass() {
        assertEquals("", Guard.cause(null));
        assertEquals("java.lang.Error", Guard.cause(new Error()));
        Throwable loop = new RuntimeException();
        Throwable top = new IllegalArgumentException(loop);
        loop.initCause(top);
        assertNotNull(Guard.cause(top), "a loop of causes ends");
    }
}
