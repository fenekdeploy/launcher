package to.fenek.link;

import java.io.IOException;
import java.io.InputStream;
import java.io.Writer;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.attribute.PosixFilePermission;
import java.nio.file.attribute.PosixFilePermissions;
import java.util.Properties;
import java.util.Set;
import java.util.regex.Pattern;

/**
 * `config/fenek-link.properties`: the server's number in the catalog and its Fenek Link key,
 * both from the launcher's "Connect Fenek Link" (My servers). Made empty at the first start.
 */
final class Config {
    static final String FILE = "fenek-link.properties";
    private static final Pattern LISTING = Pattern.compile("[1-9][0-9]{0,11}");
    /** `fl_` and 32 random bytes in base64url (services/monitor/src/link.rs). */
    private static final Pattern KEY = Pattern.compile("fl_[A-Za-z0-9_-]{43}");

    final String listing;
    final String key;

    private Config(String listing, String key) {
        this.listing = listing;
        this.key = key;
    }

    /** The two lines, or null when they are missing or not in their shape. */
    static Config read(Path configDir) throws IOException {
        Path file = configDir.resolve(FILE);
        if (!Files.exists(file)) {
            Files.createDirectories(configDir);
            ownerOnly(file);
            try (Writer out = Files.newBufferedWriter(file, StandardCharsets.UTF_8)) {
                out.write("# Fenek Link: copy both lines from Fenek Launcher, My servers > Connect Fenek Link.\n");
                out.write("listing=\n");
                out.write("key=\n");
            }
            return null;
        }
        if (Files.size(file) > 4096) return null;
        Properties properties = new Properties();
        try (InputStream in = Files.newInputStream(file)) {
            properties.load(in);
        }
        return of(properties.getProperty("listing", ""), properties.getProperty("key", ""));
    }

    /**
     * Creates the file readable by the server's own user only, where the disk knows such
     * rights: the key in it lets anyone send the server's list.
     */
    static void ownerOnly(Path file) throws IOException {
        if (!file.getFileSystem().supportedFileAttributeViews().contains("posix")) return;
        Set<PosixFilePermission> rights = PosixFilePermissions.fromString("rw-------");
        Files.createFile(file, PosixFilePermissions.asFileAttribute(rights));
    }

    static Config of(String listing, String key) {
        String l = listing.trim();
        String k = key.trim();
        return LISTING.matcher(l).matches() && KEY.matcher(k).matches() ? new Config(l, k) : null;
    }
}
