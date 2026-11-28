package to.fenek.compat;

import java.lang.instrument.Instrumentation;

/** The test's agent: changes the stand-in provider as the real one is changed. */
public final class LowWritesProbe {
    private LowWritesProbe() {}

    public static void premain(String options, Instrumentation inst) throws Exception {
        Class<?> provider = Class.forName("stand.Provider", false,
                ClassLoader.getSystemClassLoader());
        String what = options == null ? "" : options;
        LowWrites change = what.equals("wrong")
                ? new LowWrites("stand/Provider", "(Lstand/WindowsPath;J)Z", "stand/Links",
                        "(Lstand/WindowsPath;Z)Ljava/lang/String;")
                : new LowWrites("stand/Provider", "(Lstand/WindowsPath;I)Z", "stand/Links",
                        "(Lstand/WindowsPath;Z)Ljava/lang/String;");
        String failed = LowWrites.retransform(inst, provider, change);
        System.out.println(failed == null ? "changed" : "not changed: " + failed);
    }
}
