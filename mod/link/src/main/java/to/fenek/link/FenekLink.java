package to.fenek.link;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.net.HttpURLConnection;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.DirectoryStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Collections;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * Fenek Link: once the server starts, the mods in its mods folder go to the server
 * catalog, which builds the same pack for the launcher's players. Only ids, versions and
 * sums leave the server, over HTTPS, to our catalog alone; what comes back is only the
 * names of the mods a player needs and the server's play link, for the hint at the door
 * ({@link Joins}). Nothing is ever downloaded or run.
 */
public final class FenekLink {
    /** The catalog (services/monitor). */
    static final String CATALOG = "https://monitor.lapi.sh";
    /** A game test's own catalog on the same machine, named by this Java property. */
    static final String TEST_CATALOG = "fenek.link.catalog";
    /** As the catalog takes at most (services/monitor/src/link.rs). */
    static final int MAX_MODS = 512;
    static final int MAX_BODY = 96 * 1024;
    /** Jars in the mods folder read at most, and their size. */
    private static final int MAX_JARS = 2048;
    private static final long MAX_JAR = 512L * 1024 * 1024;
    private static final String OWN_ID = "fenek_link";
    /** How often, and how far apart, the list goes again while its pack is being made. */
    private static final int READY_TRIES = 4;
    private static final long READY_WAIT = 45_000L;
    /** The catalog's answer is a few kilobytes; anything larger is not read. */
    private static final int MAX_ANSWER = 64 * 1024;
    private static final String LOG = "[Fenek Link] ";

    private FenekLink() {}

    /**
     * Starts the send in the background; a loader calls it once from its entry point, with
     * whether it runs on a dedicated server and how it reaches its join event for the hint
     * to players who lack mods.
     */
    public static void start(
            final String loader,
            final String loaderVersion,
            final Path gameDir,
            final String game,
            final boolean dedicatedServer,
            Runnable joins) {
        if (!dedicatedServer) return;
        final String id = gameId(game);
        joins.run();
        Thread thread = new Thread(new Runnable() {
            @Override
            public void run() {
                send(loader, loaderVersion, gameDir, id, true);
            }
        }, "Fenek Link");
        thread.setDaemon(true);
        thread.start();
    }

    static void send(String loader, String loaderVersion, Path gameDir, String game, boolean dedicatedServer) {
        try {
            if (!dedicatedServer || game == null || loaderVersion == null) return;
            Config config = Config.read(gameDir.resolve("config"));
            if (config == null) {
                System.out.println(LOG + "not connected: fill in config/" + Config.FILE);
                return;
            }
            List<ModJar> mods = mods(gameDir.resolve("mods"), loader);
            String body = body(game, loader, loaderVersion, mods);
            if (body == null) {
                System.out.println(LOG + "too many mods to send");
                return;
            }
            int sent = 0;
            int failed = 0;
            while (failed < 3) {
                Answer answer = post(catalog(System.getProperty(TEST_CATALOG)) + "/v1/listings/" + config.listing + "/link", config.key, body);
                int code = answer.code;
                if (code >= 200 && code < 300) {
                    if (sent++ == 0) System.out.println(LOG + "sent " + mods.size() + " mods to the server catalog");
                    Need need = Need.read(answer.body);
                    if (need != null && need.ready) {
                        Joins.take(need);
                        return;
                    }
                    // The pack of this list is made in a moment: the same list again asks
                    // only for what players need, and makes nothing twice.
                    if (sent > READY_TRIES) return;
                    Thread.sleep(READY_WAIT);
                    continue;
                }
                if (code == 401 || code == 403 || code == 404) {
                    System.out.println(LOG + "the catalog refused the key (" + code + "): connect again in the launcher");
                    return;
                }
                if (code == 400 || code == 413 || code == 429) {
                    if (sent == 0) System.out.println(LOG + "the catalog refused the list (" + code + ")");
                    return;
                }
                failed++;
                Thread.sleep(30_000L * failed);
            }
            if (sent > 0) return;
            System.out.println(LOG + "the catalog could not be reached; the list goes at the next start");
        } catch (IOException | RuntimeException e) {
            System.out.println(LOG + "the list was not sent");
        } catch (InterruptedException e) {
            Thread.currentThread().interrupt();
        }
    }

    /**
     * Where the list goes: our catalog, or a game test's stand-in on loopback when the
     * property names one there; any other address is ignored.
     */
    static String catalog(String asked) {
        if (asked != null && asked.matches("http://127\\.0\\.0\\.1:[1-9][0-9]{0,4}")) return asked;
        return CATALOG;
    }

    /**
     * The game's own version id, as Mojang names it and the catalog knows it: a loader may
     * show it its own way (Fabric turns a release candidate's `-rc-1` into `-rc.1`). Read
     * from the game itself where it runs unobfuscated (26.x), else the loader's.
     */
    static String gameId(String loaderShown) {
        try {
            Class<?> constants = Class.forName(
                    "net.minecraft.SharedConstants", true, FenekLink.class.getClassLoader());
            Object version = constants.getMethod("getCurrentVersion").invoke(null);
            for (String name : new String[] {"id", "getId"}) {
                try {
                    Object id = FabricEntry.method(version, name).invoke(version);
                    if (id instanceof String && ModJar.plain((String) id).equals(id)) return (String) id;
                } catch (NoSuchMethodException e) {
                    // the other name
                }
            }
        } catch (ReflectiveOperationException | RuntimeException | LinkageError e) {
            // an older, obfuscated game: the loader's word
        }
        return loaderShown;
    }

    /** The folder's mods for the active loader by id, each id once, sorted, without this mod itself. */
    static List<ModJar> mods(Path folder, String loader) throws IOException {
        Map<String, ModJar> byId = new LinkedHashMap<>();
        if (!Files.isDirectory(folder)) return new ArrayList<>();
        List<Path> jars = new ArrayList<>();
        try (DirectoryStream<Path> found = Files.newDirectoryStream(folder, "*.jar")) {
            for (Path jar : found) {
                if (jars.size() >= MAX_JARS) break;
                if (Files.isRegularFile(jar) && Files.size(jar) <= MAX_JAR) jars.add(jar);
            }
        }
        Collections.sort(jars);
        for (Path jar : jars) {
            ModJar mod = ModJar.read(jar, loader);
            if (mod == null || mod.id.equals(OWN_ID) || byId.containsKey(mod.id)) continue;
            byId.put(mod.id, mod);
        }
        List<ModJar> mods = new ArrayList<>(byId.values());
        Collections.sort(mods, (a, b) -> a.id.compareTo(b.id));
        return mods;
    }

    /** The list as the catalog reads it, or null when it is more than the catalog takes. */
    static String body(String game, String loader, String loaderVersion, List<ModJar> mods) {
        if (mods.size() > MAX_MODS) return null;
        StringBuilder out = new StringBuilder();
        out.append("{\"game\":").append(quote(ModJar.plain(game)));
        out.append(",\"loader\":").append(quote(loader));
        out.append(",\"loaderVersion\":").append(quote(ModJar.plain(loaderVersion)));
        out.append(",\"mods\":[");
        for (int i = 0; i < mods.size(); i++) {
            ModJar m = mods.get(i);
            if (i > 0) out.append(',');
            out.append("{\"id\":").append(quote(m.id));
            out.append(",\"version\":").append(quote(m.version));
            out.append(",\"sha512\":").append(quote(m.sha512));
            out.append(",\"sha1\":").append(quote(m.sha1)).append('}');
        }
        out.append("]}");
        return out.length() > MAX_BODY ? null : out.toString();
    }

    /** A JSON string of printable ASCII (all a version or id here can hold). */
    static String quote(String text) {
        StringBuilder out = new StringBuilder("\"");
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (c == '"' || c == '\\') out.append('\\');
            out.append(c);
        }
        return out.append('"').toString();
    }

    /** A status code and the body that came with it. */
    static final class Answer {
        final int code;
        final String body;

        Answer(int code, String body) {
            this.code = code;
            this.body = body;
        }
    }

    private static Answer post(String address, String key, String body) throws IOException {
        HttpURLConnection http = (HttpURLConnection) new URL(address).openConnection();
        try {
            http.setRequestMethod("POST");
            http.setConnectTimeout(10_000);
            http.setReadTimeout(20_000);
            http.setInstanceFollowRedirects(false);
            http.setDoOutput(true);
            http.setRequestProperty("Content-Type", "application/json");
            http.setRequestProperty("Authorization", "Fenek-Link " + key);
            byte[] bytes = body.getBytes(StandardCharsets.UTF_8);
            http.setFixedLengthStreamingMode(bytes.length);
            try (OutputStream out = http.getOutputStream()) {
                out.write(bytes);
            }
            int code = http.getResponseCode();
            if (code < 200 || code >= 300) return new Answer(code, "");
            try (InputStream in = http.getInputStream()) {
                return new Answer(code, read(in));
            }
        } catch (IOException e) {
            return new Answer(-1, "");
        } finally {
            http.disconnect();
        }
    }

    /** At most {@link #MAX_ANSWER} bytes; more reads as nothing. */
    static String read(InputStream in) throws IOException {
        ByteArrayOutputStream out = new ByteArrayOutputStream();
        byte[] buffer = new byte[8192];
        for (int n; (n = in.read(buffer)) > 0; ) {
            out.write(buffer, 0, n);
            if (out.size() > MAX_ANSWER) return "";
        }
        return new String(out.toByteArray(), StandardCharsets.UTF_8);
    }
}
