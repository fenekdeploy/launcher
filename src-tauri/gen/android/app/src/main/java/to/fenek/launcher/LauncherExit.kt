package to.fenek.launcher

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import android.os.Process
import to.fenek.launcher.game.GameExit
import java.io.File
import java.io.InputStream

// Why Android ended the launcher's own process last time (stage 2): the core asks
// at the next start, for its record of a session that did not close
// (src-tauri/src/journal/system.rs). Android's reason, signal and native frame files as
// for a game (GameExit), the main thread's frames of an ANR from its trace, and the class
// and frames of a crash in the app's Kotlin or Java code, which the handler below keeps.
// Only class, method and file names leave here: never a message, a path or an address.
object LauncherExit {
  private const val CRASH_FILE = "launcher-crash.txt"
  private const val MAX_FRAMES = 30
  private const val MAX_CAUSES = 4
  private const val MAX_TRACE = 4 * 1024 * 1024
  private val NAME = Regex("^[A-Za-z0-9_$.<>-]{1,200}$")
  private val AT = Regex("^\\s+at ([A-Za-z0-9_$.<>-]{1,200})\\(")

  class Found(
    val exit: GameExit.Found,
    val javaFrames: List<String>,
    val exception: String?,
  )

  @Volatile private var installed = false

  // Keeps a crash in the app's own code for the next start, then lets Android end the
  // app as before. Installed once per process so recreating MainActivity never chains
  // duplicate handlers.
  fun keepCrashes(context: Context) {
    synchronized(this) {
      if (installed) return
      installed = true
    }
    val file = File(context.applicationContext.filesDir, CRASH_FILE)
    val previous = Thread.getDefaultUncaughtExceptionHandler()
    Thread.setDefaultUncaughtExceptionHandler { thread, error ->
      runCatching {
        val lines = ArrayList<String>()
        lines.add("pid ${Process.myPid()}")
        var cause: Throwable? = error
        var depth = 0
        while (cause != null && depth < MAX_CAUSES) {
          lines.add("exception ${cause.javaClass.name}")
          for (frame in cause.stackTrace.take(MAX_FRAMES)) {
            lines.add("at ${frame.className}.${frame.methodName}")
          }
          val next = cause.cause
          cause = if (next === cause) null else next
          depth++
        }
        file.writeText(lines.joinToString("\n"))
      }
      previous?.uncaughtException(thread, error)
    }
  }

  fun of(context: Context, pid: Int): Found? {
    if (pid <= 1) return null
    // Before Android 11 there is no record of why a process ended: only the crash the
    // handler kept tells it, as a crash in the app's own code.
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) {
      val kept = keptCrash(File(context.filesDir, CRASH_FILE), pid) ?: return null
      return Found(GameExit.Found("crash", 0, listOf()), kept.second, kept.first)
    }
    val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
    val info =
      manager.getHistoricalProcessExitReasons(context.packageName, pid, 16).firstOrNull {
        it.pid == pid && it.realUid == Process.myUid() && it.processName == context.packageName
      } ?: return null
    val exit = GameExit.describe(info)
    return when (info.reason) {
      ApplicationExitInfo.REASON_ANR -> {
        val frames =
          runCatching { info.traceInputStream?.use { mainThread(it) } }.getOrNull().orEmpty()
        Found(exit, frames, null)
      }
      ApplicationExitInfo.REASON_CRASH -> {
        val kept = keptCrash(File(context.filesDir, CRASH_FILE), pid)
        Found(exit, kept?.second.orEmpty(), kept?.first)
      }
      else -> Found(exit, listOf(), null)
    }
  }

  // The main thread's frames in an ANR's trace: the thread starts with `"main"`, its
  // frames are `  at class.method(...)`, and a blank line ends it.
  internal fun mainThread(stream: InputStream): List<String> {
    val frames = ArrayList<String>()
    var inMain = false
    var read = 0
    stream.bufferedReader(Charsets.UTF_8).useLines { lines ->
      for (line in lines) {
        read += line.length + 1
        if (read > MAX_TRACE) break
        if (!inMain) {
          inMain = line.startsWith("\"main\"")
          continue
        }
        if (line.isBlank()) break
        val name = AT.find(line)?.groupValues?.get(1) ?: continue
        frames.add(name)
        if (frames.size >= MAX_FRAMES) break
      }
    }
    return frames
  }

  // The crash the handler kept for the process `pid`: its first exception's class and
  // frames. The file is read once.
  private fun keptCrash(file: File, pid: Int): Pair<String?, List<String>>? {
    if (!file.isFile || file.length() > 64 * 1024) return null
    val lines = runCatching { file.readLines() }.getOrNull() ?: return null
    file.delete()
    if (lines.firstOrNull() != "pid $pid") return null
    var exception: String? = null
    val frames = ArrayList<String>()
    for (line in lines.drop(1)) {
      when {
        line.startsWith("exception ") && exception == null ->
          exception = line.removePrefix("exception ").takeIf { NAME.matches(it) }
        line.startsWith("at ") && frames.size < MAX_FRAMES -> {
          val name = line.removePrefix("at ")
          frames.add(if (NAME.matches(name)) name else "?")
        }
      }
    }
    return exception to frames
  }
}
