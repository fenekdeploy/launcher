package to.fenek.compat;

import java.io.ByteArrayOutputStream;
import java.io.IOException;

/**
 * The calls of a class that load native code or start programs, sent through methods
 * added to the class itself.
 *
 * <p>A library loads for the class that calls {@code System.load}, so each loading call
 * goes to a bridge in the same class: the bridge asks {@link LabyModGuard} (found
 * through the system class loader, which every loader can reach), then makes the same
 * call, from the class. Starting a program has no such tie: its bridge only refuses,
 * with JDK classes alone. Each call is the same length as before, so no offset moves.
 */
final class Bridges {
    private static final String GUARD = "to.fenek.compat.LabyModGuard";
    private static final String STRING = "(Ljava/lang/String;)V";

    /** A call the bridges take: owner, name, descriptor, how the guard is asked. */
    private static final String[][] LOADS = {
        {"java/lang/System", "load", STRING, "checkNative"},
        {"java/lang/System", "loadLibrary", STRING, "checkLibrary"},
        {"java/lang/Runtime", "load", STRING, "checkNative"},
        {"java/lang/Runtime", "loadLibrary", STRING, "checkLibrary"},
    };

    /** Calls that start a program or hand a file or link to the system: always refused. */
    private static final String[][] STARTS = {
        {"java/lang/ProcessBuilder", "start", "()Ljava/lang/Process;"},
        {"java/lang/ProcessBuilder", "startPipeline", "(Ljava/util/List;)Ljava/util/List;", "static"},
        {"java/awt/Desktop", "open", "(Ljava/io/File;)V"},
        {"java/awt/Desktop", "edit", "(Ljava/io/File;)V"},
        {"java/awt/Desktop", "print", "(Ljava/io/File;)V"},
        {"java/awt/Desktop", "browse", "(Ljava/net/URI;)V"},
        {"java/awt/Desktop", "browseFileDirectory", "(Ljava/io/File;)V"},
        {"java/awt/Desktop", "mail", "()V"},
        {"java/awt/Desktop", "mail", "(Ljava/net/URI;)V"},
        {"java/lang/Runtime", "exec", "(Ljava/lang/String;)Ljava/lang/Process;"},
        {"java/lang/Runtime", "exec", "([Ljava/lang/String;)Ljava/lang/Process;"},
        {"java/lang/Runtime", "exec", "(Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/Process;"},
        {"java/lang/Runtime", "exec", "([Ljava/lang/String;[Ljava/lang/String;)Ljava/lang/Process;"},
        {"java/lang/Runtime", "exec",
            "(Ljava/lang/String;[Ljava/lang/String;Ljava/io/File;)Ljava/lang/Process;"},
        {"java/lang/Runtime", "exec",
            "([Ljava/lang/String;[Ljava/lang/String;Ljava/io/File;)Ljava/lang/Process;"},
    };

    /** What the game's output says when a program was not started. */
    static final String NO_PROGRAM = LabyModGuard.REFUSED + "program";

    private Bridges() {}

    /** Loads this class before the first transform needs it. */
    static void ready() {}

    /**
     * The class with its calls bridged, or {@code null} when it makes none of them. Its
     * program starts are refused only when {@code starts}: for LabyMod's own code, not the
     * game's (which opens links and folders that way).
     */
    static byte[] apply(byte[] bytes, boolean starts) throws IOException {
        ClassFile c = new ClassFile(bytes);
        if (c.major < 49) {
            return null;
        }
        boolean onInterface = c.isInterface();
        if (onInterface && c.major < 52) {
            return null;
        }
        int bridgesMade = 0;
        for (int i = 0; i < LOADS.length; i++) {
            String[] call = LOADS[i];
            int ref = c.findMethodRef(call[0], call[1], call[2]);
            if (ref < 0) {
                continue;
            }
            boolean onRuntime = call[0].equals("java/lang/Runtime");
            String descriptor = onRuntime ? "(Ljava/lang/Runtime;Ljava/lang/String;)V" : STRING;
            String name = "launcher$" + i;
            int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
            if (retargetAll(c, ref, bridge) == 0) {
                continue;
            }
            int original = c.addMethodRef(c.addClass(call[0]), call[1], call[2], false);
            ByteArrayOutputStream code = new ByteArrayOutputStream();
            ask(c, code, call[3], onRuntime ? 1 : 0);
            if (onRuntime) {
                code.write(0x2A);
                code.write(0x2B);
                op(code, 0xB6, original);
            } else {
                code.write(0x2A);
                op(code, 0xB8, original);
            }
            code.write(0xB1);
            add(c, name, descriptor, onInterface, ClassFile.codeAttribute(6, onRuntime ? 2 : 1,
                    code.toByteArray()));
            bridgesMade++;
        }
        for (int i = 0; starts && i < STARTS.length; i++) {
            String[] call = STARTS[i];
            int ref = c.findMethodRef(call[0], call[1], call[2]);
            if (ref < 0) {
                continue;
            }
            String descriptor = call.length > 3 ? call[2] : "(L" + call[0] + ";" + call[2].substring(1);
            String name = "launcher$start" + i;
            int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
            if (retargetAll(c, ref, bridge) == 0) {
                continue;
            }
            ByteArrayOutputStream code = new ByteArrayOutputStream();
            int out = c.addFieldRef(c.addClass("java/lang/System"), "out", "Ljava/io/PrintStream;");
            op(code, 0xB2, out);
            op(code, 0x13, c.addString(NO_PROGRAM));
            op(code, 0xB6, c.addMethodRef(c.addClass("java/io/PrintStream"), "println", STRING, false));
            int error = c.addClass("java/io/IOException");
            op(code, 0xBB, error);
            code.write(0x59);
            op(code, 0x13, c.addString("not started by the launcher"));
            op(code, 0xB7, c.addMethodRef(error, "<init>", STRING, false));
            code.write(0xBF);
            add(c, name, descriptor, onInterface, ClassFile.codeAttribute(4,
                    ClassFile.argumentSlots(descriptor, true), code.toByteArray()));
            bridgesMade++;
        }
        bridgesMade += bridgeJna(c, onInterface);
        return bridgesMade == 0 ? null : c.bytes();
    }

    /**
     * JNA's own ways of opening a library: by a plain system name, or a pinned file. Adding
     * a folder to a library's search is one too: a folder is no pinned file, so it is refused
     * (LabyMod's media player would otherwise load the LibVLC it downloads itself).
     */
    private static final String[][] JNA = {
        {"com/sun/jna/Native", "load"},
        {"com/sun/jna/Native", "loadLibrary"},
        {"com/sun/jna/Native", "register"},
        {"com/sun/jna/NativeLibrary", "getInstance"},
        {"com/sun/jna/NativeLibrary", "addSearchPath"},
    };

    private static int bridgeJna(ClassFile c, boolean onInterface) throws IOException {
        int made = 0;
        for (String[] call : JNA) {
            for (int[] found : c.methodRefs(call[0], call[1])) {
                String descriptor = c.utf8(found[1]);
                if (descriptor == null || !descriptor.contains("Ljava/lang/String;")) {
                    continue;
                }
                String name = "launcher$jna" + found[0];
                int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
                if (retargetStatic(c, found[0], bridge) == 0) {
                    continue;
                }
                int original = c.addMethodRef(c.addClass(call[0]), call[1], descriptor, false);
                ByteArrayOutputStream code = new ByteArrayOutputStream();
                java.util.List<int[]> args = ClassFile.arguments(descriptor);
                for (int[] arg : args) {
                    if (arg[1] == 'S') {
                        ask(c, code, "checkJna", arg[0]);
                    }
                }
                int slots = 0;
                for (int[] arg : args) {
                    code.write(ClassFile.loadOp(arg[1]));
                    code.write(arg[0]);
                    slots += arg[1] == 'J' || arg[1] == 'D' ? 2 : 1;
                }
                op(code, 0xB8, original);
                code.write(ClassFile.returnOp(descriptor));
                add(c, name, descriptor, onInterface, ClassFile.codeAttribute(Math.max(6, slots) + 2,
                        Math.max(1, ClassFile.argumentSlots(descriptor, true)), code.toByteArray()));
                made++;
            }
        }
        return made;
    }

    /** Only {@code invokestatic} calls: JNA's are static, so a mismatch means not ours. */
    private static int retargetStatic(ClassFile c, int from, int to) throws IOException {
        return retargetAll(c, from, to);
    }

    private static int retargetAll(ClassFile c, int from, int to) throws IOException {
        int changed = 0;
        for (ClassFile.Method m : c.methods) {
            int at = c.codeOf(m);
            if (at >= 0) {
                changed += ClassFile.retarget(m.attributes.get(at), from, to);
            }
        }
        return changed;
    }

    /** {@code LabyModGuard.<check>(argument)} through reflection; it throws when refused. */
    private static void ask(ClassFile c, ByteArrayOutputStream code, String check, int argument)
            throws IOException {
        int loaderClass = c.addClass("java/lang/ClassLoader");
        op(code, 0xB8, c.addMethodRef(loaderClass, "getSystemClassLoader",
                "()Ljava/lang/ClassLoader;", false));
        op(code, 0x13, c.addString(GUARD));
        op(code, 0xB6, c.addMethodRef(loaderClass, "loadClass",
                "(Ljava/lang/String;)Ljava/lang/Class;", false));
        op(code, 0x13, c.addString(check));
        code.write(0x04);
        int classClass = c.addClass("java/lang/Class");
        op(code, 0xBD, classClass);
        code.write(0x59);
        code.write(0x03);
        op(code, 0x13, c.addClass("java/lang/String"));
        code.write(0x53);
        op(code, 0xB6, c.addMethodRef(classClass, "getMethod",
                "(Ljava/lang/String;[Ljava/lang/Class;)Ljava/lang/reflect/Method;", false));
        code.write(0x01);
        code.write(0x04);
        op(code, 0xBD, c.addClass("java/lang/Object"));
        code.write(0x59);
        code.write(0x03);
        code.write(0x19);
        code.write(argument);
        code.write(0x53);
        op(code, 0xB6, c.addMethodRef(c.addClass("java/lang/reflect/Method"), "invoke",
                "(Ljava/lang/Object;[Ljava/lang/Object;)Ljava/lang/Object;", false));
        code.write(0x57);
    }

    private static void add(ClassFile c, String name, String descriptor, boolean onInterface,
            byte[] body) throws IOException {
        ClassFile.Method added = new ClassFile.Method();
        added.access = ClassFile.ACC_STATIC | ClassFile.ACC_SYNTHETIC
                | (onInterface && c.major < 53 ? ClassFile.ACC_PUBLIC : ClassFile.ACC_PRIVATE);
        added.name = c.addUtf8(name);
        added.descriptor = c.addUtf8(descriptor);
        added.attributeNames.add(new int[] {c.addUtf8("Code")});
        added.attributes.add(body);
        c.methods.add(added);
    }

    private static void op(ByteArrayOutputStream code, int op, int index) {
        code.write(op);
        code.write(index >> 8);
        code.write(index);
    }
}
