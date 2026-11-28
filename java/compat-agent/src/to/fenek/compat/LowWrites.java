package to.fenek.compat;

import java.io.ByteArrayOutputStream;
import java.io.DataOutputStream;
import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/**
 * Java's write check in a game the Windows sandbox runs at Low integrity.
 *
 * <p>{@code Files.isWritable} on Windows asks {@code AccessCheck} with the file's owner,
 * group and entries but without its integrity label, so Windows takes the file for
 * Medium and a Low process is told it may write nothing, even in its own folders where it
 * writes as usual. Fabric and Quilt then refuse to prepare the game's remapped jar
 * ({@code ZipFileSystem} opens it read-only) and the game ends at once.
 *
 * <p>This makes {@code WindowsFileSystemProvider.hasDesiredAccess} answer yes once the
 * file is found: the read-only attribute and a read-only drive are still checked after
 * it, and Windows itself still refuses what the game may not open. A check that asks for
 * running ({@code isExecutable}) answers the same, so it can say yes for a file Windows
 * refuses; reading alone ({@code isReadable}) is still checked by opening the file. Only
 * changes what Java reports, never what opens. Only in the game the
 * sandbox's Low stage starts, which sets {@link #VARIABLE}; anywhere else nothing changes.
 * It prints fixed words only.
 */
final class LowWrites implements ClassFileTransformer {
    static final String OPTION = "low";
    static final String VARIABLE = "LAUNCHER_LOW_GAME";
    static final String ON = "[launcher-compat] low writes on";
    static final String FAILED = "[launcher-compat] low writes not on: ";

    static final String PROVIDER = "sun/nio/fs/WindowsFileSystemProvider";
    static final String METHOD = "hasDesiredAccess";
    static final String DESCRIPTOR = "(Lsun/nio/fs/WindowsPath;I)Z";
    static final String LINKS = "sun/nio/fs/WindowsLinkSupport";
    static final String FINAL_PATH = "getFinalPath";
    static final String FINAL_PATH_DESCRIPTOR = "(Lsun/nio/fs/WindowsPath;Z)Ljava/lang/String;";

    private final String target;
    private final String descriptor;
    private final String links;
    private final String pathDescriptor;
    private volatile boolean changed;

    LowWrites(String target, String descriptor, String links, String pathDescriptor) {
        this.target = target;
        this.descriptor = descriptor;
        this.links = links;
        this.pathDescriptor = pathDescriptor;
    }

    static void install(Instrumentation inst) {
        if (!"1".equals(System.getenv(VARIABLE))) {
            return;
        }
        Class<?> provider;
        try {
            provider = Class.forName(PROVIDER.replace('/', '.'), false, null);
        } catch (Throwable e) {
            System.out.println(FAILED + "no provider");
            return;
        }
        String failed = retransform(inst, provider,
                new LowWrites(PROVIDER, DESCRIPTOR, LINKS, FINAL_PATH_DESCRIPTOR));
        System.out.println(failed == null ? ON : FAILED + failed);
    }

    /** {@code null} once the class's method is changed, else a fixed reason. */
    static String retransform(Instrumentation inst, Class<?> provider, LowWrites change) {
        if (!inst.isRetransformClassesSupported()) {
            return "no retransform";
        }
        if (!inst.isModifiableClass(provider)) {
            return "provider fixed";
        }
        inst.addTransformer(change, true);
        try {
            inst.retransformClasses(provider);
        } catch (Throwable e) {
            return "retransform failed";
        } finally {
            inst.removeTransformer(change);
        }
        return change.changed ? null : "no method";
    }

    @Override
    public byte[] transform(ClassLoader loader, String name, Class<?> redefined,
            ProtectionDomain domain, byte[] bytes) {
        if (!target.equals(name)) {
            return null;
        }
        try {
            byte[] out = patched(bytes, descriptor, links, pathDescriptor);
            changed = out != null;
            return out;
        } catch (Throwable e) {
            return null;
        }
    }

    /**
     * The class with {@link #METHOD} replaced by "find the file, then yes", or {@code null}
     * when the method or the call it keeps is not there.
     */
    static byte[] patched(byte[] bytes, String descriptor, String links, String pathDescriptor)
            throws IOException {
        ClassFile c = new ClassFile(bytes);
        ClassFile.Method method = c.method(METHOD, descriptor);
        if (method == null
                || (method.access & ClassFile.ACC_STATIC) == 0
                || (method.access & (ClassFile.ACC_ABSTRACT | ClassFile.ACC_NATIVE)) != 0) {
            return null;
        }
        int at = c.codeOf(method);
        int finalPath = c.findMethodRef(links, FINAL_PATH, pathDescriptor);
        if (at < 0 || finalPath < 0) {
            return null;
        }
        ByteArrayOutputStream code = new ByteArrayOutputStream();
        DataOutputStream out = new DataOutputStream(code);
        out.writeByte(0x2A); // aload_0: the file
        out.writeByte(0x04); // iconst_1: links followed
        out.writeByte(0xB8); // invokestatic getFinalPath: no such file throws as before
        out.writeShort(finalPath);
        out.writeByte(0x57); // pop
        out.writeByte(0x04); // iconst_1
        out.writeByte(0xAC); // ireturn
        out.flush();
        method.attributes.set(at, ClassFile.codeAttribute(2, 2, code.toByteArray()));
        return c.bytes();
    }
}
