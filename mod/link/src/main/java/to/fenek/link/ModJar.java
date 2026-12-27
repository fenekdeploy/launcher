package to.fenek.link;

import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.util.jar.Attributes;
import java.util.jar.Manifest;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/** One mod jar of the server's mods folder: its id and version as the jar names them, and its sums. */
final class ModJar {
    /** As the catalog accepts them (services/monitor/src/link.rs). */
    private static final Pattern ID = Pattern.compile("[a-z0-9_.-]{1,64}");
    /** A jar's own description is read only up to this size. */
    private static final int MAX_META = 256 * 1024;
    /** The longest line read as a pair: an id and a version are far shorter. */
    private static final int MAX_PAIR = 512;
    /** A `key = "value"` or `key = 'value'` line of a `mods.toml`, with an optional comment after it. */
    private static final Pattern PAIR =
            Pattern.compile("^\\s*([A-Za-z0-9_-]+)\\s*=\\s*(?:\"((?:[^\"\\\\]|\\\\.)*)\"|'([^']*)')\\s*(?:#.*)?$");
    /** A table header line: `[name]` or `[[name]]`, with an optional comment after it. */
    private static final Pattern TABLE = Pattern.compile("^\\s*\\[\\[?\\s*([A-Za-z0-9_.\"-]+)\\s*\\]\\]?\\s*(?:#.*)?$");
    /** A key opening a TOML multiline string (`'''` or `\"\"\"`). */
    private static final Pattern MULTI_START = Pattern.compile("^\\s*[A-Za-z0-9_-]+\\s*=\\s*(\"\"\"|''')(.*)$");

    final String id;
    final String version;
    final String sha512;
    final String sha1;

    ModJar(String id, String version, String sha512, String sha1) {
        this.id = id;
        this.version = version;
        this.sha512 = sha512;
        this.sha1 = sha1;
    }

    /** The jar's mod for the given loader (`fabric` or `neoforge`), or null when incompatible or unreadable. */
    static ModJar read(Path jar, String loader) {
        String[] named = null;
        try (ZipFile zip = new ZipFile(jar.toFile())) {
            if ("fabric".equals(loader)) {
                named = fabric(zip);
            } else if ("neoforge".equals(loader)) {
                named = toml(zip, "META-INF/neoforge.mods.toml");
                if (named == null) named = toml(zip, "META-INF/mods.toml");
            } else {
                named = fabric(zip);
                if (named == null) named = toml(zip, "META-INF/neoforge.mods.toml");
                if (named == null) named = toml(zip, "META-INF/mods.toml");
            }
        } catch (IOException | RuntimeException e) {
            return null;
        }
        if (named == null) return null;
        try {
            MessageDigest sha512 = digest("SHA-512");
            MessageDigest sha1 = digest("SHA-1");
            try (InputStream in = Files.newInputStream(jar)) {
                byte[] buffer = new byte[65536];
                int read;
                while ((read = in.read(buffer)) > 0) {
                    sha512.update(buffer, 0, read);
                    sha1.update(buffer, 0, read);
                }
            }
            return new ModJar(named[0], named[1], hex(sha512.digest()), hex(sha1.digest()));
        } catch (IOException e) {
            return null;
        }
    }

    /** `fabric.mod.json`'s id and version. */
    static String[] fabric(ZipFile zip) throws IOException {
        String text = text(zip, "fabric.mod.json");
        if (text == null) return null;
        JsonElement parsed = new JsonParser().parse(text);
        if (!parsed.isJsonObject()) return null;
        JsonObject object = parsed.getAsJsonObject();
        String id = string(object, "id");
        if (id == null || !ID.matcher(id).matches()) return null;
        return new String[] {id, plain(string(object, "version"))};
    }

    /** A `mods.toml`'s first mod: its id and version, `${file.jarVersion}` read from the manifest. */
    static String[] toml(ZipFile zip, String name) throws IOException {
        String text = text(zip, name);
        if (text == null) return null;
        // Line by line: only the lines of the first `[[mods]]` table count, up to the next
        // table header; brackets and key=value lines inside comments or multiline strings are ignored.
        boolean inFirst = false;
        String multiDelim = null;
        String id = null;
        String found = null;
        for (String line : text.split("\\r?\\n", -1)) {
            if (multiDelim != null) {
                if (hasUnescapedDelimiter(line, multiDelim)) {
                    multiDelim = null;
                }
                continue;
            }
            Matcher table = TABLE.matcher(line);
            if (table.matches()) {
                if (inFirst) break;
                inFirst = line.trim().startsWith("[[") && table.group(1).equals("mods");
                continue;
            }
            Matcher multi = MULTI_START.matcher(line);
            if (multi.matches()) {
                String delim = multi.group(1);
                String rest = multi.group(2);
                if (!hasUnescapedDelimiter(rest, delim)) {
                    multiDelim = delim;
                }
                continue;
            }
            // A long description: matching it would use up the stack, and it is neither field.
            if (!inFirst || line.length() > MAX_PAIR) continue;
            Matcher pair = PAIR.matcher(line);
            if (!pair.matches()) continue;
            String value = pair.group(2) != null ? pair.group(2) : pair.group(3);
            if (pair.group(1).equals("modId") && id == null) id = value;
            if (pair.group(1).equals("version") && found == null) found = value;
        }
        if (id == null || !ID.matcher(id).matches()) return null;
        if (found != null && found.contains("${")) found = manifestVersion(zip);
        return new String[] {id, plain(found)};
    }

    /** Returns true if `text` contains a closing `'''` or unescaped `\"\"\"` delimiter. */
    private static boolean hasUnescapedDelimiter(String text, String delim) {
        boolean basic = "\"\"\"".equals(delim);
        int len = text.length();
        for (int i = 0; i <= len - 3; i++) {
            if (basic && text.charAt(i) == '\\') {
                i++;
                continue;
            }
            if (text.regionMatches(i, delim, 0, 3)) {
                return true;
            }
        }
        return false;
    }

    private static String manifestVersion(ZipFile zip) throws IOException {
        String text = text(zip, "META-INF/MANIFEST.MF");
        if (text == null) return null;
        Manifest manifest = new Manifest(new java.io.ByteArrayInputStream(text.getBytes(StandardCharsets.UTF_8)));
        return manifest.getMainAttributes().getValue(Attributes.Name.IMPLEMENTATION_VERSION);
    }

    /** A version as the catalog takes it: printable, at most 64 characters, or `unknown`. */
    static String plain(String version) {
        if (version == null || version.isEmpty() || version.length() > 64) return "unknown";
        for (int i = 0; i < version.length(); i++) {
            char c = version.charAt(i);
            if (c < ' ' || c > '~') return "unknown";
        }
        return version;
    }

    private static String string(JsonObject object, String key) {
        JsonElement value = object.get(key);
        return value != null && value.isJsonPrimitive() && value.getAsJsonPrimitive().isString()
                ? value.getAsString()
                : null;
    }

    private static String text(ZipFile zip, String name) throws IOException {
        ZipEntry entry = zip.getEntry(name);
        if (entry == null) return null;
        try (InputStream in = zip.getInputStream(entry)) {
            ByteArrayOutputStream out = new ByteArrayOutputStream();
            byte[] buffer = new byte[8192];
            int read;
            while ((read = in.read(buffer)) > 0) {
                out.write(buffer, 0, read);
                if (out.size() > MAX_META) return null;
            }
            return new String(out.toByteArray(), StandardCharsets.UTF_8);
        }
    }

    static MessageDigest digest(String algorithm) {
        try {
            return MessageDigest.getInstance(algorithm);
        } catch (NoSuchAlgorithmException e) {
            throw new IllegalStateException(e);
        }
    }

    static String hex(byte[] sum) {
        StringBuilder out = new StringBuilder(sum.length * 2);
        for (byte b : sum) out.append(String.format("%02x", b & 0xff));
        return out.toString();
    }
}
