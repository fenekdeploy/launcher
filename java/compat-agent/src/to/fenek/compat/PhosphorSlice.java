package to.fenek.compat;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/**
 * Lets Phosphor for 1.12.2 start beside a mod that brings a newer Mixin.
 *
 * <p>Phosphor changes local variables of the game's chunk with {@code @ModifyVariable} and
 * names a {@code slice} of the method to look in. The Mixin it brings (0.7) never used the
 * slice and counted places over the whole method, and Phosphor's numbers fit that count.
 * Mixin 0.8 uses the slice, finds nothing at those numbers and ends the game: "Critical
 * injection failure: Variable modifier method setBlockStateInjectGenerateSkylightMapVanilla
 * ... (0/1) succeeded". Which Mixin a game has depends on its other mods.
 *
 * <p>So the slice is left out of that one class of Phosphor, and both versions count alike.
 * Mixin reads a mod's class as bytes from the game's own class loader, which the JVM never
 * shows to an agent: the loader's method that gives those bytes passes them through {@link
 * #mended}. It prints fixed words only.
 */
public final class PhosphorSlice implements ClassFileTransformer {
    /** What a check reads in the game's output. */
    static final String TAKEN = "[launcher-compat] phosphor: fits the newer mixin";

    static final String FAILED = "[launcher-compat] phosphor left as it is: ";

    static final String LOADER = "net/minecraft/launchwrapper/LaunchClassLoader";
    static final String MIXIN =
            "me.jellysquid.mods.phosphor.mixins.lighting.common.MixinChunk$Vanilla";
    private static final String ANNOTATION =
            "Lorg/spongepowered/asm/mixin/injection/ModifyVariable;";
    private static final String GIVES = "getClassBytes";
    private static final String GIVES_TYPE = "(Ljava/lang/String;)[B";
    private static final String OWN = "launcher$getClassBytes";

    private PhosphorSlice() {}

    static void install(Instrumentation inst) {
        inst.addTransformer(new PhosphorSlice());
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (redefined != null || bytes == null || !LOADER.equals(name)) {
            return null;
        }
        try {
            return hooked(bytes);
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread class");
            return null;
        }
    }

    /** The class loader whose {@code getClassBytes} passes what it found through this class. */
    static byte[] hooked(byte[] bytes) throws IOException {
        ClassFile c = new ClassFile(bytes);
        ClassFile.Method own = c.method(GIVES, GIVES_TYPE);
        if (own == null || (own.access & (ClassFile.ACC_STATIC | ClassFile.ACC_PRIVATE)) != 0) {
            return null;
        }
        own.name = c.addUtf8(OWN);
        ByteArrayOutputStream code = new ByteArrayOutputStream();
        code.write(0x2A); // aload_0
        code.write(0x2B); // aload_1
        op(code, 0xB6, c.addMethodRef(c.thisClass, OWN, GIVES_TYPE, false)); // invokevirtual
        code.write(0x2B); // aload_1
        int here = c.addClass("to/fenek/compat/PhosphorSlice");
        op(code, 0xB8, c.addMethodRef(here, "mended", "([BLjava/lang/String;)[B", false));
        code.write(0xB0); // areturn
        ClassFile.Method m = new ClassFile.Method();
        m.access = ClassFile.ACC_PUBLIC;
        m.name = c.addUtf8(GIVES);
        m.descriptor = own.descriptor;
        m.attributeNames.add(new int[] {c.addUtf8("Code")});
        m.attributes.add(ClassFile.codeAttribute(2, 2, code.toByteArray()));
        c.methods.add(m);
        return c.bytes();
    }

    /** What the class loader gives for this class: the bytes themselves but for Phosphor's. */
    public static byte[] mended(byte[] bytes, String name) {
        if (bytes == null || !MIXIN.equals(name)) {
            return bytes;
        }
        try {
            byte[] out = withoutSlices(bytes);
            if (out == null) {
                return bytes;
            }
            System.out.println(TAKEN);
            return out;
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread mixin");
            return bytes;
        }
    }

    /** The class with no {@code slice} in its variable changes, {@code null} when it has none. */
    static byte[] withoutSlices(byte[] bytes) throws IOException {
        ClassFile c = new ClassFile(bytes);
        boolean changed = false;
        for (ClassFile.Method m : c.methods) {
            for (int a = 0; a < m.attributes.size(); a++) {
                if ("RuntimeVisibleAnnotations".equals(c.utf8(m.attributeNames.get(a)[0]))) {
                    byte[] out = new Annotations(c, m.attributes.get(a)).withoutSlices();
                    if (out != null) {
                        m.attributes.set(a, out);
                        changed = true;
                    }
                }
            }
        }
        return changed ? c.bytes() : null;
    }

    private static void op(ByteArrayOutputStream code, int op, int index) {
        code.write(op);
        code.write(index >> 8);
        code.write(index);
    }

    /** A method's annotations; a length past their end is an exception of the array. */
    private static final class Annotations {
        /** A class nests three deep here; junk must not run the stack out. */
        private static final int MAX_DEPTH = 16;

        private final ClassFile c;
        private final byte[] data;
        private int at;

        Annotations(ClassFile c, byte[] data) {
            this.c = c;
            this.data = data;
        }

        byte[] withoutSlices() throws IOException {
            ByteArrayOutputStream buffer = new ByteArrayOutputStream();
            DataOutputStream out = new DataOutputStream(buffer);
            boolean changed = false;
            int count = u2();
            out.writeShort(count);
            for (int i = 0; i < count; i++) {
                int type = u2();
                boolean ours = ANNOTATION.equals(c.utf8(type));
                int pairs = u2();
                int kept = 0;
                ByteArrayOutputStream values = new ByteArrayOutputStream();
                for (int p = 0; p < pairs; p++) {
                    int from = at;
                    boolean slice = "slice".equals(c.utf8(u2())) && ours;
                    skipValue(0);
                    if (slice) {
                        changed = true;
                    } else {
                        values.write(data, from, at - from);
                        kept++;
                    }
                }
                out.writeShort(type);
                out.writeShort(kept);
                values.writeTo(out);
            }
            if (at != data.length) {
                throw new IOException("bytes after the annotations");
            }
            return changed ? buffer.toByteArray() : null;
        }

        private int u2() {
            int value = ((data[at] & 0xFF) << 8) | (data[at + 1] & 0xFF);
            at += 2;
            return value;
        }

        private void skipValue(int depth) throws IOException {
            if (depth > MAX_DEPTH) {
                throw new IOException("annotations too deep");
            }
            int tag = data[at++];
            if (tag == 'e') {
                at += 4;
            } else if (tag == '@') {
                at += 2;
                int pairs = u2();
                for (int p = 0; p < pairs; p++) {
                    at += 2;
                    skipValue(depth + 1);
                }
            } else if (tag == '[') {
                int values = u2();
                for (int v = 0; v < values; v++) {
                    skipValue(depth + 1);
                }
            } else {
                at += 2;
            }
        }
    }
}
