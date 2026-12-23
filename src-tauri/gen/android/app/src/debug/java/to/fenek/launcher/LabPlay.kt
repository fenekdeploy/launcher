package to.fenek.launcher

import android.app.Activity
import android.provider.Settings
import android.util.Log
import java.io.File

// Firebase Test Lab's Game Loop (.github/test-lab/run.mjs) starts the debug APK's
// launcher through the alias TestLoop (src/debug/AndroidManifest.xml). On Test Lab's own
// phones, which say so in a system setting that apps cannot write, it leaves the file
// `files/lab-play` for the launcher's core, which then plays a real Minecraft version into
// a world by itself (commands/lab_play.rs, src/app/labPlay.ts). Anywhere else, and started
// any other way, it does nothing. It takes nothing from whoever started it but the action and Test Lab's scenario number.
object LabPlay {
  private const val TAG = "game"
  const val FILE = "lab-play"
  // Left for GameActivity: the game's Java compiles with its quick compiler alone.
  const val QUICK_JIT = "lab-quick-jit"
  // Left for GameActivity: every game starts with no kept shader translations.
  const val COLD = "lab-cold"
  // Left for GameActivity: texture updates go to the driver as they come, even where the
  // rules send them through rows of 64 pixels.
  const val DIRECT_UPLOADS = "lab-direct-uploads"

  @JvmStatic
  fun take(activity: Activity) {
    if (activity.componentName.className != "${activity.packageName}.TestLoop") return
    if (activity.intent?.action != "com.google.intent.action.TEST_LOOP") return
    val testLab =
      Settings.System.getString(activity.contentResolver, "firebase.test.lab") == "true"
    Log.i(TAG, "lab play: started for Test Lab, ${if (testLab) "on" else "not on"} its phone")
    // The WebView's own version: the launcher's page needs Chrome 64 or newer (vite.config.ts).
    val webView = android.webkit.WebView.getCurrentWebViewPackage()
    Log.i(TAG, "lab play: webview ${webView?.packageName ?: "none"} ${webView?.versionName ?: "unknown"}")
    if (!testLab) return
    // The scenario (run.mjs, the manifest's test loops), one bit a try: +1 the nearest view,
    // to tell the phone's drawing from the work of the world around it; +2 Java's quick
    // compiler alone (GameActivity reads QUICK_JIT); +4 the game started twice, the second
    // start measured as a player's next game; +8 every start with no kept shader
    // translations (GameActivity reads COLD); +16 the newest game the lab knows instead of
    // 1.21.4; +32 texture updates sent as they come on a phone whose rules send them
    // through rows of 64 pixels (GameActivity reads DIRECT_UPLOADS);
    // +64 the world caught up the game's own way on a phone whose rules limit it. The
    // launcher's core reads the words after "play"
    // (commands/lab_play.rs). Anything else plays as a player would.
    val tries = ((activity.intent?.getIntExtra("scenario", 1) ?: 1) - 1).takeIf { it in 0..127 } ?: 0
    val words =
      listOfNotNull(
        "play",
        "near".takeIf { tries and 1 != 0 },
        "twice".takeIf { tries and 4 != 0 },
        "latest".takeIf { tries and 16 != 0 },
        "steps".takeIf { tries and 64 != 0 },
      )
    File(activity.filesDir, FILE).writeText(words.joinToString(" ") + "\n")
    File(activity.filesDir, QUICK_JIT).let { if (tries and 2 != 0) it.writeText("quick\n") else it.delete() }
    File(activity.filesDir, COLD).let { if (tries and 8 != 0) it.writeText("cold\n") else it.delete() }
    File(activity.filesDir, DIRECT_UPLOADS).let { if (tries and 32 != 0) it.writeText("direct\n") else it.delete() }
    // Statistics off before the launcher's core starts: Test Lab's phones are not players'.
    activity.filesDir.parentFile?.let { dir ->
      File(dir, "install-choices.json").writeText("{\"schemaVersion\":1,\"stats\":false}")
    }
    // Nobody answers the touch controls' first questions on Test Lab: their window would stay
    // over the world and take the focus for the whole run, so the lab would measure it
    // (TouchControls' TOUR_PREFS and WIZARD).
    activity
      .getSharedPreferences("touch-controls", android.content.Context.MODE_PRIVATE)
      .edit()
      .putBoolean("wizard", true)
      .commit()
  }
}
