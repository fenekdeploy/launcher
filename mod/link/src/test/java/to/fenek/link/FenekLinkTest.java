package to.fenek.link;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertNull;
import static org.junit.jupiter.api.Assertions.assertTrue;

import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.List;
import java.util.jar.Attributes;
import java.util.jar.JarOutputStream;
import java.util.jar.Manifest;
import java.util.zip.ZipEntry;
import org.junit.jupiter.api.Test;
import org.junit.jupiter.api.io.TempDir;

class FenekLinkTest {
    @TempDir Path dir;

    private Path jar(String name, String entry, String text, String manifestVersion) throws IOException {
        Path jar = dir.resolve(name);
        Manifest manifest = new Manifest();
        manifest.getMainAttributes().put(Attributes.Name.MANIFEST_VERSION, "1.0");
        if (manifestVersion != null) {
            manifest.getMainAttributes().put(Attributes.Name.IMPLEMENTATION_VERSION, manifestVersion);
        }
        try (OutputStream file = Files.newOutputStream(jar); JarOutputStream out = new JarOutputStream(file, manifest)) {
            if (entry != null) {
                out.putNextEntry(new ZipEntry(entry));
                out.write(text.getBytes(StandardCharsets.UTF_8));
                out.closeEntry();
            }
        }
        return jar;
    }

    private Path multiEntryJar(String name, String[][] entries, String manifestVersion) throws IOException {
        Path jar = dir.resolve(name);
        Manifest manifest = new Manifest();
        manifest.getMainAttributes().put(Attributes.Name.MANIFEST_VERSION, "1.0");
        if (manifestVersion != null) {
            manifest.getMainAttributes().put(Attributes.Name.IMPLEMENTATION_VERSION, manifestVersion);
        }
        try (OutputStream file = Files.newOutputStream(jar); JarOutputStream out = new JarOutputStream(file, manifest)) {
            for (String[] pair : entries) {
                out.putNextEntry(new ZipEntry(pair[0]));
                out.write(pair[1].getBytes(StandardCharsets.UTF_8));
                out.closeEntry();
            }
        }
        return jar;
    }

    @Test
    void readsFabricAndNeoForgeJarsAndTheirSums() throws IOException {
        Path fabric = jar("sodium.jar", "fabric.mod.json", "{\"id\":\"sodium\",\"version\":\"0.7.0+mc26.4\"}", null);
        ModJar a = ModJar.read(fabric, "fabric");
        assertNotNull(a);
        assertEquals("sodium", a.id);
        assertEquals("0.7.0+mc26.4", a.version);
        assertEquals(128, a.sha512.length());
        assertEquals(40, a.sha1.length());
        assertEquals(ModJar.hex(ModJar.digest("SHA-1").digest(Files.readAllBytes(fabric))), a.sha1);

        String toml = "modLoader=\"javafml\"\n[[mods]]\nmodId=\"jei\"\nversion=\"${file.jarVersion}\"\n[[dependencies.jei]]\nmodId=\"neoforge\"\n";
        ModJar b = ModJar.read(jar("jei.jar", "META-INF/neoforge.mods.toml", toml, "19.21.0.247"), "neoforge");
        assertNotNull(b);
        assertEquals("jei", b.id);
        assertEquals("19.21.0.247", b.version);

        ModJar c = ModJar.read(jar("old.jar", "META-INF/mods.toml", "[[mods]]\nmodId=\"create\"\nversion=\"6.0.1\"\n", null), "neoforge");
        assertNotNull(c);
        assertEquals("6.0.1", c.version);
    }

    @Test
    void readsOnlyMetadataMatchingTheActiveLoaderAndSkipsInertJars() throws IOException {
        Path dual = multiEntryJar(
                "cloth.jar",
                new String[][] {
                    {"fabric.mod.json", "{\"id\":\"cloth-config\",\"version\":\"15.0.140\"}"},
                    {"META-INF/neoforge.mods.toml", "[[mods]]\nmodId=\"cloth_config\"\nversion=\"15.0.140\"\n"},
                },
                null);
        ModJar onFabric = ModJar.read(dual, "fabric");
        ModJar onNeoForge = ModJar.read(dual, "neoforge");
        assertNotNull(onFabric);
        assertNotNull(onNeoForge);
        assertEquals("cloth-config", onFabric.id);
        assertEquals("cloth_config", onNeoForge.id);

        Path fabricOnly = jar("fabric-only.jar", "fabric.mod.json", "{\"id\":\"fab\",\"version\":\"1.0\"}", null);
        Path neoOnly = jar("neo-only.jar", "META-INF/neoforge.mods.toml", "[[mods]]\nmodId=\"neo\"\nversion=\"2.0\"\n", null);
        assertNull(ModJar.read(fabricOnly, "neoforge"));
        assertNull(ModJar.read(neoOnly, "fabric"));
    }

    @Test
    void bracketsInCommentsAndMultilineStringsKeepTheModTable() throws IOException {
        String toml = "# [notes] about this mod\n[[mods]] # the mod\nmodId='letsdo_vinery' # its id\n"
                + "displayName=\"[Let's Do] Vinery\"\n"
                + "description='''\n[Features]\nmodId = \"hijack\"\nversion = \"0.0.0\"\n[EMF] ready\n'''\n"
                + "credits=\"\"\"\n[[dependencies.fake]]\nversion = \"9.9.9\"\n\\\"\"\"still inside\"\"\"\n"
                + "version = \"1.4.39\"\n"
                + "[[dependencies.letsdo_vinery]]\nmodId=\"neoforge\"\nversion=\"9\"\n";
        ModJar m = ModJar.read(jar("vinery.jar", "META-INF/neoforge.mods.toml", toml, null), "neoforge");
        assertNotNull(m);
        assertEquals("letsdo_vinery", m.id);
        assertEquals("1.4.39", m.version);
        // A dependency's lines never stand in for the mod's own.
        ModJar only = ModJar.read(jar("dep.jar", "META-INF/mods.toml",
                "[[mods]]\ndisplayName=\"x\"\n[[dependencies.x]]\nmodId=\"forge\"\n", null), "neoforge");
        assertNull(only);
    }

    @Test
    void aVeryLongLineDoesNotStopTheReading() throws IOException {
        String longText = new String(new char[200_000]).replace('\0', 'x');
        String toml = "[[mods]]\nmodId=\"wordy\"\ndescription=\"" + longText + "\"\nversion=\"3.1\"\n";
        ModJar m = ModJar.read(jar("wordy.jar", "META-INF/neoforge.mods.toml", toml, null), "neoforge");
        assertEquals("wordy", m.id);
        assertEquals("3.1", m.version);
    }

    @Test
    void sumsComeOutAsForTheWholeFile() throws IOException {
        Path fabric = jar("sum.jar", "fabric.mod.json", "{\"id\":\"sum\",\"version\":\"1\"}", null);
        byte[] bytes = Files.readAllBytes(fabric);
        ModJar m = ModJar.read(fabric, "fabric");
        assertNotNull(m);
        assertEquals(ModJar.hex(ModJar.digest("SHA-512").digest(bytes)), m.sha512);
        assertEquals(ModJar.hex(ModJar.digest("SHA-1").digest(bytes)), m.sha1);
    }

    @Test
    void leavesOutWhatIsNoModOrBreaksTheRules() throws IOException {
        assertNull(ModJar.read(jar("plain.jar", "a.txt", "x", null), "fabric"));
        assertNull(ModJar.read(jar("bad-id.jar", "fabric.mod.json", "{\"id\":\"Bad Id\",\"version\":\"1\"}", null), "fabric"));
        assertNull(ModJar.read(jar("array.jar", "fabric.mod.json", "[1,2]", null), "fabric"));
        assertNull(ModJar.read(jar("junk.jar", "fabric.mod.json", "{not json", null), "fabric"));
        Files.write(dir.resolve("broken.jar"), new byte[] {1, 2, 3});
        assertNull(ModJar.read(dir.resolve("broken.jar"), "fabric"));
        // An odd version is sent as `unknown`, never as it is.
        ModJar odd = ModJar.read(jar("odd.jar", "fabric.mod.json", "{\"id\":\"odd\",\"version\":\"1\\u0000\\n2\"}", null), "fabric");
        assertNotNull(odd);
        assertEquals("unknown", odd.version);
    }

    @Test
    void sendsEachModOnceSortedWithoutItself() throws IOException {
        Path mods = Files.createDirectories(dir.resolve("mods"));
        dir = mods;
        jar("b.jar", "fabric.mod.json", "{\"id\":\"zeta\",\"version\":\"1\"}", null);
        jar("a.jar", "fabric.mod.json", "{\"id\":\"alpha\",\"version\":\"2\"}", null);
        jar("c.jar", "fabric.mod.json", "{\"id\":\"alpha\",\"version\":\"3\"}", null);
        jar("self.jar", "fabric.mod.json", "{\"id\":\"fenek_link\",\"version\":\"1\"}", null);
        jar("other-loader.jar", "META-INF/neoforge.mods.toml", "[[mods]]\nmodId=\"inert\"\nversion=\"1\"\n", null);
        Files.write(mods.resolve("notes.txt"), new byte[] {1});
        List<ModJar> found = FenekLink.mods(mods, "fabric");
        assertEquals(2, found.size());
        assertEquals("alpha", found.get(0).id);
        assertEquals("2", found.get(0).version);
        assertEquals("zeta", found.get(1).id);
        String body = FenekLink.body("26.4.1", "fabric", "0.20.1", found);
        assertTrue(body.startsWith("{\"game\":\"26.4.1\",\"loader\":\"fabric\",\"loaderVersion\":\"0.20.1\",\"mods\":[{\"id\":\"alpha\""));
    }

    @Test
    void keepsToWhatTheCatalogTakes() {
        List<ModJar> many = new ArrayList<>();
        for (int i = 0; i <= FenekLink.MAX_MODS; i++) {
            many.add(new ModJar("m" + i, "1", repeat('a', 128), repeat('b', 40)));
        }
        assertNull(FenekLink.body("1.21.1", "neoforge", "21.1.200", many));
        assertEquals("\"a\\\"b\\\\c\"", FenekLink.quote("a\"b\\c"));
    }

    @Test
    void takesOnlyTheTwoLinesInTheirShape() throws IOException {
        Path config = dir.resolve("config");
        assertNull(Config.read(config));
        assertTrue(Files.exists(config.resolve(Config.FILE)));
        if (config.getFileSystem().supportedFileAttributeViews().contains("posix")) {
            assertEquals("rw-------", java.nio.file.attribute.PosixFilePermissions.toString(
                    Files.getPosixFilePermissions(config.resolve(Config.FILE))));
        }
        String key = "fl_" + repeat('A', 43);
        assertNotNull(Config.of("4812", key));
        assertNull(Config.of("0", key));
        assertNull(Config.of("4812", "fl_short"));
        assertNull(Config.of("48a", key));
        assertNull(Config.of("4812", key + "x"));
        Files.write(config.resolve(Config.FILE), ("listing=4812\nkey=" + key + "\n").getBytes(StandardCharsets.UTF_8));
        Config read = Config.read(config);
        assertNotNull(read);
        assertEquals("4812", read.listing);
    }

    @Test
    void runsOnFreshDedicatedServerWithoutServerPropertiesAndNeverOnClient() throws IOException {
        // Client with stray server.properties: does nothing.
        Path clientDir = Files.createDirectories(dir.resolve("client"));
        Files.write(clientDir.resolve("server.properties"), "motd=stray\n".getBytes(StandardCharsets.UTF_8));
        final boolean[] clientJoins = {false};
        FenekLink.start("neoforge", "26.4.0.16-beta", clientDir, "26.4", false, () -> clientJoins[0] = true);
        FenekLink.send("neoforge", "26.4.0.16-beta", clientDir, "26.4", false);
        assertTrue(!clientJoins[0]);
        assertTrue(!Files.exists(clientDir.resolve("config")));

        // Fresh dedicated server before server.properties exists: creates config/fenek-link.properties.
        Path freshServer = Files.createDirectories(dir.resolve("fresh-server"));
        FenekLink.send("fabric", "0.20.1", freshServer, "26.4.1", true);
        assertTrue(Files.exists(freshServer.resolve("config").resolve(Config.FILE)));
    }

    @Test
    void legacyModsTomlRequiresNeoForge() throws IOException {
        try (java.io.InputStream in = FenekLink.class.getResourceAsStream("/META-INF/mods.toml")) {
            assertNotNull(in);
            String toml = FenekLink.read(in);
            assertTrue(toml.contains("[[dependencies.fenek_link]]"));
            assertTrue(toml.contains("modId = \"neoforge\""));
            assertTrue(toml.contains("mandatory = true"));
            assertTrue(toml.contains("type = \"required\""));
        }
    }

    private static String repeat(char c, int n) {
        StringBuilder out = new StringBuilder();
        for (int i = 0; i < n; i++) out.append(c);
        return out.toString();
    }

    @Test
    void onlyATestCatalogOnLoopbackStandsInForOurs() {
        assertEquals("http://127.0.0.1:41234", FenekLink.catalog("http://127.0.0.1:41234"));
        for (String other : new String[] {
            null, "", "https://monitor.example", "http://127.0.0.1", "http://127.0.0.1:0",
            "http://127.0.0.1:1234/x", "http://localhost:1234", "http://127.0.0.2:1234",
            "http://127.0.0.1:1234@evil", "https://127.0.0.1:1234"
        }) {
            assertEquals(FenekLink.CATALOG, FenekLink.catalog(other), String.valueOf(other));
        }
    }
}
