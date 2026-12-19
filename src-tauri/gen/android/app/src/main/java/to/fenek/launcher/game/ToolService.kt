package to.fenek.launcher.game

import android.app.ActivityManager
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
      val cds = intent?.action == ACTION_CDS
      Thread({ if (cds) dump() else run() }, "tool-start").start()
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

  // The class cache's dump after a game (GameCds): the game's own Java writes the
  // archive on a thread of the host's and ends this process itself. On a background
  // priority, which the VM's threads take from this one, so the launcher and a new game
  // come first; the lowest left a weak phone's dump at more than eight minutes.
  private fun dump() {
    // The pid first, then whether a game starts (GamePlugin.start writes that first, then
    // reads the pid): a game either ends this process or this one leaves the dump for later.
    val job =
      try {
        GameCds.dumping(this, Process.myPid())
        if (GameCds.gameStartedLately(this) || gameRunning()) {
          Log.i(TAG, "class cache: a game runs, the dump waits")
          null
        } else {
          GameCds.takeDump(this)
        }
      } catch (e: Exception) {
        Log.e(TAG, "the class cache's dump is not right: ${e.javaClass.simpleName}")
        null
      }
    if (job == null) {
      endDump()
      return
    }
    val (javaHome, options, dir) = job
    Process.setThreadPriority(Process.THREAD_PRIORITY_BACKGROUND)
    Log.i(TAG, "class cache: dump started")
    val code = GameHost.start(
      javaHome.path,
      arrayOf("TMPDIR=${cacheDir.path}"),
      options.toTypedArray(),
      // The VM ends this process after the dump, before any main class.
      "GameCheck",
      arrayOf(),
      dir.path,
      dir.path,
      BuildConfig.DEBUG,
    )
    if (code != 0) {
      Log.e(TAG, "class cache: Java did not start for the dump")
      endDump()
    }
  }

  // No dump goes on: its pid file goes, then this process.
  private fun endDump() {
    try {
      GameCds.dumpPid(this)
    } catch (e: Exception) {
      Log.w(TAG, "class cache: the pid file stays, ${e.javaClass.simpleName}")
    }
    Process.killProcess(Process.myPid())
  }

  private fun gameRunning(): Boolean {
    val manager = getSystemService(ACTIVITY_SERVICE) as ActivityManager
    val name = "$packageName:game"
    return manager.runningAppProcesses.orEmpty().any { it.processName == name && it.uid == Process.myUid() }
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
    const val ACTION_CDS = "to.fenek.launcher.game.CDS"
    @Volatile private var started = false
  }
}
