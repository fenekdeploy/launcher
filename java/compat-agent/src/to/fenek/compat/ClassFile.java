package to.fenek.compat;

import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.util.ArrayList;
import java.util.List;

/**
 * Just enough of a class file to change method bodies: the constant pool, read and
 * added to at its end, and each method's attributes. Fields and the class's own attributes
 * are copied as they are; nothing in them points into the pool by offset, and entries
 * only ever go after the existing ones, so every old index keeps its meaning.
 */
final class ClassFile {
    static final int ACC_PUBLIC = 0x0001;
    static final int ACC_PRIVATE = 0x0002;
    static final int ACC_STATIC = 0x0008;
    static final int ACC_NATIVE = 0x0100;
    static final int ACC_INTERFACE = 0x0200;
    static final int ACC_ABSTRACT = 0x0400;
    static final int ACC_SYNTHETIC = 0x1000;

    /** A bound on what is read: no class of LabyMod's comes near it. */
    private static final int MAX_POOL = 65_535;

    static final class Method {
        int access;
        int name;
        int descriptor;
        final List<int[]> attributeNames = new ArrayList<>();
        final List<byte[]> attributes = new ArrayList<>();
    }

    final int minor;
    final int major;
    /** Pool entries from index 1; a long or double takes its next index as {@code null}. */
    private final List<byte[]> pool = new ArrayList<>();
    private final List<String> utf8 = new ArrayList<>();
    final int access;
    final int thisClass;
    private final byte[] middle;
    final List<Method> methods = new ArrayList<>();
    private final byte[] tail;

    ClassFile(byte[] bytes) throws IOException {
        DataInputStream in = new DataInputStream(new ByteArrayInputStream(bytes));
        if (in.readInt() != 0xCAFEBABE) {
            throw new IOException("not a class");
        }
        minor = in.readUnsignedShort();
        major = in.readUnsignedShort();
        int count = in.readUnsignedShort();
        pool.add(null);
        utf8.add(null);
        for (int i = 1; i < count; i++) {
            int tag = in.readUnsignedByte();
            ByteArrayOutputStream raw = new ByteArrayOutputStream();
            DataOutputStream out = new DataOutputStream(raw);
            out.writeByte(tag);
            String text = null;
            switch (tag) {
                case 1:
                    text = in.readUTF();
                    out.writeUTF(text);
                    break;
                case 7: case 8: case 16: case 19: case 20:
                    out.writeShort(in.readUnsignedShort());
                    break;
                case 15:
                    out.writeByte(in.readUnsignedByte());
                    out.writeShort(in.readUnsignedShort());
                    break;
                case 3: case 4: case 9: case 10: case 11: case 12: case 17: case 18:
                    out.writeInt(in.readInt());
                    break;
                case 5: case 6:
                    out.writeLong(in.readLong());
                    break;
                default:
                    throw new IOException("constant " + tag);
            }
            pool.add(raw.toByteArray());
            utf8.add(text);
            if (tag == 5 || tag == 6) {
                pool.add(null);
                utf8.add(null);
                i++;
            }
        }
        access = in.readUnsignedShort();
        thisClass = in.readUnsignedShort();
        ByteArrayOutputStream middleBytes = new ByteArrayOutputStream();
        DataOutputStream middleOut = new DataOutputStream(middleBytes);
        middleOut.writeShort(in.readUnsignedShort());
        int interfaces = in.readUnsignedShort();
        middleOut.writeShort(interfaces);
        for (int i = 0; i < interfaces; i++) {
            middleOut.writeShort(in.readUnsignedShort());
        }
        int fields = in.readUnsignedShort();
        middleOut.writeShort(fields);
        for (int i = 0; i < fields; i++) {
            middleOut.writeShort(in.readUnsignedShort());
            middleOut.writeShort(in.readUnsignedShort());
            middleOut.writeShort(in.readUnsignedShort());
            copyAttributes(in, middleOut);
        }
        middle = middleBytes.toByteArray();
        int methodCount = in.readUnsignedShort();
        for (int i = 0; i < methodCount; i++) {
            Method m = new Method();
            m.access = in.readUnsignedShort();
            m.name = in.readUnsignedShort();
            m.descriptor = in.readUnsignedShort();
            int attributes = in.readUnsignedShort();
            for (int a = 0; a < attributes; a++) {
                int name = in.readUnsignedShort();
                byte[] data = attribute(in);
                m.attributeNames.add(new int[] {name});
                m.attributes.add(data);
            }
            methods.add(m);
        }
        ByteArrayOutputStream tailBytes = new ByteArrayOutputStream();
        copyAttributes(in, new DataOutputStream(tailBytes));
        tail = tailBytes.toByteArray();
        if (in.read() != -1) {
            throw new IOException("bytes after the class");
        }
    }

    /** An attribute's bytes; a length past the class's end is refused, not allocated. */
    private static byte[] attribute(DataInputStream in) throws IOException {
        int length = in.readInt();
        if (length < 0 || length > in.available()) {
            throw new IOException("an attribute longer than the class");
        }
        byte[] data = new byte[length];
        in.readFully(data);
        return data;
    }

    private static void copyAttributes(DataInputStream in, DataOutputStream out) throws IOException {
        int attributes = in.readUnsignedShort();
        out.writeShort(attributes);
        for (int a = 0; a < attributes; a++) {
            out.writeShort(in.readUnsignedShort());
            byte[] data = attribute(in);
            out.writeInt(data.length);
            out.write(data);
        }
    }

    String utf8(int index) {
        return index > 0 && index < utf8.size() ? utf8.get(index) : null;
    }

    int tag(int index) {
        byte[] raw = index > 0 && index < pool.size() ? pool.get(index) : null;
        return raw == null ? -1 : raw[0] & 0xFF;
    }

    /** The two-byte operands of a pool entry: {@code [first, second]}. */
    int[] refs(int index) {
        byte[] raw = pool.get(index);
        int first = ((raw[1] & 0xFF) << 8) | (raw[2] & 0xFF);
        int second = raw.length >= 5 ? ((raw[3] & 0xFF) << 8) | (raw[4] & 0xFF) : -1;
        return new int[] {first, second};
    }

    String className(int index) {
        return tag(index) == 7 ? utf8(refs(index)[0]) : null;
    }

    /** The class this one extends, or {@code null} for none. */
    String superName() {
        return className(((middle[0] & 0xFF) << 8) | (middle[1] & 0xFF));
    }

    boolean isInterface() {
        return (access & ACC_INTERFACE) != 0;
    }

    /** The index of a method reference with this owner, name and descriptor, or -1. */
    int findMethodRef(String owner, String name, String descriptor) {
        for (int i = 1; i < pool.size(); i++) {
            int tag = tag(i);
            if (tag != 10) {
                continue;
            }
            int[] r = refs(i);
            int[] nt = refs(r[1]);
            if (owner.equals(className(r[0]))
                    && name.equals(utf8(nt[0]))
                    && descriptor.equals(utf8(nt[1]))) {
                return i;
            }
        }
        return -1;
    }

    /**
     * Every method reference, of a class or an interface, with this owner, name and
     * descriptor: a class may hold the same one more than once, each a call site of its own.
     */
    List<Integer> findMethodRefs(String owner, String name, String descriptor) {
        List<Integer> found = new ArrayList<>();
        for (int[] ref : methodRefs(owner, name)) {
            if (descriptor.equals(utf8(ref[1]))) {
                found.add(ref[0]);
            }
        }
        return found;
    }

    /**
     * Points every method handle constant (a method reference such as {@code System::load},
     * or a bootstrap argument) at method reference {@code from} to the static method
     * {@code to} instead; returns how many. The static method takes the receiver first, so
     * the handle's type stays the same.
     */
    int retargetHandles(int from, int to) {
        int changed = 0;
        for (int i = 1; i < pool.size(); i++) {
            if (tag(i) != 15) {
                continue;
            }
            byte[] raw = pool.get(i);
            int index = ((raw[2] & 0xFF) << 8) | (raw[3] & 0xFF);
            if (index == from) {
                raw[1] = 6;
                raw[2] = (byte) (to >> 8);
                raw[3] = (byte) to;
                changed++;
            }
        }
        return changed;
    }

    /** Whether the class names this class or interface: by a member, a constant or its own. */
    boolean refersTo(String owner) {
        for (int i = 1; i < pool.size(); i++) {
            if (owner.equals(className(i))) {
                return true;
            }
        }
        return false;
    }

    /** Whether the class refers to a class, or an array of one, whose name starts with this. */
    boolean refersInto(String prefix) {
        for (int i = 1; i < pool.size(); i++) {
            String name = className(i);
            if (name != null && (name.startsWith(prefix)
                    || (name.startsWith("[") && name.contains("[L" + prefix)))) {
                return true;
            }
        }
        return false;
    }

    /** Whether the class refers to a method, of any owner, whose name starts with one of these. */
    boolean refersToMethodNamed(String... prefixes) {
        for (int i = 1; i < pool.size(); i++) {
            if (tag(i) != 10 && tag(i) != 11) {
                continue;
            }
            String name = utf8(refs(refs(i)[1])[0]);
            for (String prefix : prefixes) {
                if (name != null && name.startsWith(prefix)) {
                    return true;
                }
            }
        }
        return false;
    }

    /**
     * Every method reference, of a class or an interface, with this owner and name:
     * {@code [index, descriptor index]}.
     */
    List<int[]> methodRefs(String owner, String name) {
        List<int[]> found = new ArrayList<>();
        for (int i = 1; i < pool.size(); i++) {
            if (tag(i) != 10 && tag(i) != 11) {
                continue;
            }
            int[] r = refs(i);
            int[] nt = refs(r[1]);
            if (owner.equals(className(r[0])) && name.equals(utf8(nt[0]))) {
                found.add(new int[] {i, nt[1]});
            }
        }
        return found;
    }

    /**
     * A static method's arguments: {@code [slot, kind]}, the kind being {@code 'S'} for a
     * String, {@code 'A'} for another reference, else the primitive's letter.
     */
    static List<int[]> arguments(String descriptor) {
        List<int[]> out = new ArrayList<>();
        int slot = 0;
        int i = 1;
        while (descriptor.charAt(i) != ')') {
            char c = descriptor.charAt(i);
            if (c == 'L') {
                int end = descriptor.indexOf(';', i);
                boolean string = descriptor.substring(i, end + 1).equals("Ljava/lang/String;");
                out.add(new int[] {slot, string ? 'S' : 'A'});
                i = end + 1;
                slot++;
            } else if (c == '[') {
                while (descriptor.charAt(i) == '[') {
                    i++;
                }
                i = descriptor.charAt(i) == 'L' ? descriptor.indexOf(';', i) + 1 : i + 1;
                out.add(new int[] {slot, 'A'});
                slot++;
            } else {
                out.add(new int[] {slot, c});
                slot += c == 'J' || c == 'D' ? 2 : 1;
                i++;
            }
        }
        return out;
    }

    /** The {@code xload} opcode (with an index byte after it) for an argument kind. */
    static int loadOp(int kind) {
        switch (kind) {
            case 'J': return 0x16;
            case 'F': return 0x17;
            case 'D': return 0x18;
            case 'S': case 'A': return 0x19;
            default: return 0x15;
        }
    }

    /** The return opcode for a method descriptor. */
    static int returnOp(String descriptor) {
        switch (descriptor.charAt(descriptor.indexOf(')') + 1)) {
            case 'V': return 0xB1;
            case 'J': return 0xAD;
            case 'F': return 0xAE;
            case 'D': return 0xAF;
            case 'L': case '[': return 0xB0;
            default: return 0xAC;
        }
    }

    private int add(byte[] raw) throws IOException {
        if (pool.size() >= MAX_POOL) {
            throw new IOException("pool full");
        }
        pool.add(raw);
        utf8.add(null);
        return pool.size() - 1;
    }

    int addUtf8(String text) throws IOException {
        ByteArrayOutputStream raw = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(raw);
        out.writeByte(1);
        out.writeUTF(text);
        int index = add(raw.toByteArray());
        utf8.set(index, text);
        return index;
    }

    private int addPair(int tag, int first, int second) throws IOException {
        byte[] raw = second < 0
                ? new byte[] {(byte) tag, (byte) (first >> 8), (byte) first}
                : new byte[] {(byte) tag, (byte) (first >> 8), (byte) first,
                    (byte) (second >> 8), (byte) second};
        return add(raw);
    }

    int addClass(String name) throws IOException {
        return addPair(7, addUtf8(name), -1);
    }

    int addString(String text) throws IOException {
        return addPair(8, addUtf8(text), -1);
    }

    int addFieldRef(int owner, String name, String descriptor) throws IOException {
        int nt = addPair(12, addUtf8(name), addUtf8(descriptor));
        return addPair(9, owner, nt);
    }

    int addMethodRef(int owner, String name, String descriptor, boolean onInterface)
            throws IOException {
        int nt = addPair(12, addUtf8(name), addUtf8(descriptor));
        return addPair(onInterface ? 11 : 10, owner, nt);
    }

    Method method(String name, String descriptor) {
        for (Method m : methods) {
            if (name.equals(utf8(m.name)) && descriptor.equals(utf8(m.descriptor))) {
                return m;
            }
        }
        return null;
    }

    /** The {@code Code} attribute's position among a method's attributes, or -1. */
    int codeOf(Method m) {
        for (int a = 0; a < m.attributes.size(); a++) {
            if ("Code".equals(utf8(m.attributeNames.get(a)[0]))) {
                return a;
            }
        }
        return -1;
    }

    byte[] bytes() throws IOException {
        ByteArrayOutputStream buffer = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(buffer);
        out.writeInt(0xCAFEBABE);
        out.writeShort(minor);
        out.writeShort(major);
        out.writeShort(pool.size());
        for (int i = 1; i < pool.size(); i++) {
            byte[] raw = pool.get(i);
            if (raw != null) {
                out.write(raw);
            }
        }
        out.writeShort(access);
        out.writeShort(thisClass);
        out.write(middle);
        out.writeShort(methods.size());
        for (Method m : methods) {
            out.writeShort(m.access);
            out.writeShort(m.name);
            out.writeShort(m.descriptor);
            out.writeShort(m.attributes.size());
            for (int a = 0; a < m.attributes.size(); a++) {
                out.writeShort(m.attributeNames.get(a)[0]);
                out.writeInt(m.attributes.get(a).length);
                out.write(m.attributes.get(a));
            }
        }
        out.write(tail);
        out.flush();
        return buffer.toByteArray();
    }

    /** The local slots a method's arguments take, {@code this} included. */
    static int argumentSlots(String descriptor, boolean isStatic) {
        int slots = isStatic ? 0 : 1;
        int i = 1;
        while (descriptor.charAt(i) != ')') {
            char c = descriptor.charAt(i);
            if (c == 'J' || c == 'D') {
                slots += 2;
                i++;
            } else if (c == 'L') {
                slots++;
                i = descriptor.indexOf(';', i) + 1;
            } else if (c == '[') {
                slots++;
                while (descriptor.charAt(i) == '[') {
                    i++;
                }
                i = descriptor.charAt(i) == 'L' ? descriptor.indexOf(';', i) + 1 : i + 1;
            } else {
                slots++;
                i++;
            }
        }
        return slots;
    }

    /** A {@code Code} attribute's body that only returns a default value. */
    static byte[] emptyBody(String descriptor, boolean isStatic) throws IOException {
        char returns = descriptor.charAt(descriptor.indexOf(')') + 1);
        byte[] code;
        switch (returns) {
            case 'V': code = new byte[] {(byte) 0xB1}; break;
            case 'Z': case 'B': case 'C': case 'S': case 'I':
                code = new byte[] {0x03, (byte) 0xAC};
                break;
            case 'J': code = new byte[] {0x09, (byte) 0xAD}; break;
            case 'F': code = new byte[] {0x0B, (byte) 0xAE}; break;
            case 'D': code = new byte[] {0x0E, (byte) 0xAF}; break;
            default: code = new byte[] {0x01, (byte) 0xB0}; break;
        }
        return codeAttribute(2, argumentSlots(descriptor, isStatic), code);
    }

    static byte[] codeAttribute(int maxStack, int maxLocals, byte[] code) throws IOException {
        return guardedCode(maxStack, maxLocals, code, 0, 0, 0);
    }

    /**
     * A method body whose code before {@code handler} (0 for none) goes there when anything is
     * thrown, with the method's arguments and the {@code throwable} (its class's index) on the
     * stack; {@code map} is the index of the name {@code StackMapTable}.
     */
    static byte[] guardedCode(int maxStack, int maxLocals, byte[] code, int handler, int throwable,
            int map) throws IOException {
        ByteArrayOutputStream buffer = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(buffer);
        out.writeShort(maxStack);
        out.writeShort(maxLocals);
        out.writeInt(code.length);
        out.write(code);
        out.writeShort(handler == 0 ? 0 : 1);
        if (handler != 0) {
            out.writeShort(0);
            out.writeShort(handler);
            out.writeShort(handler);
            out.writeShort(throwable);
        }
        out.writeShort(handler == 0 ? 0 : 1);
        if (handler != 0) {
            out.writeShort(map);
            out.writeInt(8);
            out.writeShort(1);
            // same_locals_1_stack_item_frame_extended, an object of that class.
            out.writeByte(247);
            out.writeShort(handler);
            out.writeByte(7);
            out.writeShort(throwable);
        }
        out.flush();
        return buffer.toByteArray();
    }

    /**
     * Every {@code invokestatic} or {@code invokevirtual} in a method body whose operand is
     * {@code from}, changed to an {@code invokestatic} of {@code to} (which takes the
     * receiver as its first argument); the instructions keep their length, so no offset
     * moves. Returns how many.
     */
    static int retarget(byte[] codeAttribute, int from, int to) throws IOException {
        return retarget(codeAttribute, from, to, false);
    }

    /**
     * As above; {@code ownPrivate} also changes {@code invokespecial}, how a class of Java 8
     * calls a private method of its own.
     */
    static int retarget(byte[] codeAttribute, int from, int to, boolean ownPrivate)
            throws IOException {
        int length = ((codeAttribute[4] & 0xFF) << 24) | ((codeAttribute[5] & 0xFF) << 16)
                | ((codeAttribute[6] & 0xFF) << 8) | (codeAttribute[7] & 0xFF);
        int start = 8;
        int pc = 0;
        int changed = 0;
        while (pc < length) {
            int op = codeAttribute[start + pc] & 0xFF;
            if (op == 0xB8 || op == 0xB6 || (ownPrivate && op == 0xB7)) {
                int at = start + pc + 1;
                int index = ((codeAttribute[at] & 0xFF) << 8) | (codeAttribute[at + 1] & 0xFF);
                if (index == from) {
                    codeAttribute[start + pc] = (byte) 0xB8;
                    codeAttribute[at] = (byte) (to >> 8);
                    codeAttribute[at + 1] = (byte) to;
                    changed++;
                }
            }
            pc += instructionLength(codeAttribute, start, pc);
        }
        if (pc != length) {
            throw new IOException("unread code");
        }
        return changed;
    }

    private static int s32(byte[] b, int at) {
        return ((b[at] & 0xFF) << 24) | ((b[at + 1] & 0xFF) << 16) | ((b[at + 2] & 0xFF) << 8)
                | (b[at + 3] & 0xFF);
    }

    /** The length of the instruction at {@code pc} of the code starting at {@code start}. */
    static int instructionLength(byte[] b, int start, int pc) throws IOException {
        int op = b[start + pc] & 0xFF;
        switch (op) {
            case 0xAA: {
                int pad = 3 - (pc % 4);
                int at = start + pc + 1 + pad;
                int low = s32(b, at + 4);
                int high = s32(b, at + 8);
                long entries = (long) high - low + 1;
                if (entries < 0 || entries > 65_536) {
                    throw new IOException("tableswitch");
                }
                return 1 + pad + 12 + (int) entries * 4;
            }
            case 0xAB: {
                int pad = 3 - (pc % 4);
                int pairs = s32(b, start + pc + 1 + pad + 4);
                if (pairs < 0 || pairs > 65_536) {
                    throw new IOException("lookupswitch");
                }
                return 1 + pad + 8 + pairs * 8;
            }
            case 0xC4:
                return (b[start + pc + 1] & 0xFF) == 0x84 ? 6 : 4;
            default:
                break;
        }
        int length = LENGTHS[op];
        if (length == 0) {
            throw new IOException("opcode " + op);
        }
        return length;
    }

    /** Instruction lengths by opcode; 0 for none or the variable ones above. */
    private static final int[] LENGTHS = new int[256];

    static {
        for (int op = 0x00; op <= 0x0F; op++) {
            LENGTHS[op] = 1;
        }
        LENGTHS[0x10] = 2;
        LENGTHS[0x11] = 3;
        LENGTHS[0x12] = 2;
        LENGTHS[0x13] = 3;
        LENGTHS[0x14] = 3;
        for (int op = 0x15; op <= 0x19; op++) {
            LENGTHS[op] = 2;
        }
        for (int op = 0x1A; op <= 0x35; op++) {
            LENGTHS[op] = 1;
        }
        for (int op = 0x36; op <= 0x3A; op++) {
            LENGTHS[op] = 2;
        }
        for (int op = 0x3B; op <= 0x83; op++) {
            LENGTHS[op] = 1;
        }
        LENGTHS[0x84] = 3;
        for (int op = 0x85; op <= 0x98; op++) {
            LENGTHS[op] = 1;
        }
        for (int op = 0x99; op <= 0xA8; op++) {
            LENGTHS[op] = 3;
        }
        LENGTHS[0xA9] = 2;
        for (int op = 0xAC; op <= 0xB1; op++) {
            LENGTHS[op] = 1;
        }
        for (int op = 0xB2; op <= 0xB8; op++) {
            LENGTHS[op] = 3;
        }
        LENGTHS[0xB9] = 5;
        LENGTHS[0xBA] = 5;
        LENGTHS[0xBB] = 3;
        LENGTHS[0xBC] = 2;
        LENGTHS[0xBD] = 3;
        LENGTHS[0xBE] = 1;
        LENGTHS[0xBF] = 1;
        LENGTHS[0xC0] = 3;
        LENGTHS[0xC1] = 3;
        LENGTHS[0xC2] = 1;
        LENGTHS[0xC3] = 1;
        LENGTHS[0xC5] = 4;
        LENGTHS[0xC6] = 3;
        LENGTHS[0xC7] = 3;
        LENGTHS[0xC8] = 5;
        LENGTHS[0xC9] = 5;
    }
}
