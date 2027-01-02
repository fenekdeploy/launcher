package to.fenek.launcher.push

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import androidx.core.content.ContextCompat
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import com.google.firebase.FirebaseApp
import com.google.firebase.messaging.FirebaseMessaging
import to.fenek.launcher.MainActivity

@InvokeArg
class WordsArgs {
  // Whether the player wants chat notifications (Settings).
  var on: Boolean = false
  // A friend wrote, a friend calls, a friend came by the invite link, one brought a
  // reward, and the channel's name: the launcher's own words.
  var chat: String = ""
  var call: String = ""
  var joined: String = ""
  var reward: String = ""
  var channel: String = ""
}

// The phone's side of pushes for a closed launcher (src-tauri/src/friends/push.rs). The
// Firebase project comes from the build (FCM_GOOGLE_SERVICES, app/build.gradle.kts): an
// APK built without it has no Firebase, and every command answers "off". No capability
// names this plugin, so only the core reaches it. Nothing here is logged.
@TauriPlugin
class PushPlugin(private val activity: Activity) : Plugin(activity) {
  private val prefs by lazy {
    activity.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
  }

  private fun firebase(): Boolean = FirebaseApp.getApps(activity.applicationContext).isNotEmpty()

  // The phone's token, asked of Firebase; none when the build has no Firebase.
  @Command
  fun token(invoke: Invoke) {
    if (!firebase()) {
      invoke.resolve(JSObject().put("off", true))
      return
    }
    try {
      FirebaseMessaging.getInstance().token.addOnCompleteListener { task ->
        val token = if (task.isSuccessful) task.result else null
        if (token.isNullOrEmpty()) {
          invoke.reject("no token")
        } else {
          prefs.edit().putBoolean(GIVEN, true).apply()
          invoke.resolve(JSObject().put("token", token))
        }
      }
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // Android 13 and newer show a push only once the player allows notifications. The core
  // asks once the player has a friend; Android is
  // asked once ever (the same "asked" StayPlugin keeps), while the launcher is in front.
  @Command
  fun ask(invoke: Invoke) {
    askToNotify()
    invoke.resolve()
  }

  private fun askToNotify() {
    if (Build.VERSION.SDK_INT < 33) return
    val context = activity.applicationContext
    if (ContextCompat.checkSelfPermission(context, Manifest.permission.POST_NOTIFICATIONS) ==
      PackageManager.PERMISSION_GRANTED
    ) {
      return
    }
    val asked = context.getSharedPreferences(STAY_PREFS, Context.MODE_PRIVATE)
    if (asked.getBoolean(STAY_ASKED, false)) return
    // The screen now: the plugin's own activity is gone once Android made the screen again.
    val screen = MainActivity.screen(activity)
    screen.runOnUiThread {
      if (!screen.hasWindowFocus() || asked.getBoolean(STAY_ASKED, false)) return@runOnUiThread
      asked.edit().putBoolean(STAY_ASKED, true).apply()
      screen.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), ASK_CODE)
    }
  }

  // What a push says, in the launcher's language, and whether to show it at all.
  @Command
  fun words(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(WordsArgs::class.java)
      prefs
        .edit()
        .putBoolean(ON, args.on)
        .putString(CHAT, args.chat.take(MAX_TEXT))
        .putString(CALL, args.call.take(MAX_TEXT))
        .putString(JOINED, args.joined.take(MAX_TEXT))
        .putString(REWARD, args.reward.take(MAX_TEXT))
        .putString(CHANNEL, args.channel.take(MAX_TEXT))
        .apply()
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // Signed out: the token is dropped, so the friends service's next push to it finds it
  // gone and forgets it; the next account gets a new one.
  @Command
  fun forget(invoke: Invoke) {
    val given = prefs.getBoolean(GIVEN, false)
    prefs.edit().putBoolean(ON, false).putBoolean(GIVEN, false).apply()
    // Nothing to drop (never signed in here): no call to Google at all.
    if (!given || !firebase()) {
      invoke.resolve()
      return
    }
    try {
      FirebaseMessaging.getInstance().deleteToken().addOnCompleteListener { invoke.resolve() }
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  companion object {
    const val PREFS = "push"
    const val ON = "on"
    // Whether a token was asked for since the last sign-out.
    private const val GIVEN = "given"
    const val CHAT = "chat"
    const val CALL = "call"
    const val JOINED = "joined"
    const val REWARD = "reward"
    const val CHANNEL = "channel"
    private const val MAX_TEXT = 200
    private const val STAY_PREFS = "stay"
    private const val STAY_ASKED = "asked_notifications"
    private const val ASK_CODE = 7302
  }
}
