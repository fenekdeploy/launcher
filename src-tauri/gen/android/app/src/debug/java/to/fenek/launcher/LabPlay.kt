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
// any other way, it does nothing. It takes nothing from whoever started it but the action.
object LabPlay {
  private const val TAG = "game"
  const val FILE = "lab-play"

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
    File(activity.filesDir, FILE).writeText("play\n")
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
