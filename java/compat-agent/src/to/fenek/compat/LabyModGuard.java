package to.fenek.compat;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.net.URI;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.security.CodeSource;
import java.security.MessageDigest;
import java.security.NoSuchAlgorithmException;
import java.security.ProtectionDomain;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.ConcurrentHashMap;
import java.util.jar.JarFile;
import java.util.zip.ZipEntry;

/**
 * LabyMod runs only what the launcher's signed list pins.
 *
 * <p>LabyMod updates itself while it runs: its updater, its assets and its addons come
 * from LabyMod's servers as they are published, before our review. This guard, from the
 * run's list the launcher wrote ({@code labymod=<file>}):
 *
 * <ol>
 *   <li>turns those update paths off: each {@code stub} method's body becomes a bare
 *       return. A pinned build whose patch point is missing never starts: the guard halts
 *       the game before LabyMod runs.
 *   <li>checks every jar under LabyMod's folder when a class of it is defined, by its
 *       SHA-256: a jar the list does not allow defines nothing (its classes are refused,
 *       so LabyMod's addon loader leaves the addon out).
 *   <li>checks every native library LabyMod's code loads with {@code System.load} the same
 *       way, before it loads.
 *   <li>checks LabyMod's core jar and its asset jars before the game starts.
 * </ol>
 *
 * <p>It prints fixed words and plain file names only, never a path.
 */
public final class LabyModGuard implements ClassFileTransformer {
    static final String OPTION = "labymod=";
    /** What the launcher reads in the game's output. */
    static final String ON = "[launcher-labymod] guard on";

    static final String REFUSED = "[launcher-labymod] refused: ";

    static final String STOPPED = "[launcher-labymod] stopped: ";

    /** The game's exit status when the guard stops it before it runs. */
    static final int HALT = 75;

    private static final long MAX_LIST = 8L << 20;
    private static final int MAX_LINES = 40_000;
    private static final long MAX_JAR = 256L << 20;

    /** Bytes no class loader accepts: a refused class fails to define. */
    private static final byte[] REFUSE = {(byte) 0xCA, (byte) 0xFE, (byte) 0xBA, (byte) 0xBE, 0};

    private static volatile LabyModGuard active;

    /**
     * The search paths as the game started with them. The JVM reads {@code java.library.path}
     * once at start, and JNA its own when it first loads, so code that changes a property
     * later must not change what the checks look at: they read both values.
     */
    private static final String[] STARTUP_PROPERTIES = {
        "java.library.path", "jna.library.path", "jna.platform.library.path", "jna.boot.library.path",
        "user.dir", "user.name", "user.home", "sun.boot.library.path",
    };

    private static final Map<String, String> STARTUP = new ConcurrentHashMap<>();

    /** A method whose body becomes a bare return. */
    private static final class Stub {
        final String method;
        final String descriptor;

        Stub(String method, String descriptor) {
            this.method = method;
            this.descriptor = descriptor;
        }
    }

    private final String root;
    private final String core;
    private final Set<String> code;
    private final Set<String> laby;
    private final Map<String, List<Stub>> stubs;
    private final Set<String> allowed;
    private final Set<String> natives;
    private final Set<String> lwjgl;
    private final Map<String, Boolean> checked = new ConcurrentHashMap<>();
    private final Set<String> told = ConcurrentHashMap.newKeySet();

    private LabyModGuard(
            String root,
            String core,
            Set<String> code,
            Set<String> laby,
            Map<String, List<Stub>> stubs,
            Set<String> allowed,
            Set<String> natives,
            Set<String> lwjgl) {
        this.root = root;
        this.core = core;
        this.code = Collections.unmodifiableSet(new HashSet<>(code));
        this.laby = Collections.unmodifiableSet(new HashSet<>(laby));
        Map<String, List<Stub>> methods = new HashMap<>();
        for (Map.Entry<String, List<Stub>> e : stubs.entrySet()) {
            methods.put(e.getKey(), Collections.unmodifiableList(new ArrayList<>(e.getValue())));
        }
        this.stubs = Collections.unmodifiableMap(methods);
        this.allowed = Collections.unmodifiableSet(new HashSet<>(allowed));
        this.natives = Collections.unmodifiableSet(new HashSet<>(natives));
        this.lwjgl = Collections.unmodifiableSet(new HashSet<>(lwjgl));
    }

    static void install(String path, Instrumentation inst) {
        LabyModGuard guard;
        try {
            guard = read(path);
        } catch (IOException | RuntimeException e) {
            stop("no list");
            return;
        }
        for (String property : STARTUP_PROPERTIES) {
            STARTUP.put(property, System.getProperty(property, ""));
        }
        readJavaLibraries();
        active = guard;
        inst.addTransformer(guard);
        System.out.println(ON);
    }

    /** Whether this run is LabyMod's, with the guard on. */
    static boolean on() {
        return active != null;
    }

    /** Halts the game before it runs: the launcher shows why from the fixed words. */
    static void stop(String why) {
        System.out.println(STOPPED + why);
        System.out.flush();
        Runtime.getRuntime().halt(HALT);
    }

    /** The run's list, and the checks that hold before the game starts. */
    static LabyModGuard read(String path) throws IOException {
        File list = new File(path);
        if (path.isEmpty() || !list.isAbsolute() || !list.isFile() || list.length() > MAX_LIST) {
            throw new IOException("list");
        }
        List<String> lines = Files.readAllLines(list.toPath(), StandardCharsets.UTF_8);
        if (lines.size() > MAX_LINES) {
            throw new IOException("list");
        }
        String root = null;
        String core = null;
        String coreSum = null;
        Set<String> code = new HashSet<>();
        Set<String> laby = new HashSet<>();
        Map<String, List<Stub>> stubs = new HashMap<>();
        Set<String> allowed = new HashSet<>();
        Set<String> natives = new HashSet<>();
        for (String line : lines) {
            if (line.isEmpty()) {
                continue;
            }
            String[] f = line.split("\t", -1);
            switch (f[0]) {
                case "root":
                    need(f.length == 2 && root == null);
                    root = folder(f[1]);
                    break;
                case "core":
                    need(f.length == 3 && core == null && sum(f[2]));
                    core = file(f[1]);
                    coreSum = f[2];
                    break;
                case "code":
                    need(f.length == 2);
                    code.add(file(f[1]));
                    break;
                case "laby":
                    need(f.length == 2);
                    laby.add(file(f[1]));
                    break;
                case "stub":
                    need(f.length == 4 && name(f[1]) && name(f[2]) && f[3].startsWith("(")
                            && f[3].length() <= 512);
                    stubs.computeIfAbsent(f[1], k -> new ArrayList<>())
                            .add(new Stub(f[2], f[3]));
                    break;
                case "allow":
                    need(f.length == 2 && sum(f[1]));
                    allowed.add(f[1]);
                    break;
                case "native":
                    need(f.length == 2 && sum(f[1]));
                    natives.add(f[1]);
                    break;
                default:
                    throw new IOException("list");
            }
        }
        need(root != null && core != null && !stubs.isEmpty());
        if (!coreSum.equals(sha256(new File(core)))) {
            stop("core");
        }
        code.add(core);
        laby.add(core);
        code.addAll(laby);
        String self = origin(LabyModGuard.class.getProtectionDomain());
        if (self != null && !self.isEmpty()) {
            code.add(self);
        }
        // Loaded now, not first while a class is being transformed.
        Bridges.ready();
        // The core first: its patch points are the most; then the other pinned jars, in a
        // fixed order (the account manager's are in its library).
        List<File> jars = new ArrayList<>();
        jars.add(new File(core));
        List<String> rest = new ArrayList<>(code);
        rest.remove(core);
        rest.remove(self);
        Collections.sort(rest);
        for (String jar : rest) {
            jars.add(new File(jar));
        }
        String missing = missingPatch(jars, stubs);
        if (missing != null) {
            stop("patch point " + Agent.safe(missing));
        }
        LabyModGuard guard = new LabyModGuard(root, core, code, laby, stubs, allowed, natives,
                lwjglSums(root, code, allowed));
        guard.checkAssets();
        guard.clearRemapped();
        return guard;
    }

    /** LWJGL's main jar, {@code org/lwjgl/lwjgl/<version>/lwjgl-<version>.jar}. */
    private static final java.util.regex.Pattern LWJGL =
            java.util.regex.Pattern.compile("(?:.*/)?org/lwjgl/lwjgl/([^/]+)/lwjgl-\\1\\.jar");

    /**
     * The sums of LWJGL's main jars as the launcher placed them for this run: the class
     * path's, and the pinned ones in LabyMod's library folder. They are read before any code
     * of LabyMod runs, and each holds LWJGL's classes alone.
     */
    private static Set<String> lwjglSums(String root, Set<String> code, Set<String> allowed)
            throws IOException {
        Set<String> sums = new HashSet<>();
        for (String jar : code) {
            if (!jar.startsWith(root) && LWJGL.matcher(jar.replace(File.separatorChar, '/')).matches()
                    && onlyLwjgl(new File(jar))) {
                sums.add(sha256(new File(jar)));
            }
        }
        File[] versions = new File(root, "libraries/org/lwjgl/lwjgl").listFiles();
        if (versions != null) {
            for (File version : versions) {
                File jar = new File(version, "lwjgl-" + version.getName() + ".jar");
                if (jar.isFile()) {
                    String sum = sha256(jar);
                    if (allowed.contains(sum) && onlyLwjgl(jar)) {
                        sums.add(sum);
                    }
                }
            }
        }
        return sums;
    }

    /** Whether every class of a jar is LWJGL's, for whatever Java version. */
    private static boolean onlyLwjgl(File file) throws IOException {
        try (JarFile jar = new JarFile(file)) {
            for (java.util.Enumeration<java.util.jar.JarEntry> e = jar.entries(); e.hasMoreElements(); ) {
                String name = e.nextElement().getName();
                if (!name.endsWith(".class")) {
                    continue;
                }
                String type = name.replaceFirst("^META-INF/versions/[0-9]+/", "");
                if (!type.startsWith("org/lwjgl/") && !type.equals("module-info.class")) {
                    return false;
                }
            }
        }
        return true;
    }

    private static void need(boolean ok) throws IOException {
        if (!ok) {
            throw new IOException("list");
        }
    }

    private static boolean sum(String text) {
        if (text.length() != 64) {
            return false;
        }
        for (int i = 0; i < 64; i++) {
            char c = text.charAt(i);
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f'))) {
                return false;
            }
        }
        return true;
    }

    /** A class or method name: letters, digits, {@code / $ _ < >} only. */
    private static boolean name(String text) {
        if (text.isEmpty() || text.length() > 256) {
            return false;
        }
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            boolean plain = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9') || c == '/' || c == '$' || c == '_';
            if (!plain) {
                return false;
            }
        }
        return true;
    }

    private static String folder(String path) throws IOException {
        File f = new File(path);
        need(f.isAbsolute() && f.isDirectory());
        return f.getCanonicalPath() + File.separator;
    }

    private static String file(String path) throws IOException {
        File f = new File(path);
        need(f.isAbsolute() && f.isFile());
        return f.getCanonicalPath();
    }

    static String sha256(File file) throws IOException {
        if (file.length() > MAX_JAR) {
            throw new IOException("too big");
        }
        MessageDigest digest;
        try {
            digest = MessageDigest.getInstance("SHA-256");
        } catch (NoSuchAlgorithmException e) {
            throw new IOException("no SHA-256", e);
        }
        byte[] buffer = new byte[64 * 1024];
        try (InputStream in = new FileInputStream(file)) {
            int n;
            while ((n = in.read(buffer)) > 0) {
                digest.update(buffer, 0, n);
            }
        }
        StringBuilder text = new StringBuilder(64);
        for (byte b : digest.digest()) {
            text.append(Character.forDigit((b >> 4) & 0xF, 16)).append(Character.forDigit(b & 0xF, 16));
        }
        return text.toString();
    }

    /**
     * The first patch point the pinned jars lack, as {@code Class.method}, or {@code null}.
     * A class is looked for in the jars in their order, and the first jar that holds it
     * must have every method of it.
     */
    static String missingPatch(List<File> jars, Map<String, List<Stub>> stubs)
            throws IOException {
        for (Map.Entry<String, List<Stub>> e : stubs.entrySet()) {
            byte[] bytes = classIn(jars, e.getKey());
            if (bytes == null) {
                return simple(e.getKey());
            }
            try {
                if (patched(bytes, e.getValue()) == null) {
                    return simple(e.getKey());
                }
            } catch (IOException ex) {
                return simple(e.getKey());
            }
        }
        return null;
    }

    /** A class's bytes from the first of these jars that holds it, or {@code null}. */
    private static byte[] classIn(List<File> jars, String type) throws IOException {
        for (File file : jars) {
            if (!file.isFile()) {
                continue;
            }
            try (JarFile jar = new JarFile(file)) {
                ZipEntry entry = jar.getEntry(type + ".class");
                if (entry != null) {
                    try (InputStream in = jar.getInputStream(entry)) {
                        return readAll(in, 16 << 20);
                    }
                }
            }
        }
        return null;
    }

    private static String simple(String type) {
        return type.substring(type.lastIndexOf('/') + 1);
    }

    private static byte[] readAll(InputStream in, int max) throws IOException {
        java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
        byte[] buffer = new byte[64 * 1024];
        int n;
        while ((n = in.read(buffer)) > 0) {
            out.write(buffer, 0, n);
            if (out.size() > max) {
                throw new IOException("too big");
            }
        }
        return out.toByteArray();
    }

    /**
     * The class with each named method's body replaced by a bare return, or {@code null}
     * when one of them is not there with a body.
     */
    static byte[] patched(byte[] bytes, List<Stub> methods) throws IOException {
        ClassFile c = new ClassFile(bytes);
        for (Stub m : methods) {
            ClassFile.Method method = c.method(m.method, m.descriptor);
            if (method == null
                    || (method.access & (ClassFile.ACC_ABSTRACT | ClassFile.ACC_NATIVE)) != 0) {
                return null;
            }
            int at = c.codeOf(method);
            if (at < 0) {
                return null;
            }
            boolean isStatic = (method.access & ClassFile.ACC_STATIC) != 0;
            method.attributes.set(at, ClassFile.emptyBody(m.descriptor, isStatic));
        }
        return c.bytes();
    }

    private void checkAssets() {
        File[] files = new File(root, "assets").listFiles();
        if (files == null) {
            return;
        }
        for (File f : files) {
            if (f.isDirectory()) {
                continue;
            }
            if (!allowedJar(f)) {
                stop("asset " + Agent.safe(f.getName()));
            }
        }
    }

    /**
     * The folders where LabyMod writes each addon remapped for the running game. They are
     * emptied before the game starts; a jar there is allowed when the addon jar next to the
     * folder is and it is that jar remapped, code compared with code ({@link Remapped}).
     */
    private static final String[] REMAPPED = {"addons/remapped/", "addons/bundled/remapped/"};

    /** LabyMod's cache of the classes its loader transformed, under its folder. */
    private static final String TRANSFORM_CACHE =
            "cache" + File.separator + "transform-cache";

    private void clearRemapped() {
        for (String folder : REMAPPED) {
            remove(new File(root, folder), NOTHING);
        }
        // LabyMod keeps the classes its loader transformed in a cache and defines them from
        // it on the next start, past the jar they came from: they are made anew each run.
        remove(new File(root, TRANSFORM_CACHE), NOTHING);
        // The Discord SDK the JNI library opens natively, where no Java check sees it:
        // only pinned files stay.
        remove(new File(root, "natives" + File.separator + "discord"), f -> {
            try {
                return natives.contains(sha256(f));
            } catch (IOException e) {
                return false;
            }
        });
    }

    /**
     * Removes a file or folder under {@link #root}, never following a link or a Windows
     * junction out of it: only plain folders whose real path is still under the root are
     * entered; anything else is removed as itself. {@code keep} spares files it accepts.
     */
    private void remove(File f, java.util.function.Predicate<File> keep) {
        java.nio.file.Path path = f.toPath();
        java.nio.file.attribute.BasicFileAttributes a;
        try {
            a = Files.readAttributes(path, java.nio.file.attribute.BasicFileAttributes.class,
                    java.nio.file.LinkOption.NOFOLLOW_LINKS);
        } catch (IOException e) {
            return;
        }
        boolean plainFolder = a.isDirectory() && !a.isSymbolicLink() && !a.isOther();
        if (plainFolder) {
            String real;
            try {
                real = path.toRealPath().toString() + File.separator;
            } catch (IOException e) {
                real = "";
            }
            if (real.startsWith(root)) {
                File[] inside = f.listFiles();
                if (inside != null) {
                    for (File g : inside) {
                        remove(g, keep);
                    }
                }
            }
        } else if (a.isRegularFile() && keep.test(f)) {
            return;
        }
        try {
            Files.deleteIfExists(path);
        } catch (java.nio.file.DirectoryNotEmptyException e) {
            if (keep == NOTHING) {
                stop("files in use");
            }
        } catch (IOException e) {
            stop("files in use");
        }
    }

    private static final java.util.function.Predicate<File> NOTHING = f -> false;

    /** The addon jar a remapped jar was made from, or {@code null} when it is not one. */
    private File remappedFrom(String path) {
        for (String folder : REMAPPED) {
            String base = root + folder.replace('/', File.separatorChar);
            if (path.startsWith(base)) {
                String rest = path.substring(base.length());
                int cut = rest.indexOf(File.separatorChar);
                if (cut <= 0 || rest.indexOf(File.separatorChar, cut + 1) >= 0) {
                    return null;
                }
                String parent = base.substring(0, base.length() - "remapped".length() - 1);
                return new File(parent, rest.substring(cut + 1));
            }
        }
        return null;
    }

    private boolean allowedJar(File f) {
        String canonical;
        try {
            canonical = f.getCanonicalPath();
        } catch (IOException e) {
            return false;
        }
        File source = remappedFrom(canonical);
        if (source != null && !allowedJar(source)) {
            return false;
        }
        String key = stamp(f, canonical);
        if (key == null) {
            return false;
        }
        return checked.computeIfAbsent(key, k -> admit(f, canonical, source));
    }

    private static final boolean WINDOWS =
            System.getProperty("os.name", "").toLowerCase(java.util.Locale.ROOT).startsWith("windows");

    /** The jars this run allowed, kept open with a shared lock until the game ends, by path. */
    private final Map<String, java.io.RandomAccessFile> held = new ConcurrentHashMap<>();

    /** What a jar is asked once it is held. */
    private interface Check {
        boolean passes() throws IOException;
    }

    /**
     * Whether a jar under LabyMod's folder may define classes: a pinned one by its SHA-256,
     * a remapped one by its addon jar.
     */
    private boolean admit(File f, String canonical, File source) {
        return holds(f, canonical,
                () -> source == null ? allowed.contains(sha256(f)) : Remapped.same(f, source));
    }

    /**
     * Whether a jar passes a check. It is opened and locked first and, when it passes, stays
     * so: Windows then lets no one write, delete or rename it, and keeps no change time that
     * could tell the cache it changed. Elsewhere the lock is advisory, and the change time
     * in {@link #stamp} has a changed jar asked again.
     */
    private boolean holds(File f, String canonical, Check check) {
        java.io.RandomAccessFile file = null;
        try {
            if (!f.isFile()) {
                return false;
            }
            file = new java.io.RandomAccessFile(f, "r");
            java.nio.channels.FileLock lock;
            try {
                lock = file.getChannel().tryLock(0, Long.MAX_VALUE, true);
            } catch (java.nio.channels.OverlappingFileLockException e) {
                // Held by this guard, which admitted it before, or locked by other code of the
                // game, which could let it go once it is checked.
                lock = null;
                if (held.containsKey(canonical)) {
                    file.close();
                    file = null;
                }
            } catch (IOException e) {
                lock = null;
            }
            if (lock == null && file != null && WINDOWS) {
                return false;
            }
            boolean ok = check.passes();
            if (ok && file != null) {
                held.put(canonical, file);
                file = null;
            }
            return ok;
        } catch (IOException | RuntimeException e) {
            return false;
        } finally {
            if (file != null) {
                try {
                    file.close();
                } catch (IOException e) {
                    // Nothing left to release.
                }
            }
        }
    }

    /**
     * A file's state as a cache key: its path, size and times, and where the system keeps
     * them its identity and change time, which code cannot set. {@code null} on an error.
     */
    private static String stamp(File f, String canonical) {
        try {
            java.nio.file.Path p = f.toPath();
            java.nio.file.attribute.BasicFileAttributes a = Files.readAttributes(p,
                    java.nio.file.attribute.BasicFileAttributes.class);
            StringBuilder key = new StringBuilder(canonical).append('|').append(a.size()).append('|')
                    .append(a.lastModifiedTime().toMillis()).append('|')
                    .append(a.creationTime().toMillis()).append('|').append(a.fileKey());
            try {
                key.append('|').append(Files.getAttribute(p, "unix:ctime"));
            } catch (UnsupportedOperationException | IllegalArgumentException | IOException e) {
                // Windows keeps no change time that Java reads: the rest is the key.
            }
            return key.toString();
        } catch (IOException | RuntimeException e) {
            return null;
        }
    }

    /** Called through each bridge before a library of LabyMod's loads. */
    public static void checkNative(String path) {
        LabyModGuard guard = active;
        File f = new File(path);
        boolean ok;
        try {
            ok = guard != null && f.isFile() && guard.natives.contains(sha256(f));
        } catch (IOException e) {
            ok = false;
        }
        if (!ok) {
            String name = Agent.safe(f.getName());
            if (guard == null || guard.told.add("native " + name)) {
                System.out.println(REFUSED + "native " + name);
            }
            throw new UnsatisfiedLinkError("not pinned by the launcher: " + name);
        }
    }

    /** Called through the bridge in JNA before it opens a library it unpacked; none is fine. */
    public static void checkUnpacked(File file) {
        if (file != null) {
            checkNative(file.getPath());
        }
    }

    /** A property as the game started with it and as it is now, each value once. */
    private static List<String> values(String property) {
        List<String> out = new ArrayList<>();
        for (String value : new String[] {STARTUP.get(property), System.getProperty(property)}) {
            if (value != null && !out.contains(value)) {
                out.add(value);
            }
        }
        return out;
    }

    /** The folders of a search path, as the game started with it and as it is now. */
    static List<String> folders(String property) {
        List<String> out = new ArrayList<>();
        for (String value : new String[] {STARTUP.get(property), System.getProperty(property, "")}) {
            if (value == null) {
                continue;
            }
            for (String dir : value.split(java.util.regex.Pattern.quote(File.pathSeparator))) {
                if (!dir.isEmpty() && !out.contains(dir)) {
                    out.add(dir);
                }
            }
        }
        return out;
    }

    /**
     * Whether code of the game could have put a file in this folder: it can write there, or
     * it owns the folder (and could take the right back). On an error the folder counts.
     */
    private static boolean gameCouldWrite(String dir) {
        File f = new File(dir);
        if (f.canWrite()) {
            return true;
        }
        try {
            String owner = Files.getOwner(f.toPath()).getName().toLowerCase(java.util.Locale.ROOT);
            // The name as the game started with it: code can change the property later. With
            // no name the folder counts.
            List<String> users = values("user.name");
            if (users.isEmpty()) {
                return true;
            }
            for (String user : users) {
                // Windows names an owner as its domain, a backslash and the user, in any case.
                String u = user.toLowerCase(java.util.Locale.ROOT);
                if (u.isEmpty() || owner.equals(u) || owner.endsWith("\\" + u)) {
                    return true;
                }
            }
            return false;
        } catch (IOException | RuntimeException e) {
            return f.exists();
        }
    }

    /** Called through the bridge of JNA's {@code addSearchPath}: a folder is never pinned. */
    public static void checkJnaFolder(String path) {
        String name = path == null ? "folder" : Agent.safe(new File(path).getName());
        LabyModGuard guard = active;
        if (guard == null || guard.told.add("native " + name)) {
            System.out.println(REFUSED + "native " + name);
        }
        throw new UnsatisfiedLinkError("not pinned by the launcher: " + name);
    }

    /**
     * Called through each bridge before JNA opens a library or adds a folder to search: a
     * path (a drive-relative {@code C:x} too) must be a pinned file, so a folder is always
     * refused. A plain name is a system library, unless a file JNA or the system would take
     * for it waits in a folder they search that LabyMod could write to: that one must be
     * pinned. Those folders are JNA's own search paths, Java's library path and the working
     * folder (the system's loader looks there on Windows), and on macOS the frameworks of
     * the user and the computer. JNA tries the name itself, {@code lib<name>} and the
     * platform's file name, then versioned files such as {@code lib<name>.so.5}, and the
     * file systems of Windows and macOS ignore case, so every such file counts, in any case.
     */
    public static void checkJna(String name) {
        if (name == null) {
            return;
        }
        if (name.indexOf('/') >= 0 || name.indexOf('\\') >= 0 || name.indexOf(':') >= 0) {
            checkNative(name);
            return;
        }
        String file = System.mapLibraryName(name);
        List<String> dirs = new ArrayList<>();
        List<String> writable = new ArrayList<>();
        for (int k = 0; k < JNA_PATHS.length; k++) {
            (k == 0 ? dirs : writable).addAll(folders(JNA_PATHS[k]));
        }
        writable.addAll(folders("user.dir"));
        // The home folder as the game started with it and as it is now.
        for (String home : values("user.home")) {
            if (!home.isEmpty()) {
                writable.add(home + "/Library/Frameworks");
            }
        }
        writable.add("/Library/Frameworks");
        // The system's own folders (JNA fills its platform path with them) hold libraries
        // LabyMod opens by name and cannot write to: only a folder it could have written to
        // counts. A relative folder is under the working one, which the game writes to.
        for (String dir : writable) {
            if (!new File(dir).isAbsolute() || gameCouldWrite(dir)) {
                dirs.add(dir);
            }
        }
        for (String dir : dirs) {
            String[] names = new File(dir).list();
            if (names == null) {
                continue;
            }
            for (String each : names) {
                if (jnaCandidate(each, name, file)) {
                    File f = new File(dir, each);
                    if (f.isFile()) {
                        checkNative(f.getPath());
                    }
                } else if (each.equalsIgnoreCase(name + ".framework")) {
                    File f = new File(new File(dir, each), name);
                    if (f.exists()) {
                        checkNative(f.getPath());
                    }
                }
            }
        }
    }

    /**
     * The search paths of JNA and Java: in JNA's own every folder counts, in the others
     * (which can hold the system's folders) only a folder the game can write to.
     */
    private static final String[] JNA_PATHS = {
        "jna.library.path", "java.library.path", "jna.platform.library.path", "jna.boot.library.path",
    };

    /** A native library's file name: a known ending, then any version numbers. */
    private static final java.util.regex.Pattern NATIVE_ENDING =
            java.util.regex.Pattern.compile("\\.(so|dll|dylib|jnilib)(\\.[0-9]+)*");

    /** Whether JNA or the system could open this file of a search folder for the plain name. */
    static boolean jnaCandidate(String each, String name, String file) {
        String e = each.toLowerCase(java.util.Locale.ROOT);
        String n = name.toLowerCase(java.util.Locale.ROOT);
        if (e.equals(n) || e.equals(file.toLowerCase(java.util.Locale.ROOT))) {
            return true;
        }
        for (String prefix : new String[] {n, "lib" + n}) {
            if (e.startsWith(prefix) && NATIVE_ENDING.matcher(e.substring(prefix.length())).matches()) {
                return true;
            }
        }
        return false;
    }

    /** The largest hidden class a bridge lets through. */
    private static final int MAX_HIDDEN = 4 << 20;

    /**
     * Called through each bridge before a hidden class is made: its bytes must make none of
     * the calls the bridges take, by a call or a method reference, reach no method or field
     * by name (reflection, {@code Lookup.find*}, {@code Unsafe}) and make no class from bytes ({@code defineClass}),
     * since no transform sees a hidden class. Returns the copy that was checked, which the
     * bridge makes the class from.
     */
    public static byte[] checkHidden(byte[] bytes) {
        byte[] copy = bytes == null || bytes.length > MAX_HIDDEN ? null : bytes.clone();
        boolean ok;
        try {
            ok = active != null
                    && copy != null
                    && Bridges.apply(copy.clone(), true, true) == null
                    && !Bridges.reflective(new ClassFile(copy));
        } catch (IOException | RuntimeException e) {
            ok = false;
        }
        if (!ok) {
            LabyModGuard guard = active;
            if (guard == null || guard.told.add("hidden class")) {
                System.out.println(REFUSED + "hidden class");
            }
            throw new SecurityException("a hidden class not checked by the launcher");
        }
        return copy;
    }

    /**
     * Called through each bridge before a library loads by name: every file of that name
     * in {@code java.library.path}, as the game started with it and as it is now, must be
     * pinned, and one must be there or be Java's own.
     */
    public static void checkLibrary(String name) {
        String file = System.mapLibraryName(name);
        boolean found = false;
        // The JVM searches the path it started with; a changed property must not hide a file.
        for (String dir : folders("java.library.path")) {
            File f = new File(dir, file);
            if (f.isFile()) {
                checkNative(f.getPath());
                found = true;
            }
        }
        if (!found && !javasOwn(file)) {
            throw new UnsatisfiedLinkError("not in the launcher's library folder: " + Agent.safe(file));
        }
    }

    /** A bigger library of Java's is never asked for by name (JavaFX's web engine). */
    private static final long MAX_JAVA_LIBRARY = 8L * 1024 * 1024;

    /** Java's own libraries (as {@code jawt}, which JNA asks for) by file, before the game. */
    private static final Map<String, String> JAVA_LIBRARIES = new ConcurrentHashMap<>();

    /** Reads the sums of the libraries beside Java's own, before any code of the game runs. */
    private static void readJavaLibraries() {
        for (String dir : System.getProperty("sun.boot.library.path", "")
                .split(java.util.regex.Pattern.quote(File.pathSeparator))) {
            File[] files = dir.isEmpty() ? null : new File(dir).listFiles();
            if (files == null) {
                continue;
            }
            String ending = System.mapLibraryName("").replaceFirst("^lib", "");
            for (File f : files) {
                if (f.getName().endsWith(ending) && f.isFile() && f.length() <= MAX_JAVA_LIBRARY) {
                    try {
                        JAVA_LIBRARIES.put(f.getPath(), sha256(f));
                    } catch (IOException e) {
                        // Left out: such a library is refused like any other.
                    }
                }
            }
        }
    }

    /**
     * Whether a file of that name is in Java's own folders, as it was when the game started,
     * and none was put there or changed since.
     */
    private static boolean javasOwn(String file) {
        boolean found = false;
        for (String dir : STARTUP.get("sun.boot.library.path")
                .split(java.util.regex.Pattern.quote(File.pathSeparator))) {
            File f = new File(dir, file);
            if (dir.isEmpty() || !f.isFile()) {
                continue;
            }
            try {
                if (!sha256(f).equals(JAVA_LIBRARIES.get(f.getPath()))) {
                    return false;
                }
            } catch (IOException e) {
                return false;
            }
            found = true;
        }
        return found;
    }

    /** The jar or folder a class comes from, as a canonical path, or {@code null}. */
    private static String origin(ProtectionDomain domain) {
        CodeSource source = domain == null ? null : domain.getCodeSource();
        URL location = source == null ? null : source.getLocation();
        if (location == null) {
            return null;
        }
        try {
            String text = location.toString();
            // The JDK's own modules: their loader is the JDK's, which pinnedLoader allows.
            if (text.startsWith("jrt:")) {
                return null;
            }
            if (text.startsWith("jar:")) {
                int bang = text.indexOf("!/");
                text = text.substring(4, bang < 0 ? text.length() : bang);
            }
            if (!text.startsWith("file:")) {
                return "";
            }
            return new File(new URI(text)).getCanonicalPath();
        } catch (Exception e) {
            return "";
        }
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        // The JVM never hands a hidden class to a transformer: its bytes are checked by the
        // bridges of defineHiddenClass (checkHidden) before it is made.
        if (redefined != null || loader == null) {
            return null;
        }
        // defineClass takes a null name for an ordinary class too: its bytes hold the name.
        if (name == null) {
            try {
                ClassFile read = new ClassFile(bytes);
                name = read.className(read.thisClass);
            } catch (Throwable e) {
                return refuse("unread class");
            }
        }
        String from = origin(domain);
        boolean ours = from != null && from.startsWith(root);
        // A class made at run time with no source could be anyone's: it counts as LabyMod's.
        boolean fromLaby = ours || laby.contains(from) || labyLoader(loader)
                || (from == null && !jdk(loader, domain));
        try {
            if (ours && !allowedJar(new File(from))) {
                return refuse(Agent.safe(new File(from).getName()));
            }
            // Every other file must be a jar the launcher verified for this run.
            if (from != null && !from.isEmpty() && !ours && !code.contains(from)) {
                return refuse(Agent.safe(new File(from).getName()));
            }
            // A class from somewhere we cannot check, or made at run time with no source,
            // is allowed only when the loader making it is itself pinned code.
            if ("".equals(from) || (from == null && !pinnedLoader(loader))) {
                return refuse("class without a pinned source");
            }
            byte[] out = null;
            List<Stub> methods = stubs.get(name);
            if (methods != null) {
                out = patched(bytes, methods);
                if (out == null) {
                    stop("patch point " + Agent.safe(simple(name)));
                }
            }
            byte[] next = Bridges.apply(out == null ? bytes : out, fromLaby,
                    fromLaby && !lwjgl(name, from));
            return next != null ? next : out;
        } catch (Throwable e) {
            // Never fail open: a class this guard cannot read does not load, and a patch
            // point it cannot empty stops the game.
            if (stubs.containsKey(name)) {
                stop("patch point " + Agent.safe(simple(name)));
            }
            return refuse("unread class");
        }
    }

    /** Whether a class is of the JDK's modules, from one of the JDK's own loaders. */
    private static boolean jdk(ClassLoader loader, ProtectionDomain domain) {
        CodeSource source = domain == null ? null : domain.getCodeSource();
        URL location = source == null ? null : source.getLocation();
        Class<?> type = loader.getClass();
        return location != null
                && "jrt".equals(location.getProtocol())
                && type.getClassLoader() == null
                && type.getName().startsWith("jdk.internal.loader.");
    }

    /** Jars asked about in {@link #lwjgl}, by their state. */
    private final Map<String, Boolean> direct = new ConcurrentHashMap<>();

    /**
     * Whether this is one of LWJGL's classes that call the system's functions by address
     * (from Java 25 on), from a jar with the sum of LWJGL's own ({@link #lwjglSums}).
     */
    private boolean lwjgl(String name, String from) {
        if (from == null || !name.startsWith("org/lwjgl/system/ffm/")) {
            return false;
        }
        File jar = new File(from);
        String key = stamp(jar, from);
        return key != null
                && direct.computeIfAbsent(key, k -> holds(jar, from, () -> lwjgl.contains(sha256(jar))));
    }

    private byte[] refuse(String what) {
        if (told.add(what)) {
            System.out.println(REFUSED + what);
        }
        return REFUSE.clone();
    }

    /**
     * Whether a class loader is the JDK's own or comes from a pinned jar: the launcher's
     * class path ({@code code}) or an allowed jar in LabyMod's folder.
     */
    private boolean pinnedLoader(ClassLoader loader) {
        Class<?> type = loader.getClass();
        if (type.getClassLoader() == null) {
            return true;
        }
        String from = origin(type.getProtectionDomain());
        if (from == null || from.isEmpty()) {
            return false;
        }
        return code.contains(from) || (from.startsWith(root) && allowedJar(new File(from)));
    }

    /** A class loader of LabyMod's own, whose classes must come from a file we can check. */
    private static boolean labyLoader(ClassLoader loader) {
        String type = loader.getClass().getName();
        return type.startsWith("net.labymod.") || type.startsWith("net.laby.");
    }

    /**
     * For the pin workflow and tests: {@code check <jar>[:<jar>...] <class> <method>
     * <descriptor> ...} applies every patch to the first jar holding its class, in memory,
     * and reads the result back.
     */
    public static void main(String[] args) throws IOException {
        if (args.length < 5 || !"check".equals(args[0]) || (args.length - 2) % 3 != 0) {
            System.out.println("usage: check <jar>[:<jar>...] (<class> <method> <descriptor>)...");
            System.exit(2);
        }
        List<File> jars = new ArrayList<>();
        for (String jar : args[1].split(java.util.regex.Pattern.quote(File.pathSeparator))) {
            jars.add(new File(jar));
        }
        Map<String, List<Stub>> stubs = new HashMap<>();
        for (int i = 2; i < args.length; i += 3) {
            stubs.computeIfAbsent(args[i], k -> new ArrayList<>())
                    .add(new Stub(args[i + 1], args[i + 2]));
        }
        String missing = missingPatch(jars, stubs);
        if (missing != null) {
            System.out.println("missing " + missing);
            System.exit(1);
        }
        for (Map.Entry<String, List<Stub>> e : stubs.entrySet()) {
            ClassFile back = new ClassFile(patched(classIn(jars, e.getKey()), e.getValue()));
            for (Stub m : e.getValue()) {
                ClassFile.Method method = back.method(m.method, m.descriptor);
                byte[] body = method.attributes.get(back.codeOf(method));
                int length = ((body[4] & 0xFF) << 24) | ((body[5] & 0xFF) << 16)
                        | ((body[6] & 0xFF) << 8) | (body[7] & 0xFF);
                if (length > 2) {
                    System.out.println("not emptied " + m.method);
                    System.exit(1);
                }
                System.out.println("ok " + simple(e.getKey()) + "." + m.method);
            }
        }
    }
}
