package to.fenek.launcher.game

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import java.io.File

// The game's own local network play on a phone: "Open to LAN" and the list of worlds on
// the same Wi-Fi. Two things of Android stand in its way:
//
// - Wi-Fi drops multicast packets to save the battery, and that is how the game finds
//   those worlds, unless an app holds a multicast lock.
// - Android 17 lets an app that targets it reach the local network only once the player
//   allows it (ACCESS_LOCAL_NETWORK), a connection to a typed local address included.
//
// Both wait until the game uses the network that way: since 1.3 it has a thread named
// "LanServerDetector" while its Multiplayer screen is open and "LanServerPinger" while a
// world is open to LAN. So nobody who plays alone or online is asked, and the lock is
// held only then. Only this process's own thread names are read. A mod can take such a
// name: that costs one question a week at most, whatever threads it starts. A refusal
// changes nothing else: single-player and servers on the internet work as before.
class GameLan(private val activity: Activity) {
  // One time in sight: its own thread, and the lock that thread alone takes and lets go,
  // so a quick stop and start never share one.
  private class Looking(val thread: HandlerThread, val handler: Handler) {
    var lock: WifiManager.MulticastLock? = null
  }

  private var looking: Looking? = null
  // Once per game, and not at every game after a refusal (LanRules.mayAsk).
  @Volatile private var asked = false

  fun start() {
    if (looking != null) return
    val started = HandlerThread("game-lan").also { it.start() }
    val now = Looking(started, Handler(started.looper))
    looking = now
    val look =
      object : Runnable {
        override fun run() {
          val inUse = LanRules.inUse(threadNames())
          hold(now, inUse)
          if (inUse) ask()
          now.handler.postDelayed(this, LOOK_MS)
        }
      }
    now.handler.postDelayed(look, LOOK_MS)
  }

  /** Out of sight: Wi-Fi saves its battery again. */
  fun stop() {
    val ending = looking ?: return
    looking = null
    // The next look is dropped; on its own thread, after a look under way.
    ending.handler.removeCallbacksAndMessages(null)
    ending.handler.post {
      hold(ending, false)
      ending.thread.quit()
    }
  }

  private fun threadNames(): Sequence<String> =
    (File("/proc/self/task").listFiles() ?: emptyArray()).asSequence().take(MOST_THREADS).mapNotNull { task ->
      try {
        File(task, "comm").readText().trim()
      } catch (e: Exception) {
        null // It ended meanwhile.
      }
    }

  private fun hold(looking: Looking, on: Boolean) {
    if (on == (looking.lock != null)) return
    try {
      if (on) {
        val wifi = activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager ?: return
        looking.lock =
          wifi.createMulticastLock("fenek:lan").apply {
            setReferenceCounted(false)
            acquire()
          }
      } else {
        val held = looking.lock
        looking.lock = null
        held?.release()
      }
      Log.i(TAG, "lan: worlds on this network ${if (on) "looked for" else "left alone"}")
    } catch (e: Exception) {
      Log.w(TAG, "lan: ${e.javaClass.simpleName}")
    }
  }

  private fun ask() {
    if (asked || Build.VERSION.SDK_INT < 37) return
    asked = true
    if (activity.checkSelfPermission(Manifest.permission.ACCESS_LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED) return
    val prefs = activity.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    if (!LanRules.mayAsk(prefs.getLong(ASKED_AT, 0L), System.currentTimeMillis())) return
    activity.runOnUiThread {
      if (activity.isFinishing || activity.isDestroyed) return@runOnUiThread
      // A week's wait starts only with a question the player really saw.
      prefs.edit().putLong(ASKED_AT, System.currentTimeMillis()).apply()
      Log.i(TAG, "lan: asking for the local network")
      activity.requestPermissions(arrayOf(Manifest.permission.ACCESS_LOCAL_NETWORK), ASK_CODE)
    }
  }

  private companion object {
    const val TAG = "game"
    const val LOOK_MS = 2_000L
    const val MOST_THREADS = 512
    const val ASK_CODE = 7_317
    const val PREFS = "game-lan"
    const val ASKED_AT = "asked_at"
  }
}

// The rule, apart from Android, so the debug checks (LanChecks) can test it.
object LanRules {
  // Linux keeps the first 15 characters of a thread's name.
  private val THREADS = setOf("LanServerDetector".take(15), "LanServerPinger".take(15))

  /** Whether the game looks for worlds on the local network or shows its own there. */
  fun inUse(names: Sequence<String>): Boolean = names.any { it in THREADS }

  /** A week between two questions; a clock moved back does not silence it for good. */
  fun mayAsk(last: Long, now: Long): Boolean = last <= 0L || now < last || now - last >= WEEK_MS

  const val WEEK_MS = 7L * 24 * 60 * 60 * 1000
}
