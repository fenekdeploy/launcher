package to.fenek.launcher.game

import android.content.Context
import java.io.File
import org.json.JSONObject

// One step of a mod loader's installer (Forge, NeoForge: stage 13), as the core
// hands it over (src-tauri/src/launch/android.rs, ToolLaunch): a Java main class on jars
// of the app's own storage, run in the app's `:tool` process, one step a process. The
// core already checked the step against the installer it verified
// (src-tauri/src/loader/processors.rs); this side checks again that every jar and folder
// is the app's own and that the main class is a class name.
class ToolLaunch(
  val run: File,
  val dir: File,
  val classpath: List<String>,
  val main: String,
  val args: List<String>,
  // The step's heap at most, in MiB (launch/android.rs, tool_memory_mib).
  val memoryMib: Int,
  val filesDamaged: String = DEFAULT_FILES_DAMAGED,
  val javaStartFailed: String = DEFAULT_JAVA_START_FAILED,
) {
  companion object {
    private const val FORMAT = 1
    const val NAME = "tool.json"
    private const val MAX_BYTES = 256 * 1024
    private const val MAX_MESSAGE = 256
    private const val DEFAULT_FILES_DAMAGED =
      "The game's files in the app are damaged or missing. Reinstall the app."
    private const val DEFAULT_JAVA_START_FAILED =
      "Java did not start in the installer's process."

    // Takes the kept step once: null when there is none. A step that is not right is
    // deleted and refused.
    fun take(context: Context): ToolLaunch? {
      val file = GameLaunch.pending(context, NAME)
      if (!file.isFile) return null
      val text =
        try {
          if (file.length() > MAX_BYTES) error("the step is too long")
          file.readText()
        } finally {
          file.delete()
        }
      val json = JSONObject(text)
      check(json.getInt("version") == FORMAT) { "another step format" }
      val run = GameLaunch.own(context, json.getString("run"))
      val dir = GameLaunch.own(context, json.getString("dir"))
      val classpath = GameLaunch.strings(json.getJSONArray("classpath")).map { GameLaunch.own(context, it).path }
      check(classpath.isNotEmpty()) { "no classpath" }
      val main = json.getString("main")
      check(main.length <= 256 && GameLaunch.MAIN.matches(main)) { "not a main class" }
      val memory = json.getInt("memory_mib")
      check(memory in 256..4096) { "not a heap size" }
      fun message(name: String, otherwise: String): String =
        json.optString(name, otherwise)
          .takeIf { it.isNotBlank() && it.length <= MAX_MESSAGE && it.none { c -> c < ' ' } }
          ?: otherwise
      return ToolLaunch(
        run,
        dir,
        classpath,
        main,
        GameLaunch.strings(json.getJSONArray("args")),
        memory,
        message("files_damaged", DEFAULT_FILES_DAMAGED),
        message("java_start_failed", DEFAULT_JAVA_START_FAILED),
      )
    }
  }
}
