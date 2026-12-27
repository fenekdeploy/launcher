package to.fenek.launcher.game

import android.content.Context
import android.os.Build
import android.os.FileObserver
import android.os.SystemClock
import java.io.File
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONObject

// Why Android ended a game or tool process that left no exit code (stage 10,
// GameExit), told through the run's folder: the core puts the process's pid in `exit-ask`
// (src-tauri/src/launch/android.rs, exit_reason) and this answers with `exit-reason.json`.
// Not a command of the plugin: those go through the launcher's screen, and Android mostly
// ends a game while the player is elsewhere and the launcher has none.
object GameEnd {
  private const val ASK = "exit-ask"
  private const val ANSWER = "exit-reason.json"

  // How long Android may take to record a process's end.
  private const val WAIT_MS = 8_000L
  private const val AGAIN_MS = 250L

  // One per process (`:game`, `:tool`): kept here, as Android drops one nobody holds.
  private val watches = HashMap<String, FileObserver>()

  // Answers for the run of `launch` (the core's PhoneLaunch or ToolLaunch) that `process`
  // is about to take, from now until the next one.
  @Synchronized
  fun follow(context: Context, process: String, launch: String) {
    watches.remove(process)?.stopWatching()
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
    // A game starts without this too: its end then has no reason.
    runCatching {
      val run = File(JSONObject(launch).getString("run"))
      val app = context.applicationContext
      val watch =
        object : FileObserver(run, FileObserver.MOVED_TO) {
          override fun onEvent(event: Int, path: String?) {
            if (path == ASK) thread(name = "game-end", isDaemon = true) { answer(app, run) }
          }
        }
      watch.startWatching()
      watches[process] = watch
    }
  }

  private fun answer(context: Context, run: File) {
    // Nothing here may end the launcher's process: without an answer the cause is unknown.
    runCatching {
      val pid = File(run, ASK).readText().trim().toInt()
      val until = SystemClock.elapsedRealtime() + WAIT_MS
      while (true) {
        val found = GameExit.of(context, pid)
        if (found != null && found.reason != "unknown") {
          RunFile.now(File(run, ANSWER), json(found))
          return
        }
        if (SystemClock.elapsedRealtime() > until) return
        Thread.sleep(AGAIN_MS)
      }
    }
  }

  private fun json(found: GameExit.Found): String =
    JSONObject()
      .put("reason", found.reason)
      .put("signal", found.signal)
      .put("frames", JSONArray(found.frames))
      .put("pssMib", found.pssMib)
      .put("rssMib", found.rssMib)
      .put("importance", found.importance)
      .toString()
}
