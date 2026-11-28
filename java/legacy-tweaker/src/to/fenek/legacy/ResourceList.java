package to.fenek.legacy;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.List;

import net.minecraft.launchwrapper.LaunchClassLoader;

/**
 * Gives the games before 1.6 their sounds from the files on disk, without the network
 *
 *
 * <p>Their resource thread first asks Mojang's server which sound files there are.
 * Classic, Indev, Infdev and Alpha up to 1.1.2 ask {@code http://www.minecraft.net/resources/}
 * for a list of {@code name,size,date} lines; that address now answers with a redirect
 * to https and no body, so the game reads an empty list, adds no sound and plays none.
 * Later games until 1.5.2 ask Amazon S3, whose bucket no longer exists: the 404 makes them
 * add the files on disk instead, but only once the request ends, which takes minutes
 * where S3 cannot be reached.
 *
 * <p>The launcher lays the sounds out in {@code resources} of the game folder (the asset
 * index {@code pre-1.6}). This writes that folder's list in the old server's format next
 * to the files and has {@link ResourceListTransformer} point the old address at it, and the
 * S3 address at a file that is not there, so both kinds of game add the files on disk at
 * once. Anything unexpected leaves the game's behaviour.
 */
final class ResourceList {
    /** The system property the transformer reads the list's address from. */
    static final String LIST_PROPERTY = "to.fenek.legacy.resourceList";
    /** The system property with the address that is never there. */
    static final String MISSING_PROPERTY = "to.fenek.legacy.resourceMissing";
    /** The list's file, in the resources folder: the game takes its files' addresses from it. */
    static final String LIST_NAME = "launcher-resource-list.txt";
    /** A name the launcher never writes. */
    static final String MISSING_NAME = "launcher-no-resource-list.xml";
    /** Bounds for the walk: the pre-1.6 index has under a thousand files. */
    static final int MAX_FILES = 20000;
    static final int MAX_DEPTH = 8;
    /** The folders Mojang's old list named; the games add nothing else from it. */
    static final List<String> FOLDERS = Arrays.asList("music", "newmusic", "newsound", "sound", "streaming");

    private ResourceList() {
    }

    /** Writes the list for {@code gameDir} and registers the transformer. */
    static void install(LaunchClassLoader classLoader, File gameDir) {
        if (gameDir == null) {
            return;
        }
        try {
            File resources = new File(gameDir, "resources");
            List<String> lines = new ArrayList<String>();
            for (String folder : FOLDERS) {
                walk(new File(resources, folder), folder + "/", 1, lines);
            }
            Collections.sort(lines);
            File list = new File(resources, LIST_NAME);
            write(list, lines);
            System.setProperty(LIST_PROPERTY, list.toURI().toASCIIString());
            System.setProperty(MISSING_PROPERTY, new File(resources, MISSING_NAME).toURI().toASCIIString());
            classLoader.registerTransformer(ResourceListTransformer.class.getName());
            System.out.println("Launcher: sounds listed from the game folder: " + lines.size());
        } catch (IOException | RuntimeException | LinkageError e) {
            System.out.println("Launcher: sounds not listed: " + e.getClass().getName());
        }
    }

    /** Adds a {@code name,size,date} line for each plain file under {@code dir}, named from {@code prefix}. */
    static void walk(File dir, String prefix, int depth, List<String> lines) {
        File[] files = dir.listFiles();
        if (files == null || depth > MAX_DEPTH) {
            return;
        }
        for (File file : files) {
            if (lines.size() >= MAX_FILES) {
                return;
            }
            String name = prefix + file.getName();
            if (!plain(file.getName())) {
                continue;
            }
            if (file.isDirectory()) {
                walk(file, name + "/", depth + 1, lines);
            } else if (file.isFile() && file.length() <= Integer.MAX_VALUE) {
                lines.add(name + "," + file.length() + "," + Math.max(0L, file.lastModified()));
            }
        }
    }

    /** A name the list's format can hold: printable ASCII without a comma. */
    static boolean plain(String name) {
        if (name.isEmpty() || name.equals(".") || name.equals("..")) {
            return false;
        }
        for (int i = 0; i < name.length(); i++) {
            char c = name.charAt(i);
            if (c < 0x20 || c > 0x7e || c == ',' || c == '/' || c == '\\') {
                return false;
            }
        }
        return true;
    }

    /** Writes the list through a temporary file, so a game never reads half of one. */
    private static void write(File list, List<String> lines) throws IOException {
        File temporary = new File(list.getParentFile(), LIST_NAME + ".tmp");
        StringBuilder text = new StringBuilder();
        for (String line : lines) {
            text.append(line).append('\n');
        }
        OutputStream out = new FileOutputStream(temporary);
        try {
            out.write(text.toString().getBytes(StandardCharsets.US_ASCII));
        } finally {
            out.close();
        }
        if (!temporary.renameTo(list)) {
            // Windows renames onto no existing file.
            if (!list.delete() || !temporary.renameTo(list)) {
                temporary.delete();
                throw new IOException("list not replaced");
            }
        }
    }
}
