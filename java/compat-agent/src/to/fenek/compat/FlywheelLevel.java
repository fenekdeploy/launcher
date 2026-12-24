package to.fenek.compat;

import java.lang.instrument.ClassFileTransformer;
import java.lang.instrument.Instrumentation;
import java.security.ProtectionDomain;

/**
 * Room for what Flywheel, the drawing library inside Create, writes about the world.
 *
 * <p>Flywheel 1.0 (1.0.5 and 1.0.6 checked) keeps the numbers its shaders read about the
 * world in 112 bytes of native memory and writes 116 every frame: its size counts 12 numbers
 * of 4 bytes, {@code update} writes 13. The last one, the dimension, lands on whatever is
 * behind. On a computer that is LWJGL's own memory; on a phone the game's libraries and Java
 * share one, and a table of Java's own lost half a pointer: on the lab's Galaxy S8 Java
 * itself crashed (SIGSEGV in libjvm) in every world of a large pack with Create.
 *
 * <p>The size is a constant in the class's static initializer: {@code iconst_4 (the
 * buffer's number); bipush 112; invokespecial}. Only that class with that sequence once is
 * changed, 112 to 116, so nothing else in it moves; Flywheel itself rounds the size up to 16
 * bytes. A version with another size is left as it was. It prints fixed words only.
 */
final class FlywheelLevel implements ClassFileTransformer {
    static final String OPTION = "flywheel";
    /** What the lab reads in the game's output. */
    static final String TAKEN = "[launcher-compat] flywheel: room for the world's numbers";

    static final String FAILED = "[launcher-compat] flywheel not changed: ";

    static final String CLASS = "dev/engine_room/flywheel/backend/engine/uniform/LevelUniforms";
    private static final int ICONST_4 = 0x07;
    private static final int BIPUSH = 0x10;
    private static final int INVOKESPECIAL = 0xb7;
    private static final int TOO_SMALL = 112;
    private static final int ENOUGH = 116;

    private FlywheelLevel() {}

    static void install(Instrumentation inst) {
        inst.addTransformer(new FlywheelLevel());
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
        byte[] out = roomy(bytes);
        System.out.println(out == null ? FAILED + "another size" : TAKEN);
        return out;
    }

    /** The class with the larger size, or {@code null} when the size is not there once. */
    static byte[] roomy(byte[] bytes) {
        int at = -1;
        for (int i = 0; i + 4 <= bytes.length; i++) {
            if ((bytes[i] & 0xff) == ICONST_4
                    && (bytes[i + 1] & 0xff) == BIPUSH
                    && (bytes[i + 2] & 0xff) == TOO_SMALL
                    && (bytes[i + 3] & 0xff) == INVOKESPECIAL) {
                if (at >= 0) {
                    return null;
                }
                at = i + 2;
            }
        }
        if (at < 0) {
            return null;
        }
        byte[] out = bytes.clone();
        out[at] = (byte) ENOUGH;
        return out;
    }
}
