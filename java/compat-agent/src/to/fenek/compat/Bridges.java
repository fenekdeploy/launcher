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

    /**
     * Calls that open a native library, or reach any native function, without
     * {@code System.load} (Java 22 and later): always refused.
     */
    private static final String[][] FOREIGN = {
        {"java/lang/foreign/SymbolLookup", "libraryLookup"},
        {"java/lang/foreign/Linker", "nativeLinker"},
    };

    /**
     * Classes with guarded static methods that another class could extend. A call may name
     * the subclass, and the JVM still finds the inherited method, so none may be extended.
     */
    private static final String[] NOT_EXTENDED = {
        "com/sun/jna/Native", "com/sun/jna/NativeLibrary",
    };

    /** What the game's output says when a program was not started. */
    static final String NO_PROGRAM = LabyModGuard.REFUSED + "program";

    /** What it says when a call of {@link #FOREIGN} was refused, before the class. */
    static final String NO_FOREIGN = LabyModGuard.REFUSED + "native by address, ";

    private Bridges() {}

    /** Loads this class before the first transform needs it. */
    static void ready() {}

    /**
     * The class with its calls bridged, or {@code null} when it makes none of them. Its
     * program starts are refused only when {@code starts}: for LabyMod's own code, not the
     * game's (which opens links and folders that way); its native functions by address only
     * when {@code foreign}, which LWJGL's own classes are spared.
     */
    static byte[] apply(byte[] bytes, boolean starts, boolean foreign) throws IOException {
        ClassFile c = new ClassFile(bytes);
        String parent = c.superName();
        if (!c.className(c.thisClass).startsWith(OWN) && c.refersInto(OWN)) {
            throw new IOException("a class that names the launcher's agent");
        }
        for (String type : NOT_EXTENDED) {
            if (type.equals(parent)) {
                throw new IOException("a class that extends a guarded one");
            }
        }
        boolean onInterface = c.isInterface();
        // An interface older than Java 8 cannot hold the bridges' static methods: one that
        // makes a call the bridges take does not load at all, instead of loading unchecked.
        if (onInterface && c.major < 52) {
            if (guarded(c, starts, foreign)) {
                throw new IOException("an old interface with a guarded call");
            }
            return null;
        }
        int bridgesMade = 0;
        for (int i = 0; i < LOADS.length; i++) {
            String[] call = LOADS[i];
            java.util.List<Integer> refs = c.findMethodRefs(call[0], call[1], call[2]);
            if (refs.isEmpty()) {
                continue;
            }
            boolean onRuntime = call[0].equals("java/lang/Runtime");
            String descriptor = onRuntime ? "(Ljava/lang/Runtime;Ljava/lang/String;)V" : STRING;
            String name = "launcher$" + i;
            int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
            if (retargetEvery(c, refs, bridge) == 0) {
                continue;
            }
            int original = c.addMethodRef(c.addClass(call[0]), call[1], call[2], false);
            ByteArrayOutputStream code = new ByteArrayOutputStream();
            ask(c, code, call[3], onRuntime ? 1 : 0, "java/lang/String");
            if (onRuntime) {
                code.write(0x2A);
                code.write(0x2B);
                op(code, 0xB6, original);
            } else {
                code.write(0x2A);
                op(code, 0xB8, original);
            }
            code.write(0xB1);
            add(c, name, descriptor, onInterface, asking(c, 6, onRuntime ? 2 : 1, code));
            bridgesMade++;
        }
        for (int i = 0; starts && i < STARTS.length; i++) {
            String[] call = STARTS[i];
            java.util.List<Integer> refs = c.findMethodRefs(call[0], call[1], call[2]);
            if (refs.isEmpty()) {
                continue;
            }
            String descriptor = call.length > 3 ? call[2] : "(L" + call[0] + ";" + call[2].substring(1);
            String name = "launcher$start" + i;
            int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
            if (retargetEvery(c, refs, bridge) == 0) {
                continue;
            }
            refuse(c, name, descriptor, onInterface, NO_PROGRAM, "java/io/IOException",
                    "not started by the launcher");
            bridgesMade++;
        }
        bridgesMade += bridgeJna(c, onInterface);
        bridgesMade += bridgeUnpacked(c, onInterface);
        bridgesMade += bridgeHidden(c, onInterface);
        if (foreign) {
            bridgesMade += bridgeForeign(c, onInterface);
        }
        return bridgesMade == 0 ? null : c.bytes();
    }

    /** Whether the class makes a call the bridges take. */
    private static boolean guarded(ClassFile c, boolean starts, boolean foreign) {
        for (String[] call : LOADS) {
            if (!c.findMethodRefs(call[0], call[1], call[2]).isEmpty()) {
                return true;
            }
        }
        for (int i = 0; starts && i < STARTS.length; i++) {
            if (!c.findMethodRefs(STARTS[i][0], STARTS[i][1], STARTS[i][2]).isEmpty()) {
                return true;
            }
        }
        for (String[] call : JNA) {
            if (!c.methodRefs(call[0], call[1]).isEmpty()) {
                return true;
            }
        }
        for (String[] call : HIDDEN) {
            if (!c.findMethodRefs(LOOKUP, call[0], call[1]).isEmpty()) {
                return true;
            }
        }
        for (String[] call : FOREIGN) {
            if (foreign && !c.methodRefs(call[0], call[1]).isEmpty()) {
                return true;
            }
        }
        return false;
    }

    /** Adds a bridge that says a fixed word in the game's output and throws. */
    private static void refuse(ClassFile c, String name, String descriptor, boolean onInterface,
            String said, String error, String message) throws IOException {
        ByteArrayOutputStream code = new ByteArrayOutputStream();
        int out = c.addFieldRef(c.addClass("java/lang/System"), "out", "Ljava/io/PrintStream;");
        op(code, 0xB2, out);
        op(code, 0x13, c.addString(said));
        op(code, 0xB6, c.addMethodRef(c.addClass("java/io/PrintStream"), "println", STRING, false));
        int type = c.addClass(error);
        op(code, 0xBB, type);
        code.write(0x59);
        op(code, 0x13, c.addString(message));
        op(code, 0xB7, c.addMethodRef(type, "<init>", STRING, false));
        code.write(0xBF);
        add(c, name, descriptor, onInterface, ClassFile.codeAttribute(4,
                ClassFile.argumentSlots(descriptor, true), code.toByteArray()));
    }

    private static int bridgeForeign(ClassFile c, boolean onInterface) throws IOException {
        int made = 0;
        for (String[] call : FOREIGN) {
            for (int[] found : c.methodRefs(call[0], call[1])) {
                String descriptor = c.utf8(found[1]);
                String name = "launcher$foreign" + found[0];
                int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
                if (retargetStatic(c, found[0], bridge) == 0) {
                    continue;
                }
                refuse(c, name, descriptor, onInterface, NO_FOREIGN + Agent.safe(c.className(c.thisClass).replace("/", ".")),
                        "java/lang/UnsupportedOperationException", "not allowed by the launcher");
                made++;
            }
        }
        return made;
    }

    private static final String LOOKUP = "java/lang/invoke/MethodHandles$Lookup";

    /**
     * A hidden class is defined from bytes without a name, so no transform sees it: its
     * bytes are checked before it is made, and one that makes a call the bridges take (a
     * library load, a program start, JNA, another hidden class) is refused.
     */
    private static final String[][] HIDDEN = {
        {"defineHiddenClass",
            "([BZ[Ljava/lang/invoke/MethodHandles$Lookup$ClassOption;)"
                    + "Ljava/lang/invoke/MethodHandles$Lookup;"},
        {"defineHiddenClassWithClassData",
            "([BLjava/lang/Object;Z[Ljava/lang/invoke/MethodHandles$Lookup$ClassOption;)"
                    + "Ljava/lang/invoke/MethodHandles$Lookup;"},
    };

    private static int bridgeHidden(ClassFile c, boolean onInterface) throws IOException {
        int made = 0;
        for (int i = 0; i < HIDDEN.length; i++) {
            java.util.List<Integer> refs = c.findMethodRefs(LOOKUP, HIDDEN[i][0], HIDDEN[i][1]);
            if (refs.isEmpty()) {
                continue;
            }
            String descriptor = "(L" + LOOKUP + ";" + HIDDEN[i][1].substring(1);
            String name = "launcher$hidden" + i;
            int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
            if (retargetEvery(c, refs, bridge) == 0) {
                continue;
            }
            int original = c.addMethodRef(c.addClass(LOOKUP), HIDDEN[i][0], HIDDEN[i][1], false);
            ByteArrayOutputStream code = new ByteArrayOutputStream();
            ask(c, code, "checkHidden", 1, "[B");
            // The class is made from the copy the guard checked, never from the caller's
            // array, which another thread could change after the check.
            op(code, 0xC0, c.addClass("[B"));
            code.write(0x4C);
            for (int[] arg : ClassFile.arguments(descriptor)) {
                code.write(ClassFile.loadOp(arg[1]));
                code.write(arg[0]);
            }
            op(code, 0xB6, original);
            code.write(0xB0);
            add(c, name, descriptor, onInterface, asking(c, 6,
                    ClassFile.argumentSlots(descriptor, true), code));
            made++;
        }
        return made;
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
                // A folder added to JNA's search is refused whatever it is called: a plain
                // name is a folder under the working one.
                String check = call[1].equals("addSearchPath") ? "checkJnaFolder" : "checkJna";
                for (int[] arg : args) {
                    if (arg[1] == 'S') {
                        ask(c, code, check, arg[0], "java/lang/String");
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
                add(c, name, descriptor, onInterface, asking(c, Math.max(6, slots) + 2,
                        Math.max(1, ClassFile.argumentSlots(descriptor, true)), code));
                made++;
            }
        }
        return made;
    }

    private static final String JNA_LIBRARY = "com/sun/jna/NativeLibrary";

    /**
     * JNA unpacks a library it finds nowhere else from the class path and opens it itself,
     * past every call above. In the class that does it the unpacked file is checked before
     * it is opened. JNA's own library, which {@code Native} unpacks for itself, goes through
     * {@code System.load} and is checked there.
     */
    private static int bridgeUnpacked(ClassFile c, boolean onInterface) throws IOException {
        if (!JNA_LIBRARY.equals(c.className(c.thisClass))) {
            return 0;
        }
        String owner = "com/sun/jna/Native";
        String unpack = "extractFromResourcePath";
        int made = 0;
        for (int[] found : c.methodRefs(owner, unpack)) {
            String descriptor = c.utf8(found[1]);
            if (descriptor == null || !descriptor.endsWith(")Ljava/io/File;")) {
                continue;
            }
            String name = "launcher$unpacked" + found[0];
            int bridge = c.addMethodRef(c.thisClass, name, descriptor, onInterface);
            if (retargetStatic(c, found[0], bridge) == 0) {
                continue;
            }
            int original = c.addMethodRef(c.addClass(owner), unpack, descriptor, false);
            ByteArrayOutputStream code = new ByteArrayOutputStream();
            for (int[] arg : ClassFile.arguments(descriptor)) {
                code.write(ClassFile.loadOp(arg[1]));
                code.write(arg[0]);
            }
            op(code, 0xB8, original);
            int file = ClassFile.argumentSlots(descriptor, true);
            code.write(0x3A);
            code.write(file);
            ask(c, code, "checkUnpacked", file, "java/io/File");
            code.write(0x19);
            code.write(file);
            code.write(0xB0);
            add(c, name, descriptor, onInterface, asking(c, Math.max(6, file), file + 1, code));
            made++;
        }
        return made;
    }

    /** Only {@code invokestatic} calls: these are static, so a mismatch means not ours. */
    private static int retargetStatic(ClassFile c, int from, int to) throws IOException {
        return retargetAll(c, from, to) + c.retargetHandles(from, to);
    }

    /**
     * Every call site of a guarded method, through each of its references: calls in code and
     * method handle constants (a method reference such as {@code System::load}).
     */
    private static int retargetEvery(ClassFile c, java.util.List<Integer> refs, int to)
            throws IOException {
        int changed = 0;
        for (int ref : refs) {
            changed += retargetAll(c, ref, to) + c.retargetHandles(ref, to);
        }
        return changed;
    }

    /**
     * Ways to reach a method or a field by name at run time. Pinned code is read before it is
     * pinned; a hidden class's bytes are not, so a hidden class may use none of them.
     */
    private static final String[][] REFLECTIVE = {
        {"java/lang/reflect/Method", "invoke"},
        {LOOKUP, "findStatic"},
        {LOOKUP, "findVirtual"},
        {LOOKUP, "findSpecial"},
        {LOOKUP, "findConstructor"},
        {LOOKUP, "unreflect"},
        {LOOKUP, "unreflectSpecial"},
        {LOOKUP, "bind"},
        {LOOKUP, "unreflectConstructor"},
        // A field by name: the guard's own could be emptied through one.
        {LOOKUP, "findGetter"},
        {LOOKUP, "findSetter"},
        {LOOKUP, "findStaticGetter"},
        {LOOKUP, "findStaticSetter"},
        {LOOKUP, "findVarHandle"},
        {LOOKUP, "findStaticVarHandle"},
        {LOOKUP, "unreflectGetter"},
        {LOOKUP, "unreflectSetter"},
        {LOOKUP, "unreflectVarHandle"},
        {"java/lang/invoke/MethodHandles", "privateLookupIn"},
        {"java/lang/invoke/ConstantBootstraps", "fieldVarHandle"},
        {"java/lang/invoke/ConstantBootstraps", "staticFieldVarHandle"},
        {"java/lang/invoke/ConstantBootstraps", "getStaticFinal"},
        {"java/lang/Class", "newInstance"},
        {"java/lang/reflect/Constructor", "newInstance"},
        {"java/beans/Statement", "<init>"},
        {"java/beans/Expression", "<init>"},
        {"java/beans/Beans", "instantiate"},
        // A platform MBean's operation by name: DiagnosticCommand loads a native agent.
        {"javax/management/MBeanServer", "invoke"},
        {"javax/management/MBeanServer", "setAttribute"},
        {"javax/management/MBeanServer", "setAttributes"},
        {"javax/management/MBeanServerConnection", "invoke"},
        {"javax/management/MBeanServerConnection", "setAttribute"},
        {"javax/management/MBeanServerConnection", "setAttributes"},
        {"javax/management/MBeanServer", "createMBean"},
        {"javax/management/MBeanServer", "instantiate"},
        {"javax/management/MBeanServerConnection", "createMBean"},
        {"javax/management/JMX", "newMBeanProxy"},
        {"javax/management/JMX", "newMXBeanProxy"},
        {"java/lang/management/ManagementFactory", "newPlatformMXBeanProxy"},
    };

    /**
     * Classes every use of which reaches members past the checks: a handler that calls the
     * method a text names, XML that calls any method or constructor, a field by name, the
     * access checks turned off, and memory written directly.
     */
    private static final String[] BY_NAME = {
        "java/beans/EventHandler",
        "java/beans/XMLDecoder",
        "javax/management/MBeanServerInvocationHandler",
        "java/lang/reflect/Field",
        "java/lang/reflect/AccessibleObject",
        "java/util/concurrent/atomic/AtomicReferenceFieldUpdater",
        "java/util/concurrent/atomic/AtomicIntegerFieldUpdater",
        "java/util/concurrent/atomic/AtomicLongFieldUpdater",
        "sun/misc/Unsafe",
        "jdk/internal/misc/Unsafe",
        "sun/reflect/ReflectionFactory",
    };

    /** The launcher's own agent, which no other class names: the bridges find it by reflection. */
    private static final String OWN = "to/fenek/compat/";

    /**
     * Ways to make a class from bytes, by the method's name whatever its owner: the JDK's
     * ({@code Lookup.defineClass}, {@code ClassLoader.defineClass}, {@code Unsafe}), a class
     * loader's own, or a loader's method that wraps one (LabyMod's {@code defineClassObject}).
     * A class made that way from a hidden class's bytes would be named, and taken for code
     * of the jar the lookup or loader belongs to.
     */
    private static final String[] DEFINES = {
        "defineClass", "defineAnonymousClass", "defineHiddenClass", "redefineClasses",
        "retransformClasses",
    };

    /** Whether the class reaches a member by name at run time, or makes a class from bytes. */
    static boolean reflective(ClassFile c) {
        if (c.refersToMethodNamed(DEFINES) || c.refersInto(OWN)) {
            return true;
        }
        for (String owner : BY_NAME) {
            if (c.refersTo(owner)) {
                return true;
            }
        }
        // A call may name a subclass of the method's own class, so no such class is extended.
        String parent = c.superName();
        for (String[] call : REFLECTIVE) {
            if (call[0].equals(parent) || !c.methodRefs(call[0], call[1]).isEmpty()) {
                return true;
            }
        }
        return false;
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

    /**
     * {@code LabyModGuard.<check>(argument)} through reflection, the argument of the given
     * type; it throws when refused. For an array the check's answer stays on the stack.
     */
    private static void ask(ClassFile c, ByteArrayOutputStream code, String check, int argument,
            String type) throws IOException {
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
        if (c.major >= 49) {
            op(code, 0x13, c.addClass(type));
        } else {
            // A class file older than Java 5 has no class constants to load: name it.
            op(code, 0x13, c.addString(type.replace('/', '.')));
            op(code, 0xB8, c.addMethodRef(classClass, "forName",
                    "(Ljava/lang/String;)Ljava/lang/Class;", false));
        }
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
        if (!type.startsWith("[")) {
            code.write(0x57);
        }
    }

    /**
     * The body of a bridge that asked the guard. What the guard threw comes wrapped by the
     * reflection; the caller gets it as it is, the error the refused call itself would give.
     */
    private static byte[] asking(ClassFile c, int maxStack, int maxLocals,
            ByteArrayOutputStream code) throws IOException {
        int wrapped = c.addClass("java/lang/reflect/InvocationTargetException");
        int cause = c.addMethodRef(c.addClass("java/lang/Throwable"), "getCause",
                "()Ljava/lang/Throwable;", false);
        int handler = code.size();
        op(code, 0xB6, cause);
        code.write(0xBF);
        return ClassFile.guardedCode(maxStack, maxLocals, code.toByteArray(), handler, wrapped,
                c.addUtf8("StackMapTable"));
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
