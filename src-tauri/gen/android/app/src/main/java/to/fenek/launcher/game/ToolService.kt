package to.fenek.launcher.game

import android.app.Service
import android.content.Intent
import android.os.IBinder
import android.os.Process
import android.util.Log
import to.fenek.launcher.BuildConfig
import java.io.File

// The app's `:tool` process (AndroidManifest.xml): runs one step of a mod loader's
// installer (ToolLaunch, stage 13) on the app's own Java, as a computer runs
// `java -cp … Main args`. The game host starts the VM (one a process) and writes the
// step's output and exit code into the run's folder, as for the game; the process ends
// with the step. The core follows the folder and ends the process if it must.
class ToolService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    if (!started) {
      started = true
      Thread({ run() }, "tool-start").start()
    }
    // Never started again by the system: a step the system ended is the core's to see.
    return START_NOT_STICKY
  }

  private fun run() {
    val tool =
      try {
        ToolLaunch.take(this)
      } catch (e: Exception) {
        Log.e(TAG, "the step is not right: ${e.javaClass.simpleName}")
        null
      }
    if (tool == null) {
      Process.killProcess(Process.myPid())
      return
    }
    written(File(tool.run, "game.pid"), "${Process.myPid()}\n")
    val files =
      try {
        GameFiles.prepare(this)
      } catch (e: Exception) {
        Log.e(TAG, "the game's files are not right: ${e.javaClass.simpleName}")
        null
      }
    if (files == null) {
      fail(tool, tool.filesDamaged)
      return
    }
    val home = File(filesDir, "game-home").apply { mkdirs() }
    val options = listOf(
      "-Xmx${tool.memoryMib}m",
      "-Djava.class.path=${tool.classpath.joinToString(":")}",
      "-Djava.io.tmpdir=${cacheDir.path}",
      "-Duser.home=${home.path}",
      "-Djava.awt.headless=true",
      "-XX:-UsePerfData",
      "-XX:+DisableAttachMechanism",
      // A step is a short program on one thread mostly, as the `java` launcher would
      // pick for a small machine: no concurrent collector's threads.
      "-XX:+UseSerialGC",
    ) + (
      // The phone lab's builds say how the heap and the VM's pauses go.
      if (BuildConfig.DEBUG) listOf("-Xlog:gc*=info,safepoint=info:stderr") else listOf()
    )
    val code = GameHost.start(
      File(files, "jre").path,
      arrayOf("HOME=${home.path}", "TMPDIR=${cacheDir.path}"),
      options.toTypedArray(),
      tool.main,
      tool.args.toTypedArray(),
      tool.dir.path,
      tool.run.path,
      BuildConfig.DEBUG,
    )
    if (code != 0) fail(tool, tool.javaStartFailed)
  }

  private fun fail(tool: ToolLaunch, why: String) {
    written(File(tool.run, "game.out"), "$why\n")
    written(File(tool.run, "game.exit"), "2\n")
    Process.killProcess(Process.myPid())
  }

  private fun written(file: File, text: String) {
    try {
      val part = File(file.path + ".part")
      part.writeText(text)
      part.renameTo(file)
    } catch (e: java.io.IOException) {
      Log.e(TAG, "the run's folder cannot be written")
    }
  }

  companion object {
    private const val TAG = "tool"
    @Volatile private var started = false
  }
}
