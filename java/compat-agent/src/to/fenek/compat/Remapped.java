package to.fenek.compat;

import java.io.ByteArrayInputStream;
import java.io.DataInputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Enumeration;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.zip.ZipEntry;
import java.util.zip.ZipFile;

/**
 * Whether a jar LabyMod remapped for the running game is its addon jar with the game's
 * names changed, and nothing else.
 *
 * <p>Remapping renames the game's classes and members inside an addon's classes; it never
 * adds a class, changes code, a string or a call to the JDK, and leaves nested jars and
 * native libraries as they are. So each class of the remapped jar is compared with the
 * addon's class of the same name, instruction by instruction: the same instructions, the
 * same constants and the same calls, where a name of the game may stand for another name
 * of the game, the same one everywhere in the jar. Annotations are compared the same way:
 * a mixin's say where its code goes in the game. Every other entry (nested jars, native
 * libraries, mixin settings, services) must be the addon's bytes, but for the two the
 * remapper writes anew. The manifest's main attributes must be the addon's, and so must each
 * section for an entry that is left. An access widener may hold only the addon's lines, in
 * their order, with the game's names changed as in the classes. What
 * is left in a class (debug tables, type annotations) is not code and is not compared.
 */
final class Remapped {
    /** Bounds on what is read: far above any addon. */
    private static final int MAX_ENTRY = 16 << 20;

    private static final int MAX_ENTRIES = 65_536;

    /** The game's own names, which remapping changes: one class name for another. */
    private final Map<String, String> classes = new HashMap<>();

    private final Map<String, String> classesBack = new HashMap<>();

    /** A member, as {@code owner.name descriptor} in the addon, to its name when remapped. */
    private final Map<String, String> members = new HashMap<>();

    /** The addon's own classes: their names stay, their members may take a game name. */
    private final java.util.Set<String> own = new java.util.HashSet<>();

    /** Whether a name seen for the first time is learned: in classes, not in wideners. */
    private boolean learning = true;

    private Remapped() {}

    /** Whether {@code remapped} is {@code source} remapped. */
    static boolean same(File remapped, File source) throws IOException {
        Remapped names = new Remapped();
        try (ZipFile from = new ZipFile(source); ZipFile to = new ZipFile(remapped)) {
            int count = 0;
            for (Enumeration<? extends ZipEntry> e = from.entries(); e.hasMoreElements(); ) {
                String name = e.nextElement().getName();
                if (name.endsWith(".class")) {
                    names.own.add(name.substring(0, name.length() - ".class".length()));
                }
                if (++count > MAX_ENTRIES) {
                    return false;
                }
            }
            count = 0;
            java.util.Set<String> seen = new java.util.HashSet<>();
            List<byte[][]> wideners = new ArrayList<>();
            for (Enumeration<? extends ZipEntry> e = to.entries(); e.hasMoreElements(); ) {
                ZipEntry entry = e.nextElement();
                String name = entry.getName();
                if (++count > MAX_ENTRIES) {
                    return false;
                }
                // Two entries of one name: which one a loader reads is up to the loader.
                if (!seen.add(name)) {
                    return false;
                }
                if (entry.isDirectory()) {
                    continue;
                }
                ZipEntry original = from.getEntry(name);
                if (original == null || original.isDirectory()) {
                    return false;
                }
                byte[] theirs = read(from, original);
                byte[] mine = read(to, entry);
                if (name.endsWith(".accesswidener")) {
                    wideners.add(new byte[][] {theirs, mine});
                } else if (!names.sameEntry(name, theirs, mine)) {
                    return false;
                }
            }
            String manifest = java.util.jar.JarFile.MANIFEST_NAME;
            if (from.getEntry(manifest) != null && to.getEntry(manifest) == null) {
                return false;
            }
            // Last, when the classes have told how the game's names changed.
            names.learning = false;
            for (byte[][] pair : wideners) {
                if (!Arrays.equals(pair[0], pair[1]) && !names.sameWidener(pair[0], pair[1])) {
                    return false;
                }
            }
        }
        return true;
    }

    private boolean sameEntry(String name, byte[] theirs, byte[] mine) throws IOException {
        if (name.toLowerCase(java.util.Locale.ROOT).endsWith(".class")) {
            return sameClass(theirs, mine);
        }
        if (Arrays.equals(theirs, mine)) {
            return true;
        }
        return name.equals(java.util.jar.JarFile.MANIFEST_NAME) && sameManifest(theirs, mine);
    }

    /**
     * Whether a manifest says what the addon's does. The remapper drops the sections with the
     * signatures of its entries, and only those; one that is left must be the addon's own.
     */
    private static boolean sameManifest(byte[] theirs, byte[] mine) throws IOException {
        java.util.jar.Manifest from = new java.util.jar.Manifest(new ByteArrayInputStream(theirs));
        java.util.jar.Manifest to = new java.util.jar.Manifest(new ByteArrayInputStream(mine));
        for (Map.Entry<String, java.util.jar.Attributes> e : to.getEntries().entrySet()) {
            if (!e.getValue().equals(from.getEntries().get(e.getKey()))) {
                return false;
            }
        }
        for (Map.Entry<String, java.util.jar.Attributes> e : from.getEntries().entrySet()) {
            if (!to.getEntries().containsKey(e.getKey()) && !onlyDigests(e.getValue())) {
                return false;
            }
        }
        return from.getMainAttributes().equals(to.getMainAttributes());
    }

    /** Whether a manifest's section only signs its entry: {@code SHA-256-Digest} and such. */
    private static boolean onlyDigests(java.util.jar.Attributes section) {
        for (Object name : section.keySet()) {
            if (!name.toString().toLowerCase(java.util.Locale.ROOT).endsWith("-digest")) {
                return false;
            }
        }
        return true;
    }

    /**
     * Whether an access widener is the addon's with the game's names changed. The remapper
     * drops a line whose names it cannot change, and adds none.
     */
    private boolean sameWidener(byte[] theirs, byte[] mine) {
        List<String[]> from = lines(theirs);
        List<String[]> to = lines(mine);
        // The first line: accessWidener, the version, and the names it is written in.
        if (from.isEmpty() || to.isEmpty()
                || from.get(0).length != 3 || to.get(0).length != 3
                || !from.get(0)[0].equals("accessWidener") || !to.get(0)[0].equals("accessWidener")
                || !from.get(0)[1].equals(to.get(0)[1])) {
            return false;
        }
        int next = 1;
        for (String[] line : to.subList(1, to.size())) {
            while (next < from.size() && !sameLine(from.get(next), line)) {
                next++;
            }
            if (next++ >= from.size()) {
                return false;
            }
        }
        return true;
    }

    /** {@code <access> class <owner>}, or {@code <access> <kind> <owner> <name> <descriptor>}. */
    private boolean sameLine(String[] from, String[] to) {
        if (from.length != to.length || !from[0].equals(to[0]) || !from[1].equals(to[1])) {
            return false;
        }
        if (from[1].equals("class")) {
            return from.length == 3 && type(from[2], to[2]);
        }
        return from.length == 5
                && type(from[2], to[2])
                && member(from[2], from[3], from[4], to[3])
                && descriptor(from[4], to[4]);
    }

    /** A widener's lines as words, without its comments and empty lines. */
    private static List<String[]> lines(byte[] widener) {
        List<String[]> out = new ArrayList<>();
        String text = new String(widener, java.nio.charset.StandardCharsets.UTF_8);
        for (String line : text.split("\\R")) {
            int comment = line.indexOf('#');
            String plain = (comment < 0 ? line : line.substring(0, comment)).trim();
            if (!plain.isEmpty()) {
                String[] words = plain.split("\\s+");
                // Too few words to be a line of either kind matches none.
                out.add(words.length < 3 ? new String[] {"", "", ""} : words);
            }
        }
        return out;
    }

    private static byte[] read(ZipFile zip, ZipEntry entry) throws IOException {
        if (entry.getSize() > MAX_ENTRY) {
            throw new IOException("too big");
        }
        try (InputStream in = zip.getInputStream(entry)) {
            java.io.ByteArrayOutputStream out = new java.io.ByteArrayOutputStream();
            byte[] buffer = new byte[64 * 1024];
            int n;
            while ((n = in.read(buffer)) > 0) {
                out.write(buffer, 0, n);
                if (out.size() > MAX_ENTRY) {
                    throw new IOException("too big");
                }
            }
            return out.toByteArray();
        }
    }

    /**
     * A class of the game: obfuscated ones have no package, the rest are Minecraft's. The
     * wrapper that starts LabyMod is a library under Minecraft's name, not the game.
     */
    static boolean game(String name) {
        return name.indexOf('/') < 0
                || (name.startsWith("net/minecraft/") && !name.startsWith("net/minecraft/launchwrapper/"))
                || name.startsWith("com/mojang/blaze3d/")
                || name.startsWith("com/mojang/math/")
                || name.startsWith("com/mojang/realmsclient/");
    }

    // ---------------------------------------------------------------- classes

    /** A class read for comparing: its pool, fields and methods with their code. */
    private static final class Parsed {
        final int[] tags;
        /** Each entry's operands: one or two pool indexes, or the value's raw bits. */
        final long[] a;
        final int[] b;
        final String[] text;
        int access;
        int thisClass;
        int superClass;
        int[] interfaces;
        final List<int[]> fields = new ArrayList<>();
        final List<Integer> constants = new ArrayList<>();
        final List<int[]> methods = new ArrayList<>();
        final List<byte[]> code = new ArrayList<>();
        final List<int[]> bootstraps = new ArrayList<>();
        /** The annotations by attribute name: of the class, then each field, each method. */
        final List<Map<String, byte[]>> annotations = new ArrayList<>();

        Parsed(byte[] bytes) throws IOException {
            DataInputStream in = new DataInputStream(new ByteArrayInputStream(bytes));
            if (in.readInt() != 0xCAFEBABE) {
                throw new IOException("not a class");
            }
            in.readUnsignedShort();
            in.readUnsignedShort();
            int count = in.readUnsignedShort();
            tags = new int[count];
            a = new long[count];
            b = new int[count];
            text = new String[count];
            for (int i = 1; i < count; i++) {
                int tag = in.readUnsignedByte();
                tags[i] = tag;
                switch (tag) {
                    case 1:
                        text[i] = in.readUTF();
                        break;
                    case 7: case 8: case 16: case 19: case 20:
                        a[i] = in.readUnsignedShort();
                        break;
                    case 15:
                        a[i] = in.readUnsignedByte();
                        b[i] = in.readUnsignedShort();
                        break;
                    case 3: case 4:
                        a[i] = in.readInt();
                        break;
                    case 9: case 10: case 11: case 12: case 17: case 18:
                        a[i] = in.readUnsignedShort();
                        b[i] = in.readUnsignedShort();
                        break;
                    case 5: case 6:
                        a[i] = in.readLong();
                        i++;
                        break;
                    default:
                        throw new IOException("constant " + tag);
                }
            }
            access = in.readUnsignedShort();
            thisClass = in.readUnsignedShort();
            superClass = in.readUnsignedShort();
            interfaces = new int[in.readUnsignedShort()];
            for (int i = 0; i < interfaces.length; i++) {
                interfaces[i] = in.readUnsignedShort();
            }
            Map<String, byte[]> ofClass = new HashMap<>();
            annotations.add(ofClass);
            int fieldCount = in.readUnsignedShort();
            for (int i = 0; i < fieldCount; i++) {
                int[] f = {in.readUnsignedShort(), in.readUnsignedShort(), in.readUnsignedShort()};
                int value = 0;
                Map<String, byte[]> ofField = new HashMap<>();
                annotations.add(ofField);
                int attributes = in.readUnsignedShort();
                for (int k = 0; k < attributes; k++) {
                    String name = utf8(in.readUnsignedShort());
                    byte[] data = attribute(in);
                    if ("ConstantValue".equals(name) && data.length == 2) {
                        value = ((data[0] & 0xFF) << 8) | (data[1] & 0xFF);
                    }
                    annotated(ofField, name, data);
                }
                fields.add(f);
                constants.add(value);
            }
            int methodCount = in.readUnsignedShort();
            for (int i = 0; i < methodCount; i++) {
                int[] m = {in.readUnsignedShort(), in.readUnsignedShort(), in.readUnsignedShort()};
                byte[] body = null;
                Map<String, byte[]> ofMethod = new HashMap<>();
                annotations.add(ofMethod);
                int attributes = in.readUnsignedShort();
                for (int k = 0; k < attributes; k++) {
                    String name = utf8(in.readUnsignedShort());
                    byte[] data = attribute(in);
                    if ("Code".equals(name)) {
                        if (body != null) {
                            throw new IOException("two bodies");
                        }
                        body = data;
                    }
                    annotated(ofMethod, name, data);
                }
                methods.add(m);
                code.add(body);
            }
            int attributes = in.readUnsignedShort();
            for (int k = 0; k < attributes; k++) {
                String name = utf8(in.readUnsignedShort());
                byte[] data = attribute(in);
                annotated(ofClass, name, data);
                if ("BootstrapMethods".equals(name)) {
                    DataInputStream bin = new DataInputStream(new ByteArrayInputStream(data));
                    int n = bin.readUnsignedShort();
                    for (int j = 0; j < n; j++) {
                        int handle = bin.readUnsignedShort();
                        int args = bin.readUnsignedShort();
                        int[] entry = new int[1 + args];
                        entry[0] = handle;
                        for (int x = 0; x < args; x++) {
                            entry[1 + x] = bin.readUnsignedShort();
                        }
                        bootstraps.add(entry);
                    }
                }
            }
            if (in.read() != -1) {
                throw new IOException("bytes after the class");
            }
        }

        private static void annotated(Map<String, byte[]> to, String name, byte[] data)
                throws IOException {
            if (ANNOTATIONS.contains(name) && to.put(name, data) != null) {
                throw new IOException("annotations twice");
            }
        }

        private static byte[] attribute(DataInputStream in) throws IOException {
            int length = in.readInt();
            if (length < 0 || length > in.available()) {
                throw new IOException("an attribute longer than the class");
            }
            byte[] data = new byte[length];
            in.readFully(data);
            return data;
        }

        String utf8(int index) throws IOException {
            if (index <= 0 || index >= tags.length || tags[index] != 1) {
                throw new IOException("not text");
            }
            return text[index];
        }

        String className(int index) throws IOException {
            if (index <= 0 || index >= tags.length || tags[index] != 7) {
                throw new IOException("not a class");
            }
            return utf8((int) a[index]);
        }
    }

    private static final List<String> ANNOTATIONS = Arrays.asList(
            "RuntimeVisibleAnnotations", "RuntimeInvisibleAnnotations",
            "RuntimeVisibleParameterAnnotations", "RuntimeInvisibleParameterAnnotations",
            "AnnotationDefault");

    private Parsed s;
    private Parsed r;

    boolean sameClass(byte[] sourceBytes, byte[] remappedBytes) throws IOException {
        s = new Parsed(sourceBytes);
        r = new Parsed(remappedBytes);
        String self = s.className(s.thisClass);
        if (s.access != r.access || !self.equals(r.className(r.thisClass))) {
            return false;
        }
        if ((s.superClass == 0) != (r.superClass == 0)
                || (s.superClass != 0 && !type(s.className(s.superClass), r.className(r.superClass)))) {
            return false;
        }
        if (s.interfaces.length != r.interfaces.length) {
            return false;
        }
        for (int i = 0; i < s.interfaces.length; i++) {
            if (!type(s.className(s.interfaces[i]), r.className(r.interfaces[i]))) {
                return false;
            }
        }
        if (s.fields.size() != r.fields.size() || s.methods.size() != r.methods.size()) {
            return false;
        }
        for (int i = 0; i < s.fields.size(); i++) {
            int[] f = s.fields.get(i);
            int[] g = r.fields.get(i);
            int cs = s.constants.get(i);
            int cr = r.constants.get(i);
            if (f[0] != g[0]
                    || !member(self, s.utf8(f[1]), s.utf8(f[2]), r.utf8(g[1]))
                    || !descriptor(s.utf8(f[2]), r.utf8(g[2]))
                    || (cs == 0) != (cr == 0)
                    || (cs != 0 && !constant(cs, cr))) {
                return false;
            }
        }
        for (int i = 0; i < s.methods.size(); i++) {
            int[] m = s.methods.get(i);
            int[] n = r.methods.get(i);
            if (m[0] != n[0]
                    || !member(self, s.utf8(m[1]), s.utf8(m[2]), r.utf8(n[1]))
                    || !descriptor(s.utf8(m[2]), r.utf8(n[2]))
                    || !code(s.code.get(i), r.code.get(i))) {
                return false;
            }
        }
        for (int i = 0; i < s.annotations.size(); i++) {
            Map<String, byte[]> x = s.annotations.get(i);
            Map<String, byte[]> y = r.annotations.get(i);
            if (!x.keySet().equals(y.keySet())) {
                return false;
            }
            for (Map.Entry<String, byte[]> e : x.entrySet()) {
                if (!annotations(e.getKey(), e.getValue(), y.get(e.getKey()))) {
                    return false;
                }
            }
        }
        return true;
    }

    // ---------------------------------------------------------------- annotations

    /** How deep annotations inside annotations are read. */
    private static final int MAX_DEPTH = 16;

    private boolean annotations(String attribute, byte[] from, byte[] to) throws IOException {
        DataInputStream a = new DataInputStream(new ByteArrayInputStream(from));
        DataInputStream b = new DataInputStream(new ByteArrayInputStream(to));
        boolean same;
        if (attribute.equals("AnnotationDefault")) {
            same = value(a, b, 0);
        } else {
            int lists = 1;
            if (attribute.contains("Parameter")) {
                lists = a.readUnsignedByte();
                if (lists != b.readUnsignedByte()) {
                    return false;
                }
            }
            same = true;
            for (int i = 0; same && i < lists; i++) {
                int count = a.readUnsignedShort();
                same = count == b.readUnsignedShort();
                for (int k = 0; same && k < count; k++) {
                    same = annotation(a, b, 0);
                }
            }
        }
        return same && a.read() == -1 && b.read() == -1;
    }

    private boolean annotation(DataInputStream a, DataInputStream b, int depth) throws IOException {
        if (depth > MAX_DEPTH
                || !descriptor(s.utf8(a.readUnsignedShort()), r.utf8(b.readUnsignedShort()))) {
            return false;
        }
        int count = a.readUnsignedShort();
        if (count != b.readUnsignedShort()) {
            return false;
        }
        for (int i = 0; i < count; i++) {
            if (!s.utf8(a.readUnsignedShort()).equals(r.utf8(b.readUnsignedShort()))
                    || !value(a, b, depth + 1)) {
                return false;
            }
        }
        return true;
    }

    /** One value: only a class it names can be the game's by another name, a text never. */
    private boolean value(DataInputStream a, DataInputStream b, int depth) throws IOException {
        int tag = a.readUnsignedByte();
        if (depth > MAX_DEPTH || tag != b.readUnsignedByte()) {
            return false;
        }
        switch (tag) {
            case 's':
                return s.utf8(a.readUnsignedShort()).equals(r.utf8(b.readUnsignedShort()));
            case 'c':
                return descriptor(s.utf8(a.readUnsignedShort()), r.utf8(b.readUnsignedShort()));
            case 'e':
                return descriptor(s.utf8(a.readUnsignedShort()), r.utf8(b.readUnsignedShort()))
                        && s.utf8(a.readUnsignedShort()).equals(r.utf8(b.readUnsignedShort()));
            case '@':
                return annotation(a, b, depth + 1);
            case '[': {
                int count = a.readUnsignedShort();
                if (count != b.readUnsignedShort()) {
                    return false;
                }
                for (int i = 0; i < count; i++) {
                    if (!value(a, b, depth + 1)) {
                        return false;
                    }
                }
                return true;
            }
            default:
                return constant(a.readUnsignedShort(), b.readUnsignedShort());
        }
    }

    // ---------------------------------------------------------------- names

    /** A class name in the addon and in the remapped jar: the same, or the game's renamed. */
    private boolean type(String from, String to) {
        if (from.startsWith("[") || to.startsWith("[")) {
            return descriptor(from, to);
        }
        boolean renamable = game(from) && !own.contains(from);
        if (!renamable) {
            return from.equals(to);
        }
        if (!game(to) || own.contains(to)) {
            return false;
        }
        // A widener also names classes of the game that no class of the addon uses, so one not
        // learned there is let through: a widener opens the game's members and changes no code.
        String was = learning ? classes.putIfAbsent(from, to) : classes.get(from);
        String back = learning ? classesBack.putIfAbsent(to, from) : classesBack.get(to);
        return (was == null || was.equals(to)) && (back == null || back.equals(from));
    }

    /**
     * A member's name: only a member of the game's classes or of the addon's own (which may
     * stand for the game's member it overrides) can change, the same way wherever it is
     * named; the JDK's, LabyMod's, a library's and constructors' never do.
     */
    private boolean member(String owner, String name, String descriptor, String to) {
        boolean renamable = (game(owner) || own.contains(owner)) && !owner.startsWith("[")
                && !name.startsWith("<");
        if (!renamable) {
            return name.equals(to);
        }
        if (to.startsWith("<")) {
            return false;
        }
        // The remapper finds a widener's member by its name alone, so there it may be called
        // otherwise than in the classes: its class is what must match.
        String was = learning ? members.putIfAbsent(owner + '.' + name + ' ' + descriptor, to) : null;
        return was == null || was.equals(to);
    }

    /** Two descriptors (or a field's type) with the same shape and the same classes. */
    private boolean descriptor(String from, String to) {
        int i = 0;
        int j = 0;
        while (i < from.length() && j < to.length()) {
            char c = from.charAt(i);
            if (c != to.charAt(j)) {
                return false;
            }
            if (c == 'L') {
                int end = from.indexOf(';', i);
                int endTo = to.indexOf(';', j);
                if (end < 0 || endTo < 0 || !type(from.substring(i + 1, end), to.substring(j + 1, endTo))) {
                    return false;
                }
                i = end + 1;
                j = endTo + 1;
            } else {
                i++;
                j++;
            }
        }
        return i == from.length() && j == to.length();
    }

    // ---------------------------------------------------------------- constants

    /** Two pool entries that stand for the same thing. */
    private boolean constant(int x, int y) throws IOException {
        if (x <= 0 || y <= 0 || x >= s.tags.length || y >= r.tags.length || s.tags[x] != r.tags[y]) {
            return false;
        }
        switch (s.tags[x]) {
            case 3: case 4: case 5: case 6:
                return s.a[x] == r.a[y];
            case 8:
                return s.utf8((int) s.a[x]).equals(r.utf8((int) r.a[y]));
            case 7:
                return type(s.className(x), r.className(y));
            case 16:
                return descriptor(s.utf8((int) s.a[x]), r.utf8((int) r.a[y]));
            case 19: case 20:
                return s.utf8((int) s.a[x]).equals(r.utf8((int) r.a[y]));
            case 15:
                return s.a[x] == r.a[y] && constant(s.b[x], r.b[y]);
            case 9: case 10: case 11: {
                String owner = s.className((int) s.a[x]);
                if (!type(owner, r.className((int) r.a[y]))) {
                    return false;
                }
                int nt = s.b[x];
                int ntTo = r.b[y];
                if (s.tags[nt] != 12 || r.tags[ntTo] != 12) {
                    return false;
                }
                String name = s.utf8((int) s.a[nt]);
                String desc = s.utf8(s.b[nt]);
                return member(owner, name, desc, r.utf8((int) r.a[ntTo]))
                        && descriptor(desc, r.utf8(r.b[ntTo]));
            }
            case 17: case 18: {
                int bs = (int) s.a[x];
                int bsTo = (int) r.a[y];
                if (bs >= s.bootstraps.size() || bsTo >= r.bootstraps.size()) {
                    return false;
                }
                int[] p = s.bootstraps.get(bs);
                int[] q = r.bootstraps.get(bsTo);
                if (p.length != q.length) {
                    return false;
                }
                for (int k = 0; k < p.length; k++) {
                    if (!constant(p[k], q[k])) {
                        return false;
                    }
                }
                int nt = s.b[x];
                int ntTo = r.b[y];
                if (s.tags[nt] != 12 || r.tags[ntTo] != 12) {
                    return false;
                }
                String desc = s.utf8(s.b[nt]);
                if (!descriptor(desc, r.utf8(r.b[ntTo]))) {
                    return false;
                }
                // A lambda's name is its interface's method, which may be the game's.
                String result = desc.substring(desc.indexOf(')') + 1);
                String owner = result.startsWith("L") ? result.substring(1, result.length() - 1) : "java/";
                return member(owner, s.utf8((int) s.a[nt]), "dynamic " + desc, r.utf8((int) r.a[ntTo]));
            }
            default:
                return false;
        }
    }

    // ---------------------------------------------------------------- code

    /** One instruction, with operands read: what is compared. */
    private static final class Insn {
        int op;
        int pc;
        /** Plain operands (locals, immediates, counts) and pool indexes, by kind. */
        int[] values = new int[0];
        int pool;
        int[] targets = new int[0];
    }

    private boolean code(byte[] from, byte[] to) throws IOException {
        if (from == null || to == null) {
            return from == to;
        }
        DataInputStream a = new DataInputStream(new ByteArrayInputStream(from));
        DataInputStream b = new DataInputStream(new ByteArrayInputStream(to));
        a.readInt();
        b.readInt();
        int la = a.readInt();
        int lb = b.readInt();
        if (la < 0 || lb < 0 || la > a.available() || lb > b.available()) {
            return false;
        }
        byte[] ca = new byte[la];
        byte[] cb = new byte[lb];
        a.readFully(ca);
        b.readFully(cb);
        List<Insn> x = instructions(ca);
        List<Insn> y = instructions(cb);
        if (x.size() != y.size()) {
            return false;
        }
        Map<Integer, Integer> at = index(x, ca.length);
        Map<Integer, Integer> atTo = index(y, cb.length);
        for (int i = 0; i < x.size(); i++) {
            Insn p = x.get(i);
            Insn q = y.get(i);
            if (p.op != q.op || !Arrays.equals(p.values, q.values)
                    || p.targets.length != q.targets.length) {
                return false;
            }
            for (int k = 0; k < p.targets.length; k++) {
                Integer u = at.get(p.targets[k]);
                Integer v = atTo.get(q.targets[k]);
                if (u == null || !u.equals(v)) {
                    return false;
                }
            }
            if ((p.pool == 0) != (q.pool == 0) || (p.pool != 0 && !constant(p.pool, q.pool))) {
                return false;
            }
        }
        int handlers = a.readUnsignedShort();
        if (handlers != b.readUnsignedShort()) {
            return false;
        }
        for (int i = 0; i < handlers; i++) {
            for (int k = 0; k < 3; k++) {
                Integer u = at.get(a.readUnsignedShort());
                Integer v = atTo.get(b.readUnsignedShort());
                if (u == null || !u.equals(v)) {
                    return false;
                }
            }
            int type = a.readUnsignedShort();
            int typeTo = b.readUnsignedShort();
            if ((type == 0) != (typeTo == 0) || (type != 0 && !constant(type, typeTo))) {
                return false;
            }
        }
        return true;
    }

    /** Each instruction's place, and the end of the code, to its number. */
    private static Map<Integer, Integer> index(List<Insn> list, int end) {
        Map<Integer, Integer> at = new HashMap<>();
        for (int i = 0; i < list.size(); i++) {
            at.put(list.get(i).pc, i);
        }
        at.put(end, list.size());
        return at;
    }

    private static int u16(byte[] c, int at) {
        return ((c[at] & 0xFF) << 8) | (c[at + 1] & 0xFF);
    }

    private static int s32(byte[] c, int at) {
        return ((c[at] & 0xFF) << 24) | ((c[at + 1] & 0xFF) << 16) | ((c[at + 2] & 0xFF) << 8)
                | (c[at + 3] & 0xFF);
    }

    /**
     * The instructions of a method body, each in one form: {@code ldc_w} as {@code ldc},
     * {@code goto_w} as {@code goto}, {@code iload_0} as {@code iload 0}, a wide local as a
     * plain one. A remapper may write any of these for the other.
     */
    static List<Insn> instructions(byte[] c) throws IOException {
        List<Insn> out = new ArrayList<>();
        int pc = 0;
        while (pc < c.length) {
            Insn insn = new Insn();
            insn.pc = pc;
            int op = c[pc] & 0xFF;
            int length = ClassFile.instructionLength(c, 0, pc);
            if (pc + length > c.length) {
                throw new IOException("code ends inside an instruction");
            }
            insn.op = op;
            if (op >= 0x1A && op <= 0x2D) {
                // xload_n: iload, lload, fload, dload, aload, four each.
                insn.op = 0x15 + (op - 0x1A) / 4;
                insn.values = new int[] {(op - 0x1A) % 4};
            } else if (op >= 0x3B && op <= 0x4E) {
                insn.op = 0x36 + (op - 0x3B) / 4;
                insn.values = new int[] {(op - 0x3B) % 4};
            } else if (op == 0xC4) {
                int inner = c[pc + 1] & 0xFF;
                insn.op = inner;
                insn.values = inner == 0x84
                        ? new int[] {u16(c, pc + 2), (short) u16(c, pc + 4)}
                        : new int[] {u16(c, pc + 2)};
            } else if ((op >= 0x15 && op <= 0x19) || (op >= 0x36 && op <= 0x3A) || op == 0xA9) {
                insn.values = new int[] {c[pc + 1] & 0xFF};
            } else if (op == 0x84) {
                insn.values = new int[] {c[pc + 1] & 0xFF, c[pc + 2]};
            } else if (op == 0x10) {
                insn.values = new int[] {c[pc + 1]};
            } else if (op == 0x11) {
                insn.values = new int[] {(short) u16(c, pc + 1)};
            } else if (op == 0xBC) {
                insn.values = new int[] {c[pc + 1] & 0xFF};
            } else if (op == 0x12) {
                insn.pool = c[pc + 1] & 0xFF;
            } else if (op == 0x13) {
                insn.op = 0x12;
                insn.pool = u16(c, pc + 1);
            } else if (op == 0x14 || (op >= 0xB2 && op <= 0xB8) || op == 0xBB || op == 0xBD
                    || op == 0xC0 || op == 0xC1) {
                insn.pool = u16(c, pc + 1);
            } else if (op == 0xB9) {
                insn.pool = u16(c, pc + 1);
                insn.values = new int[] {c[pc + 3] & 0xFF};
            } else if (op == 0xBA) {
                insn.pool = u16(c, pc + 1);
            } else if (op == 0xC5) {
                insn.pool = u16(c, pc + 1);
                insn.values = new int[] {c[pc + 3] & 0xFF};
            } else if ((op >= 0x99 && op <= 0xA8) || op == 0xC6 || op == 0xC7) {
                insn.targets = new int[] {pc + (short) u16(c, pc + 1)};
            } else if (op == 0xC8 || op == 0xC9) {
                insn.op = op == 0xC8 ? 0xA7 : 0xA8;
                insn.targets = new int[] {pc + s32(c, pc + 1)};
            } else if (op == 0xAA) {
                int at = pc + 1 + (3 - (pc % 4));
                int low = s32(c, at + 4);
                int high = s32(c, at + 8);
                int n = high - low + 1;
                insn.values = new int[] {low, high};
                insn.targets = new int[n + 1];
                insn.targets[0] = pc + s32(c, at);
                for (int k = 0; k < n; k++) {
                    insn.targets[k + 1] = pc + s32(c, at + 12 + k * 4);
                }
            } else if (op == 0xAB) {
                int at = pc + 1 + (3 - (pc % 4));
                int n = s32(c, at + 4);
                insn.values = new int[n];
                insn.targets = new int[n + 1];
                insn.targets[0] = pc + s32(c, at);
                for (int k = 0; k < n; k++) {
                    insn.values[k] = s32(c, at + 8 + k * 8);
                    insn.targets[k + 1] = pc + s32(c, at + 12 + k * 8);
                }
            }
            out.add(insn);
            pc += length;
        }
        return out;
    }
}
