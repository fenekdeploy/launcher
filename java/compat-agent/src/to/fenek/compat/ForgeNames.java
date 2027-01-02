package to.fenek.compat;

import java.io.ByteArrayOutputStream;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/**
 * Gives the game back what Forge added to its class of names and OptiFine takes away.
 *
 * <p>Forge for 1.20.1 adds the ways 1.21 makes a name ({@code ResourceLocation.parse} and its
 * like) to the game's own class. OptiFine puts its own copy of that class in, made from an
 * older Forge without them. Forge 47.4.27 and newer call {@code parse} themselves while they
 * load, so with OptiFine HD U I6, its last build for 1.20.1, every game ended at its start
 * with a {@code NoSuchMethodError}, without any other mod.
 *
 * <p>Only that class is touched, only with OptiFine in the game, only under Forge's names of
 * its members (1.17 to 1.20.1), and only the methods that are missing are added, as Forge
 * writes them: each calls one the class has. Nothing that is there changes. The launcher's
 * agent runs in every game, so a launcher that takes this jar from the update server needs no
 * option for it. It prints fixed words only.
 */
final class ForgeNames implements ClassFileTransformer {
    /** What a check reads in the game's output. */
    static final String TAKEN = "[launcher-compat] forge names: given back";

    static final String FAILED = "[launcher-compat] forge names not given back: ";

    static final String CLASS = "net/minecraft/resources/ResourceLocation";
    private static final String OPTIFINE = "optifine.OptiFineTransformer";
    private static final String SELF = "L" + CLASS + ";";
    private static final String OF_ONE = "(Ljava/lang/String;)";
    private static final String OF_TWO = "(Ljava/lang/String;Ljava/lang/String;)";
    private static final String SPLIT = "(Ljava/lang/String;C)";
    /** {@code ResourceLocation.of}, by Forge's name of it. */
    private static final String SPLIT_NAME = "m_135822_";

    private final Instrumentation inst;

    private ForgeNames(Instrumentation inst) {
        this.inst = inst;
    }

    static void install(Instrumentation inst) {
        inst.addTransformer(new ForgeNames(inst));
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (redefined != null || bytes == null || !CLASS.equals(name) || !withOptiFine()) {
            return null;
        }
        try {
            byte[] out = whole(bytes);
            if (out != null) {
                System.out.println(TAKEN);
            }
            return out;
        } catch (IOException | RuntimeException e) {
            System.out.println(FAILED + "unread class");
            return null;
        }
    }

    private boolean withOptiFine() {
        for (Class<?> c : inst.getAllLoadedClasses()) {
            if (OPTIFINE.equals(c.getName())) {
                return true;
            }
        }
        return false;
    }

    /** The class with the methods it lacks, or {@code null} when it lacks none or is another. */
    static byte[] whole(byte[] bytes) throws IOException {
        ClassFile c = new ClassFile(bytes);
        if (c.method("<init>", OF_ONE + "V") == null
                || c.method("<init>", OF_TWO + "V") == null
                || c.method(SPLIT_NAME, SPLIT + SELF) == null) {
            return null;
        }
        boolean changed = made(c, "parse", OF_ONE, false);
        changed |= made(c, "fromNamespaceAndPath", OF_TWO, false);
        changed |= made(c, "withDefaultNamespace", OF_ONE, true);
        if (c.method("bySeparator", SPLIT + SELF) == null) {
            ByteArrayOutputStream code = new ByteArrayOutputStream();
            code.write(0x2A); // aload_0
            code.write(0x1B); // iload_1
            op(code, 0xB8, c.addMethodRef(c.thisClass, SPLIT_NAME, SPLIT + SELF, false));
            code.write(0xB0); // areturn
            add(c, "bySeparator", SPLIT + SELF, 2, 2, code);
            changed = true;
        }
        return changed ? c.bytes() : null;
    }

    /**
     * Adds {@code static name(arguments)} that makes a name with the constructor of the same
     * arguments, or of the game's own namespace and the argument.
     */
    private static boolean made(ClassFile c, String name, String arguments, boolean games)
            throws IOException {
        if (c.method(name, arguments + SELF) != null) {
            return false;
        }
        boolean two = games || OF_TWO.equals(arguments);
        ByteArrayOutputStream code = new ByteArrayOutputStream();
        op(code, 0xBB, c.thisClass); // new
        code.write(0x59); // dup
        if (games) {
            op(code, 0x13, c.addString("minecraft")); // ldc_w
        }
        code.write(0x2A); // aload_0
        if (two && !games) {
            code.write(0x2B); // aload_1
        }
        op(code, 0xB7, c.addMethodRef(c.thisClass, "<init>", (two ? OF_TWO : OF_ONE) + "V", false));
        code.write(0xB0); // areturn
        add(c, name, arguments + SELF, two ? 4 : 3, two && !games ? 2 : 1, code);
        return true;
    }

    private static void add(
            ClassFile c, String name, String descriptor, int stack, int locals, ByteArrayOutputStream code)
            throws IOException {
        ClassFile.Method m = new ClassFile.Method();
        m.access = ClassFile.ACC_PUBLIC | ClassFile.ACC_STATIC;
        m.name = c.addUtf8(name);
        m.descriptor = c.addUtf8(descriptor);
        m.attributeNames.add(new int[] {c.addUtf8("Code")});
        m.attributes.add(ClassFile.codeAttribute(stack, locals, code.toByteArray()));
        c.methods.add(m);
    }

    private static void op(ByteArrayOutputStream code, int op, int index) {
        code.write(op);
        code.write(index >> 8);
        code.write(index);
    }
}
