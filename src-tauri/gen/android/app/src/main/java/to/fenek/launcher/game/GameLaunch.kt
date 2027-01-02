package to.fenek.launcher.game

import android.content.Context
import java.io.File
import org.json.JSONArray
import org.json.JSONObject

// The game the launcher's core starts: the core
// hands it to GamePlugin in the app's main process, which keeps it in a private file; the
// game screen takes that file once and deletes it. The core already left out Mojang's
// LWJGL and every JVM option outside its allowlist
// (src-tauri/src/launch/phone.rs); this side checks the same again, and that every path
// is the app's own.
class GameLaunch(
  val run: File,
  val dir: File,
  val jvm: List<String>,
  val classpath: List<String>,
  // A loader's module layer (Forge, NeoForge: phone.rs, module_path), as --module-path.
  val modulePath: List<String>,
  // An LWJGL 2 game (1.6 to 1.12, phone.rs lwjgl2): only it gets the engine's lwjglx.
  val lwjgl2: Boolean,
  val main: String,
  val args: List<String>,
  // Which OpenGL the game gets: "mobileglues", "gl4es" or "zink" (phone.rs, Renderer).
  val renderer: String,
  // The touch controls editor's words (phone.rs, TouchWords), checked by TouchWords.from.
  val touch: TouchWords = TouchWords(),
  // Whether this phone may keep its world for friends (phone.rs, hosts; stage 15).
  val hosts: Boolean = false,
  // Whether web links from the game stay closed (phone.rs, safe_links; parental safe chat).
  val safeLinks: Boolean = false,
  // The windows over the game for a folder it opens (phone.rs, LinkWords), checked by
  // LinkWords.from.
  val links: LinkWords = LinkWords(),
  // The Java the game runs on (phone.rs, java and java_home): the APK's own 25
  // (javaHome null), or 8, 17 or 21, which the core downloaded and checked into its
  // runtimes folder.
  val java: Int = 25,
  val javaHome: File? = null,
  // The game's resolution, percent of each side (phone.rs, resolution): 50 to 100
  // in steps of 5, anything else is the whole screen.
  val resolution: Int = GameFrame.WHOLE,
  // How the screen's rate and the frames are paced (phone.rs, PhonePace).
  val pace: PacePlan = PacePlan(),
  // Our Mesa for zink (phone.rs, mesa_home; stage 8): the core checked every file
  // of it for this game, in its runtimes folder (src-tauri/src/phone_mesa.rs).
  val mesaHome: File? = null,
  // A native patch (phone.rs, natives_home): libraries this game needs that the
  // APK lacks, every file checked by the core for this game (src-tauri/src/phone_natives.rs).
  val nativesHome: File? = null,
  // A fix of the engine (phone.rs, engine_home), checked the same way: its files
  // stand in for the APK's of the same names (src-tauri/src/phone_engine.rs).
  val engineHome: File? = null,
  // Files of mods this process loads our Android builds for (phone.rs, mod_libraries),
  //a line each as android/game/host/libraries.c reads them.
  val modLibraries: String = "",
  /** The buttons for the keys of this game's mods. */
  val modKeys: List<ModKey> = listOf(),
  // What the game screen shows while the game starts (phone.rs, title, facts and cover):
  // the installation's name, its facts line and the picture the interface drew for it
  // (src-tauri/src/icons.rs, COVER_FILE), checked again by GameStart as it opens it.
  val title: String = "",
  val facts: String = "",
  val cover: File? = null,
  /** The tips it may show meanwhile. */
  val tips: List<StartTip> = listOf(),
  val dark: Boolean? = null,
  // Whether the launcher's screen closed while this game plays (phone.rs, leave_launcher):
  // the game screen opens it again when the game ends (MainActivity.leaveForGame).
  val leaveLauncher: Boolean = false,
  // How MobileGlues sends the game's texture updates (phone.rs uploads): as
  // they come (empty) or one of UPLOADS. GameActivity's LAUNCHER_UPLOADS.
  val uploads: String = "",
  // Whether MobileGlues gives the driver's work a thread of its own (phone.rs
  // gl_thread): GameActivity's LAUNCHER_GL_THREAD.
  val glThread: Boolean = false,
  // On a loader of modules, the LWJGL modules the game's own version has (phone.rs,
  // own_lwjgl): of the engine's only these go to the game. Null gives it all of them.
  val lwjglModules: Set<String>? = null,
) {
  /** The folders of [modLibraries]' builds. */
  val modLibraryFolders: List<String>
    get() = modLibraries.lines().filter { it.isNotEmpty() }.map { File(it.split(' ', limit = 3)[2]).parent!! }.distinct()

  companion object {
    private const val FORMAT = 4
    // phone_pace.rs, Uploads.
    private val UPLOADS = setOf("pitch", "batch")
    // The Javas a phone has (runtime/app.rs, MAJORS); 25 is the APK's own.
    val JAVAS = setOf(8, 17, 21, 25)
    val RENDERERS = setOf("mobileglues", "gl4es", "zink")
    private val SHA256 = Regex("^[0-9a-f]{64}$")
    // MAX_FILE_BYTES in src-tauri/src/phone_natives.rs.
    private const val LIBRARY_BYTES = 64L * 1024 * 1024
    private val LIBRARY = Regex("^lib[a-z0-9][a-z0-9_+.-]{0,57}\\.so$")
    // name_ok in src-tauri/src/phone_engine.rs.
    private val ENGINE = Regex("^(lib(gl4es|mobileglues|lwjgl(_[a-z0-9]+)*)\\.so|lwjgl(-[a-z0-9]+)*\\.jar)$")
    private const val MAX_BYTES = 1024 * 1024
    private const val MAX_ITEMS = 512
    private const val MAX_TEXT = 256 * 1024
    // As SHOWN_CHARS and COVER_FILE, COVER_BYTES in src-tauri/src/launch/phone.rs and icons.rs.
    private const val SHOWN_CHARS = 80
    const val COVER_FILE = "phone-cover.png"
    const val COVER_BYTES = 64 * 1024
    internal val MAIN = Regex("^[A-Za-z_$][A-Za-z0-9_$]*(\\.[A-Za-z_$][A-Za-z0-9_$]*)*$")
    // As jvm_option_allowed in src-tauri/src/launch/phone.rs: an allowlist.
    private val ALLOWED_X = listOf("-Xmx", "-Xms", "-Xss", "-Xmn")
    // By the flag's name after "+" or "-".
    private val REFUSED_XX = listOf(
      "On", "Flags", "VMOptionsFile", "Unlock", "G1NewSizePercent", "G1MaxNewSizePercent",
      "G1MixedGCLiveThresholdPercent", "SharedArchiveFile", "SharedClassListFile",
      "DumpLoadedClassList",
      "ArchiveClassesAtExit", "AOTCache", "AOTConfiguration", "HeapDump", "StartFlightRecording",
      "FlightRecorder", "ErrorFile", "DisableExplicitGC",
    )
    private val REFUSED_D = listOf(
      "-Djava.", "-Djdk.", "-Djavax.", "-Dsun.", "-Djna.", "-Dorg.lwjgl.", "-Dext.",
    )
    // lwjgl3ify's own system class loader, exactly so (SYSTEM_CLASS_LOADER in
    // src-tauri/src/loader/lwjgl3ify.rs): its bootstrap stops without it.
    private const val LWJGL3IFY_LOADER =
      "-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoader"
    private val SIZE = Regex("^[A-Za-z0-9]+$")
    // As module_option in phone.rs: these three, `--name=value`, of module and package
    // names only.
    private val MODULE_OPTIONS = listOf("--add-modules=", "--add-opens=", "--add-exports=")
    private val MODULE_VALUE = Regex("^[A-Za-z0-9._/=,-]{1,512}$")

    fun allowed(option: String): Boolean =
      when {
        option.contains('\u0000') -> false
        option == LWJGL3IFY_LOADER -> true
        option.startsWith("-XX:") -> {
          val flag = option.removePrefix("-XX:")
          val name = if (flag.startsWith("+") || flag.startsWith("-")) flag.substring(1) else flag
          name.isNotEmpty() && REFUSED_XX.none { name.startsWith(it) }
        }
        option.startsWith("-D") -> option.length > 2 && REFUSED_D.none { option.startsWith(it) }
        option.startsWith("--") ->
          MODULE_OPTIONS.any { option.startsWith(it) && MODULE_VALUE.matches(option.substring(it.length)) }
        else -> ALLOWED_X.any { option.startsWith(it) && SIZE.matches(option.substring(it.length)) }
      }

    // The Java agents a game gets (phone.rs, prepare_with), each at most once: the
    // launcher's own Fenek Skins jar for a game without a loader, from its shared folder,
    // with no options; and the compat agent with the game's closed servers, from
    // the launcher's shared folder, pointed at the run's own list and nothing else; and the
    // same compat agent lowering a new world's spawn chunks on a weak phone (spawn=0 or 1);
    // and once more limiting how long such a phone catches its world up (ticks=<ms>);
    // and once more giving Create's drawing library room for all it writes (flywheel).
    private const val AGENT = "-javaagent:"
    private val AGENT_JAR = Regex("^fenekskins-agent-[A-Za-z0-9._-]{1,96}\\.jar$")
    private val COMPAT_JAR = Regex("^compat-agent-[0-9a-f]{16}\\.jar$")
    private const val SERVERS = "=servers="
    private val SPAWN = Regex("=spawn=[01](,keep-rule)?$")
    private val STEPS = Regex("=ticks=[0-9]{1,3}(,say)?$")
    private val FLYWHEEL = Regex("=flywheel$")
    private const val CLOSED_SERVERS = "closed-servers"

    fun skinsAgent(context: Context, path: String): Boolean {
      if (path.contains('=')) return false
      val jar =
        try {
          own(context, path)
        } catch (e: IllegalStateException) {
          return false
        }
      val folder = jar.parentFile ?: return false
      return AGENT_JAR.matches(jar.name) && folder.name == "fenekskins" &&
        folder.parentFile?.name == "shared" && jar.isFile
    }

    // The compat agent's one option a game gets: `<jar>=servers=<run>/closed-servers`.
    fun serversAgent(context: Context, value: String, run: File): Boolean {
      val at = value.indexOf(SERVERS)
      if (at <= 0) return false
      val jarPath = value.substring(0, at)
      val listPath = value.substring(at + SERVERS.length)
      if (jarPath.contains('=') || listPath.contains('=')) return false
      val (jar, list) =
        try {
          own(context, jarPath) to own(context, listPath)
        } catch (e: IllegalStateException) {
          return false
        }
      val folder = jar.parentFile ?: return false
      return COMPAT_JAR.matches(jar.name) && folder.name == "launcher" &&
        folder.parentFile?.name == "shared" && jar.isFile &&
        list.name == CLOSED_SERVERS && list.parentFile == run
    }

    // The compat agent lowering a new world's spawn chunks: `<jar>=spawn=0` or `=spawn=1`, with `,keep-rule` or not.
    fun spawnAgent(context: Context, value: String) = compatAgent(context, value, SPAWN)

    // The compat agent limiting how long the world is caught up before a frame.
    fun stepsAgent(context: Context, value: String) = compatAgent(context, value, STEPS)

    // The compat agent giving Create's drawing library room for all it writes.
    fun flywheelAgent(context: Context, value: String) = compatAgent(context, value, FLYWHEEL)

    private fun compatAgent(context: Context, value: String, option: Regex): Boolean {
      val found = option.find(value) ?: return false
      val jarPath = value.substring(0, found.range.first)
      if (jarPath.isEmpty() || jarPath.contains('=')) return false
      val jar =
        try {
          own(context, jarPath)
        } catch (e: IllegalStateException) {
          return false
        }
      val folder = jar.parentFile ?: return false
      return COMPAT_JAR.matches(jar.name) && folder.name == "launcher" &&
        folder.parentFile?.name == "shared" && jar.isFile
    }

    // The game's launch, or another process's (ToolLaunch: "tool.json").
    internal fun pending(context: Context, name: String = "game.json") =
      File(File(context.noBackupFilesDir, "launch"), name)

    // Keeps the core's launch for the game screen (GamePlugin, the main process), or for
    // the tool process under `name`; the kept file's time, for forget.
    fun keep(context: Context, text: String, name: String = "game.json"): Long {
      require(text.length <= MAX_BYTES) { "the launch is too long" }
      val file = pending(context, name)
      val folder = file.parentFile ?: error("no launch folder")
      folder.mkdirs()
      folder.setReadable(false, false)
      folder.setReadable(true, true)
      val part = File(folder, "$name.part")
      part.delete()
      part.writeText(text)
      part.setReadable(false, false)
      part.setReadable(true, true)
      check(part.renameTo(file)) { "the launch was not kept" }
      return file.lastModified()
    }

    // Deletes a kept launch nobody took: any (at the app's start), or the one kept at
    // `keptAt`, never a newer one.
    fun forget(context: Context, keptAt: Long? = null) {
      val file = pending(context)
      if (keptAt == null || file.lastModified() == keptAt) file.delete()
      if (keptAt == null) File(file.path + ".part").delete()
    }

    // Takes the kept launch once: null when there is none (the lab's check). A launch that
    // is not right is deleted and refused.
    fun take(context: Context): GameLaunch? {
      val file = pending(context)
      if (!file.isFile) return null
      val text =
        try {
          if (file.length() > MAX_BYTES) error("the launch is too long")
          file.readText()
        } finally {
          file.delete()
        }
      return parse(context, text)
    }

    private fun parse(context: Context, text: String): GameLaunch {
      val json = JSONObject(text)
      check(json.getInt("version") == FORMAT) { "another launch format" }
      val run = own(context, json.getString("run"))
      val dir = own(context, json.getString("dir"))
      val jvm = strings(json.getJSONArray("jvm"))
      var skins = 0
      var servers = 0
      var spawn = 0
      var steps = 0
      var flywheel = 0
      for (option in jvm) {
        if (option.startsWith(AGENT)) {
          val value = option.removePrefix(AGENT)
          when {
            skinsAgent(context, value) -> skins += 1
            serversAgent(context, value, run) -> servers += 1
            spawnAgent(context, value) -> spawn += 1
            stepsAgent(context, value) -> steps += 1
            flywheelAgent(context, value) -> flywheel += 1
            else -> error("a refused agent")
          }
          check(skins <= 1 && servers <= 1 && spawn <= 1 && steps <= 1 && flywheel <= 1) {
            "a refused agent"
          }
        } else {
          check(allowed(option)) { "a refused option" }
        }
      }
      val classpath = strings(json.getJSONArray("classpath")).map { own(context, it).path }
      check(classpath.isNotEmpty()) { "no classpath" }
      val modulePath = strings(json.getJSONArray("module_path")).map { own(context, it).path }
      val lwjgl2 = json.getBoolean("lwjgl2")
      val main = json.getString("main")
      check(main.length <= 256 && MAIN.matches(main)) { "not a main class" }
      val renderer = json.getString("renderer")
      check(renderer in RENDERERS) { "another renderer" }
      val touch = TouchWords.from(json.optJSONObject("touch"))
      val hosts = json.optBoolean("hosts", false)
      val safeLinks = json.optBoolean("safe_links", false)
      val links = LinkWords.from(json.optJSONObject("links"))
      val java = json.getInt("java")
      check(java in JAVAS) { "another Java" }
      val javaHome = if (json.isNull("java_home")) null else own(context, json.getString("java_home"))
      // The APK's own 25 has no home here; every other Java is one the core downloaded.
      check((java == 25) == (javaHome == null)) { "a Java without its home" }
      check(javaHome == null || (javaHomeOk(javaHome, java, listOf(run, dir)) && File(javaHome, "lib").isDirectory)) {
        "a Java outside the launcher's runtimes"
      }
      // Java 8 knows no module path and no module options.
      check(java > 8 || (modulePath.isEmpty() && jvm.none { it.startsWith("--") })) { "module options on Java 8" }
      val resolution = GameFrame.percent(json.opt("resolution"))
      val pace = PacePlan.from(json.optJSONObject("pace"))
      val mesaHome = if (json.isNull("mesa_home")) null else own(context, json.getString("mesa_home"))
      // Zink only with our Mesa, and our Mesa only for zink, on a Java of the GLFW games.
      check((renderer == "zink") == (mesaHome != null)) { "zink without its Mesa" }
      check(mesaHome == null || (java <= 21 && mesaHomeOk(mesaHome, listOf(run, dir)) && File(mesaHome, "lib").isDirectory)) {
        "a Mesa outside the launcher's runtimes"
      }
      val nativesHome = if (json.isNull("natives_home") || !json.has("natives_home")) null else own(context, json.getString("natives_home"))
      check(nativesHome == null || nativesHomeOk(nativesHome, listOf(run, dir))) {
        "a native patch outside the launcher's runtimes"
      }
      val engineHome = if (json.isNull("engine_home") || !json.has("engine_home")) null else own(context, json.getString("engine_home"))
      check(engineHome == null || nativesHomeOk(engineHome, listOf(run, dir), ENGINE)) {
        "a fix of the engine outside the launcher's runtimes"
      }
      val modLibraries = modLibraries(json.optJSONArray("mod_libraries"), listOf(run, dir)) { own(context, it) }
      val modKeys = ModKey.from(json.optJSONArray("mod_keys"), run) { own(context, it) }
      val title = shown(json.optString("title", ""))
      val facts = shown(json.optString("facts", ""))
      val cover =
        if (json.isNull("cover") || !json.has("cover")) null
        else own(context, json.getString("cover")).takeIf { it.name == COVER_FILE && it.isFile && it.length() <= COVER_BYTES }
      val dark = if (json.isNull("dark") || !json.has("dark")) null else json.opt("dark") as? Boolean
      return GameLaunch(
        run, dir, jvm, classpath, modulePath, lwjgl2, main, strings(json.getJSONArray("args")), renderer, touch, hosts,
        safeLinks, links, java, javaHome, resolution, pace, mesaHome, nativesHome, engineHome, modLibraries, modKeys, title, facts, cover,
        StartTips.from(json.optJSONArray("tips")), dark,
        json.optBoolean("leave_launcher", false),
        json.optString("uploads", "").takeIf { it in UPLOADS } ?: "",
        json.optBoolean("gl_thread", false),
        json.optJSONArray("lwjgl_modules")?.let { strings(it).toSet() },
      )
    }

    // ASM's jars by their Maven file names (asm-tree-9.7.1.jar): the five the engine has.
    private val ASM_JAR = Regex("^(asm|asm-tree|asm-util|asm-commons|asm-analysis)-(\\d{1,3})\\.(\\d{1,3})(\\.\\d{1,3})?\\.jar$")

    /**
     * The paths with each ASM jar older than 9.8 (which reads class files up to Java 24)
     * swapped for the engine's own of the same name in [asm], where the engine has it.
     * Newer ones, and everything else, stay as they are.
     */
    fun newerAsm(paths: List<String>, asm: File): List<String> =
      paths.map { path ->
        val match = ASM_JAR.matchEntire(File(path).name) ?: return@map path
        val major = match.groupValues[2].toInt()
        val minor = match.groupValues[3].toInt()
        val own = File(asm, "${match.groupValues[1]}.jar")
        if ((major < 9 || (major == 9 && minor < 8)) && own.isFile) own.path else path
      }

    // asm-all older than 5 (Forge 1.7.10 brings 4.x) by its Maven file name.
    private val ASM_ALL_JAR = Regex("^asm-all-(\\d{1,3})\\.\\d{1,3}(\\.\\d{1,3})?(-[A-Za-z0-9._-]{1,32})?\\.jar$")

    /**
     * On Java 8: the paths with each asm-all older than 5, which cannot read Java
     * 8's class files, swapped for the engine's asm-all 5.0.4 in [asm8], where the engine
     * has it. Everything else stays as it is.
     */
    fun olderAsmAll(paths: List<String>, asm8: File): List<String> =
      paths.map { path ->
        val match = ASM_ALL_JAR.matchEntire(File(path).name) ?: return@map path
        val own = File(asm8, "asm-all.jar")
        if (match.groupValues[1].toInt() < 5 && own.isFile) own.path else path
      }

    // A name or facts line as shown: one line without control characters, bounded.
    internal fun shown(text: String): String =
      text.map { if (it.isISOControl()) ' ' else it }.joinToString("").trim().split(Regex("\\s+")).joinToString(" ").take(SHOWN_CHARS)

    internal fun strings(array: JSONArray): List<String> {
      check(array.length() <= MAX_ITEMS) { "too many items" }
      return (0 until array.length()).map { i ->
        array.getString(i).also { check(it.length <= MAX_TEXT && !it.contains('\u0000')) { "an item is not right" } }
      }
    }

    // A path inside the app's own folder, as it really is (no link out of it).
    /**
     * A downloaded Java's folder exactly where the core keeps it (runtime/app.rs, home):
     * `<data>/runtimes/app/android-<arch>/<java>/<two levels>`, already canonical, and not
     * inside a folder the game writes to (a copy of that shape there is not ours).
     */
    internal fun javaHomeOk(home: File, java: Int, gameDirs: List<File>): Boolean {
      val up = generateSequence(home) { it.parentFile }.take(6).toList()
      if (up.size < 6) return false
      val (major, app, runtimes) = Triple(up[2], up[4], up[5])
      if (major.name != java.toString() || app.name != "app" || runtimes.name != "runtimes") return false
      if (!up[3].name.startsWith("android-")) return false
      return gameDirs.none { home.path.startsWith(it.path + File.separator) }
    }

    // runtimes/app-mesa/<archive sum>, never inside a game's folders.
    internal fun mesaHomeOk(home: File, gameDirs: List<File>): Boolean {
      val dir = home.parentFile ?: return false
      if (!SHA256.matches(home.name) || dir.name != "app-mesa" || dir.parentFile?.name != "runtimes") return false
      return gameDirs.none { home.path.startsWith(it.path + File.separator) }
    }

    // runtimes/app-natives/<key>, never inside a game's folders, holding plain files with
    // the names of libraries, or of the engine's files, only.
    internal fun nativesHomeOk(home: File, gameDirs: List<File>, names: Regex = LIBRARY): Boolean {
      val dir = home.parentFile ?: return false
      if (!SHA256.matches(home.name) || dir.name != "app-natives" || dir.parentFile?.name != "runtimes") return false
      if (gameDirs.any { home.path.startsWith(it.path + File.separator) }) return false
      val files = home.listFiles() ?: return false
      return files.isNotEmpty() && files.size <= 8 &&
        files.all { it.isFile && it.canonicalFile == it.absoluteFile && names.matches(it.name) }
    }

    // At most 128 files, each a size, a sum and our build in a folder of nativesHomeOk.
    internal fun modLibraries(list: JSONArray?, gameDirs: List<File>, own: (String) -> File): String {
      if (list == null) return ""
      check(list.length() <= 128) { "too many libraries of mods" }
      return (0 until list.length()).joinToString("\n") { at ->
        val swap = list.getJSONObject(at)
        val size = swap.getLong("size")
        val sum = swap.getString("sha256")
        val library = own(swap.getString("path"))
        check(size in 1..LIBRARY_BYTES && SHA256.matches(sum)) { "a library of a mod without its sum" }
        check(LIBRARY.matches(library.name) && library.isFile && nativesHomeOk(library.parentFile!!, gameDirs)) {
          "a library of a mod outside the launcher's runtimes"
        }
        "$size $sum ${library.path}"
      }
    }

    internal fun own(context: Context, path: String): File {
      check(path.startsWith("/") && !path.contains('\u0000') && !path.contains(':')) { "not an absolute path" }
      val base = File(context.applicationInfo.dataDir).canonicalFile
      val file = File(path).canonicalFile
      check(file.path.startsWith(base.path + File.separator)) { "a path outside the app" }
      return file
    }
  }
}
