package to.fenek.launcher.player

import android.app.Activity
import to.fenek.launcher.MainActivity
import android.net.Uri
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.Plugin

@InvokeArg
class PlayArgs {
  lateinit var url: String
  var title: String = ""
  // The back button's name for screen readers, in the launcher's language.
  var back: String = ""
}

// The feed's player on a phone (src-tauri/src/feed/phone.rs): `play` opens our play
// page in PlayerActivity, a screen of the app's own, and answers at once. No capability
// names this plugin: only the core reaches it. An error says only its kind.
@TauriPlugin
class PlayerPlugin(private val activity: Activity) : Plugin(activity) {
  @Command
  fun play(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(PlayArgs::class.java)
      require(PlayerActivity.page(Uri.parse(args.url))) { "not a play page" }
      PlayerActivity.open(MainActivity.screen(activity), args.url, args.title.take(MAX_TITLE), args.back)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  companion object {
    private const val MAX_TITLE = 200
  }
}
