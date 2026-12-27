package to.fenek.launcher.stay

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Channel
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import to.fenek.launcher.MainActivity

@InvokeArg
class StayArgs {
  // What the notification says; none when nothing keeps the launcher any more.
  var line: String? = null
  // The notification channel's name, in the launcher's language.
  var channel: String = ""
  // Whether a voice call is active and needs microphone access in the background.
  var microphone: Boolean = false
}

@InvokeArg
class ScreenArgs {
  // Where the core hears that the launcher's screen went or came back.
  lateinit var channel: Channel
}

// The launcher kept while it is out of sight (stage 6, src-tauri/src/stay.rs). A
// computer keeps it in the tray; a phone keeps its process with a foreground service and
// the notification Android shows for it, while the game plays (it is supervised from here),
// a world is open to friends, the launcher installs, or the player stays with friends.
// The core decides when and says the words; no capability names this plugin, so only the
// core reaches it. Nothing here is logged, and an error says only its kind.
@TauriPlugin
class StayPlugin(private val activity: Activity) : Plugin(activity) {
  // Whether one of the launcher's own screens is in front: a phone's window never says it
  // is focused, so the chats' notifications ask this instead (`stay::in_front`). The game
  // has a process of its own, so its screen does not count.
  @Volatile private var front = false

  init {
    activity.runOnUiThread {
      ProcessLifecycleOwner.get()
        .lifecycle
        .addObserver(
          object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) {
              front = true
            }

            override fun onStop(owner: LifecycleOwner) {
              front = false
            }
          },
        )
    }
  }

  @Command
  fun front(invoke: Invoke) {
    // The process's lifecycle says "stopped" 0.7 s after its last screen is. A game started
    // in that time never opens, so the launch asks for the main screen itself (`visible`).
    val screen = MainActivity.screen(activity) as? LifecycleOwner
    val visible = front && screen?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.STARTED) != false
    invoke.resolve(JSObject().put("front", front).put("visible", visible))
  }

  // Whether a call goes without the microphone's type the service could hold: Android 11
  // and newer, the microphone allowed, and the type not taken.
  @Command
  fun microphone(invoke: Invoke) {
    val could =
      Build.VERSION.SDK_INT >= 30 &&
        ContextCompat.checkSelfPermission(activity, Manifest.permission.RECORD_AUDIO) ==
        PackageManager.PERMISSION_GRANTED
    invoke.resolve(JSObject().put("missing", could && !StayService.microphone))
  }

  // The core's channel for `screen` below, given once at the start.
  @Command
  fun screen(invoke: Invoke) {
    try {
      told = invoke.parseArgs(ScreenArgs::class.java).channel
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  @Command
  fun stay(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(StayArgs::class.java)
      val context = activity.applicationContext
      val service = Intent(context, StayService::class.java)
      val line = args.line
      if (line == null) {
        context.stopService(service)
      } else {
        askToNotify(context)
        service
          .putExtra(StayService.EXTRA_LINE, line.take(MAX_TEXT))
          .putExtra(StayService.EXTRA_CHANNEL, args.channel.take(MAX_TEXT))
          .putExtra(StayService.EXTRA_MICROPHONE, args.microphone)
        // Refused while no screen of the app's is in front (Android 12 and newer): the
        // core asks again in a few seconds.
        ContextCompat.startForegroundService(context, service)
      }
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // Android 13 and newer show the notification (and the chats' ones) only once the player
  // allows it: asked once, while the launcher is in front, never over the game.
  private fun askToNotify(context: Context) {
    if (Build.VERSION.SDK_INT < 33) return
    if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
      PackageManager.PERMISSION_GRANTED
    ) {
      return
    }
    val prefs = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
    if (prefs.getBoolean(ASKED, false)) return
    // The screen now: the plugin's own activity is gone once Android made the screen again.
    val screen = MainActivity.screen(activity)
    screen.runOnUiThread {
      val inFront =
        ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.RESUMED) &&
          screen.hasWindowFocus()
      if (!inFront || prefs.getBoolean(ASKED, false)) return@runOnUiThread
      prefs.edit().putBoolean(ASKED, true).apply()
      screen.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), ASK_CODE)
    }
  }

  companion object {
    @Volatile private var told: Channel? = null

    // The launcher's screen went for good (`here` false) or a new one is there. The kept
    // process outlives its screen, and the core must not ask this side for anything
    // while there is none: the call ends the process (src-tauri/src/stay.rs). The channel
    // calls the core at once, on this thread.
    fun screen(here: Boolean) {
      try {
        told?.send(JSObject().put("here", here))
      } catch (e: Exception) {
        // The core is not listening (yet): it takes the screen as there, as at the start.
      }
    }

    private const val PREFS = "stay"
    private const val ASKED = "asked_notifications"
    private const val ASK_CODE = 7301
    private const val MAX_TEXT = 200
  }
}
