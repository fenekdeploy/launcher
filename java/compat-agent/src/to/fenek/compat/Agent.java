package to.fenek.compat;

import java.io.File;

/**
 * The launcher's own agent. Its option says what for: {@code servers=<file>} gives the
 * game the launcher's list of closed servers in place of Mojang's ({@link
 * ClosedServers}) and, with OptiFine on Forge, what OptiFine takes from Forge
 * ({@link ForgeNames}), and lets an old mod start with a newer Mixin ({@link
 * PhosphorSlice}); {@code labymod=<file>} keeps LabyMod to what the launcher pinned
 * ({@link LabyModGuard}); {@code world=<port>} lets only the launcher's marked
 * connections into a hosted world's server ({@link WorldGate}, a security review);
 * {@code low} gives Java's write check back to a game the Windows sandbox runs at Low
 * integrity ({@link LowWrites}); {@code spawn=<radius>} lowers a new world's spawn
 * chunks on a weak phone ({@link SpawnChunks}); {@code ticks=<ms>} limits how
 * long a weak phone catches its world up before a frame ({@link CatchUp});
 * {@code flywheel} gives Create's drawing library room for all it writes on a phone
 * ({@link FlywheelLevel}) and has an older one draw without shaders where the phone's
 * OpenGL cannot take them ({@link FlywheelShaders}); {@code low-files} keeps low file numbers for the window of a
 * large pack on Linux ({@link LowFiles}); {@code main-thread} keeps an old game's window
 * calls to macOS's main thread ({@link MainThread});
 * anything else is compatibility mode's. With any of them it keeps a phone's game below the
 * system's number of memory pieces ({@link MemoryPieces}).
 *
 * <p>Compatibility mode: Mesa's OpenGL for a graphics card whose driver gives
 * the game too old an OpenGL, or none.
 *
 * <p>On Windows GLFW and LWJGL 2 ask for {@code opengl32.dll} by name, and Windows looks
 * in the folder of {@code java.exe} first: the launcher's Java is checked before every
 * game and shared by many installations, so nothing is put there. This agent runs
 * before the game's main class and loads the files the launcher names, by their full
 * path; a later request by name gets the module already loaded.
 *
 * <p>Its option is the full path of {@code opengl32.dll}, which the launcher checked by
 * its SHA-256 just before (Mesa's static build needs no other file). It reads nothing
 * else and downloads nothing. It prints fixed words and file names only, never a path.
 */
public final class Agent {
    /** What the launcher reads in the game's output. */
    static final String LOADED = "[launcher-compat] mesa loaded";

    static final String FAILED = "[launcher-compat] mesa not loaded: ";

    private static final int MAX_FILES = 1;

    private Agent() {}

    public static void premain(String options, java.lang.instrument.Instrumentation inst) {
        onlyAtStart();
        OldClassCache.turnOff();
        MemoryPieces.install();
        if (options != null && options.startsWith(ClosedServers.OPTION)) {
            // Every game of a launcher with the signed list has this option, once: the place
            // for what no launcher has to ask for.
            ForgeNames.install(inst);
            PhosphorSlice.install(inst);
            ClosedServers.install(options.substring(ClosedServers.OPTION.length()), inst);
            return;
        }
        if (options != null && options.startsWith(LabyModGuard.OPTION)) {
            LabyModGuard.install(options.substring(LabyModGuard.OPTION.length()), inst);
            return;
        }
        if (options != null && options.startsWith(WorldGate.OPTION)) {
            WorldGate.install(options.substring(WorldGate.OPTION.length()), inst);
            return;
        }
        if (LowWrites.OPTION.equals(options)) {
            LowWrites.install(inst);
            return;
        }
        if (options != null && options.startsWith(SpawnChunks.OPTION)) {
            SpawnChunks.install(options.substring(SpawnChunks.OPTION.length()), inst);
            return;
        }
        if (options != null && options.startsWith(CatchUp.OPTION)) {
            CatchUp.install(options.substring(CatchUp.OPTION.length()), inst);
            return;
        }
        if (FlywheelLevel.OPTION.equals(options)) {
            FlywheelLevel.install(inst);
            FlywheelShaders.install(inst);
            return;
        }
        if (LowFiles.OPTION.equals(options)) {
            LowFiles.install(inst);
            return;
        }
        if (MainThread.OPTION.equals(options)) {
            MainThread.install(inst);
            return;
        }
        premain(options);
    }

    public static void premain(String options) {
        onlyAtStart();
        if (LowWrites.OPTION.equals(options)) {
            System.out.println(LowWrites.FAILED + "no instrumentation");
            return;
        }
        if (options != null && options.startsWith(ClosedServers.OPTION)) {
            System.out.println(ClosedServers.FAILED + "no instrumentation");
            return;
        }
        if (options != null && options.startsWith(LabyModGuard.OPTION)) {
            LabyModGuard.stop("no instrumentation");
            return;
        }
        if (options != null && options.startsWith(WorldGate.OPTION)) {
            System.out.println(WorldGate.FAILED + "no instrumentation");
            return;
        }
        if (options != null && options.startsWith(SpawnChunks.OPTION)) {
            System.out.println(SpawnChunks.FAILED + "no instrumentation");
            return;
        }
        if (options != null && options.startsWith(CatchUp.OPTION)) {
            System.out.println(CatchUp.FAILED + "no instrumentation");
            return;
        }
        if (FlywheelLevel.OPTION.equals(options)) {
            System.out.println(FlywheelLevel.FAILED + "no instrumentation");
            return;
        }
        if (LowFiles.OPTION.equals(options)) {
            System.out.println(LowFiles.FAILED + "no instrumentation");
            return;
        }
        if (MainThread.OPTION.equals(options)) {
            System.out.println(MainThread.FAILED + "no instrumentation");
            return;
        }
        String failed = load(options);
        System.out.println(failed == null ? LOADED : FAILED + failed);
    }

    /**
     * With LabyMod's guard on, the agent takes options only from the JVM as it starts: Java's
     * own class is then the first on the thread. A call from the game's code is refused.
     */
    private static void onlyAtStart() {
        if (!LabyModGuard.on()) {
            return;
        }
        StackTraceElement[] calls = new Throwable().getStackTrace();
        if (calls.length == 0
                || !"sun.instrument.InstrumentationImpl".equals(calls[calls.length - 1].getClassName())) {
            System.out.println(LabyModGuard.REFUSED + "agent");
            throw new SecurityException("the launcher's agent starts with the game only");
        }
    }

    /** {@code null} when every file loaded, else a fixed reason with a file name. */
    static String load(String options) {
        if (options == null || options.isEmpty()) {
            return "no files";
        }
        String[] paths = options.split("\\|", -1);
        if (paths.length > MAX_FILES) {
            return "too many files";
        }
        String gl = null;
        for (String path : paths) {
            File file = new File(path);
            String name = file.getName();
            if (!file.isAbsolute()
                    || !name.toLowerCase(java.util.Locale.ROOT).endsWith(".dll")
                    || name.length() > 64
                    || !file.isFile()) {
                return "not a library";
            }
            try {
                System.load(file.getPath());
            } catch (Throwable e) {
                return safe(name);
            }
            if (name.equalsIgnoreCase("opengl32.dll")) {
                gl = file.getPath();
            }
        }
        if (gl == null) {
            return "no opengl32.dll";
        }
        // LWJGL 3 then opens this same file rather than searching for one by name.
        if (System.getProperty("org.lwjgl.opengl.libname") == null) {
            System.setProperty("org.lwjgl.opengl.libname", gl);
        }
        return null;
    }

    /** The file name, when it is only letters, digits, dots, dashes and underscores. */
    static String safe(String name) {
        for (int i = 0; i < name.length(); i++) {
            char c = name.charAt(i);
            boolean plain = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9') || c == '.' || c == '-' || c == '_';
            if (!plain) {
                return "a library";
            }
        }
        return name;
    }
}
