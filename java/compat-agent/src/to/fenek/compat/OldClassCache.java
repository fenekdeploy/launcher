package to.fenek.compat;

import java.io.DataInputStream;
import java.io.File;
import java.io.FileInputStream;
import java.io.FileOutputStream;
import java.io.IOException;

/**
 * Turns off the class cache an older launcher keeps for a phone's game ({@code cds} in the
 * app's {@code no_backup} folder), which ends the game at its start.
 *
 * <p>The cache is a class archive of Java's own. An agent such as this one has Java read an
 * archived class again from its jar, and Java 17 looks only at the jar's plain entries: for
 * a class kept under {@code META-INF/versions/} alone it finds nothing and crashes. The
 * log4j of Minecraft 1.17 to 1.20.4 uses such classes. Java 21 does the same, but the log4j
 * of its games uses none (1.21.4 plays with its archive), so their cache stays; Java 25
 * reads such classes. The launcher leaves them out of its
 * archives since it keeps them in another folder; this is for the launchers before, which
 * take this agent from the update server.
 *
 * <p>It removes the archives of this Java and writes that their dumps are used up, which
 * those launchers read as "off". It prints nothing: the game runs as it would.
 */
final class OldClassCache {
    private static final String JAVA = "17";
    private static final int MAX_JOB = 256 * 1024;

    private OldClassCache() {}

    static void turnOff() {
        try {
            String java = System.getProperty("java.specification.version", "");
            String temporary = System.getProperty("java.io.tmpdir");
            if (!java.equals(JAVA) || temporary == null) {
                return;
            }
            turnOff(
                    new File(new File(temporary).getParentFile(), "no_backup/cds"),
                    System.getProperty("java.home", ""));
        } catch (IOException | RuntimeException e) {
            // The cache stays as it was; the game starts either way.
        }
    }

    /** The archives in {@code root} of the Java at {@code home}. */
    static void turnOff(File root, String home) throws IOException {
        // The app's folder has two names on a phone (/data/data and /data/user/0).
        int at = home.indexOf("/runtimes/");
        File[] kept = at < 0 ? null : root.listFiles();
        if (kept == null) {
            return;
        }
        String ours = home.substring(at) + "\"";
        for (File dir : kept) {
            if (!dir.getName().matches("[0-9a-f]{32}")) {
                continue;
            }
            String job = read(new File(dir, "dump.json"));
            if (!job.replace("\\/", "/").contains(ours)) {
                continue;
            }
            write(new File(dir, "tries"), "3\n");
            new File(dir, "app.jsa").delete();
            new File(dir, "app.jsa.part").delete();
            File pending = new File(root, "pending");
            if (read(pending).trim().equals(dir.getName())) {
                pending.delete();
            }
        }
    }

    private static String read(File file) throws IOException {
        long length = file.length();
        if (!file.isFile() || length > MAX_JOB) {
            return "";
        }
        byte[] bytes = new byte[(int) length];
        try (DataInputStream in = new DataInputStream(new FileInputStream(file))) {
            in.readFully(bytes);
        }
        return new String(bytes, "UTF-8");
    }

    private static void write(File file, String text) throws IOException {
        try (FileOutputStream out = new FileOutputStream(file)) {
            out.write(text.getBytes("UTF-8"));
        }
    }
}
