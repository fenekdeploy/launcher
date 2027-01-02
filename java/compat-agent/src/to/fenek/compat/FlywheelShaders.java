package to.fenek.compat;

import java.io.IOException;
import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/**
 * Create for 1.16.5 draws without shaders on a phone.
 *
 * <p>Flywheel, the drawing library inside it, loads its shaders wherever the game has OpenGL
 * 2.0, even with Flywheel turned off in its own settings, and ends the game when one does not
 * compile. gl4es, our OpenGL for the versions before 1.17, says 2.1 and has no 3D textures,
 * which those shaders light moving contraptions with ("Keyword 'sampler3D' is reserved"): a
 * pack with Create never reached its menu.
 *
 * <p>Flywheel has a way for a computer without OpenGL 2.0: no shaders are loaded, and Create
 * draws its machines as the game draws any other block. So its {@code gl20} and
 * {@code canUseInstancing} answer no here. Only with gl4es: MobileGlues and zink draw the
 * shaders. It prints fixed words only.
 */
final class FlywheelShaders implements ClassFileTransformer {
    /** What the lab reads in the game's output. */
    static final String TAKEN = "[launcher-compat] flywheel: drawn without shaders";

    static final String FAILED = "[launcher-compat] flywheel still with shaders: ";

    static final String CLASS = "com/jozufozu/flywheel/backend/Backend";
    /** Which OpenGL the game screen gives the game (GameActivity.kt). */
    private static final String RENDERER = "LAUNCHER_GL";

    /** {@code return false}: iconst_0, ireturn. */
    private static final byte[] NO = {0x03, (byte) 0xac};

    private FlywheelShaders() {}

    static void install(Instrumentation inst) {
        if ("gl4es".equals(System.getenv(RENDERER))) {
            inst.addTransformer(new FlywheelShaders());
        }
    }

    @Override
    public byte[] transform(
            ClassLoader loader,
            String name,
            Class<?> redefined,
            ProtectionDomain domain,
            byte[] bytes) {
        if (redefined != null || bytes == null || !CLASS.equals(name)) {
            return null;
        }
        byte[] out = null;
        try {
            out = without(bytes);
        } catch (IOException | RuntimeException e) {
            // Said below; the class stays as it was.
        }
        System.out.println(out == null ? FAILED + "another version" : TAKEN);
        return out;
    }

    /** The class with both questions answered no, or {@code null} when it does not ask both. */
    static byte[] without(byte[] bytes) throws IOException {
        ClassFile c = new ClassFile(bytes);
        int answered = 0;
        for (ClassFile.Method m : c.methods) {
            String method = c.utf8(m.name);
            if (!"()Z".equals(c.utf8(m.descriptor))
                    || !("gl20".equals(method) || "canUseInstancing".equals(method))) {
                continue;
            }
            int code = c.codeOf(m);
            if (code >= 0) {
                // One local: "this", unused in the older versions, whose methods are static.
                m.attributes.set(code, ClassFile.codeAttribute(1, 1, NO));
                answered++;
            }
        }
        return answered == 2 ? c.bytes() : null;
    }
}
