package to.fenek.launcher

import android.app.Activity
import android.os.Bundle
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import android.view.View
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import to.fenek.launcher.stay.StayPlugin

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // A crash in the app's own code is kept for the next start's record.
    LauncherExit.keepCrashes(applicationContext)
    // Firebase Test Lab's Game Loop: the debug build plays a game by itself on Test Lab's
    // phones (LabPlay in src/debug). A release build has no such class.
    if (BuildConfig.DEBUG) {
      try {
        Class.forName("to.fenek.launcher.LabPlay")
          .getMethod("take", android.app.Activity::class.java)
          .invoke(null, this)
      } catch (e: ReflectiveOperationException) {
        android.util.Log.w("game", "lab play: not taken")
      }
    }
    // Light icons on the rail's dark green, which also fills the bars' strips.
    val bars = SystemBarStyle.dark(getColor(R.color.system_bars))
    enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
    super.onCreate(savedInstanceState)
    now = java.lang.ref.WeakReference(this)
    // Back steps back in the page (its screens and windows keep one history entry while
    // open, src/app/useBackCloses.ts), then leaves. Tauri's own Back follows only the
    // process's first screen and its first page: a screen made again (a kept process, a
    // renderer that ended) closed the launcher at the first Back.
    onBackPressedDispatcher.addCallback(
      this,
      object : OnBackPressedCallback(true) {
        override fun handleOnBackPressed() {
          val web = page
          if (web != null && web.canGoBack()) {
            web.goBack()
          } else {
            isEnabled = false
            onBackPressedDispatcher.onBackPressed()
            isEnabled = true
          }
        }
      },
    )
    // A screen again, for a process that was kept without one.
    StayPlugin.screen(true)
    // The interface stays clear of the status bar, the navigation bar, a camera cutout
    // and the keyboard: the page gets the space between them, as on a computer.
    val content = findViewById<View>(android.R.id.content)
    content.setBackgroundColor(getColor(R.color.system_bars))
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val clear =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or
            WindowInsetsCompat.Type.displayCutout() or
            WindowInsetsCompat.Type.ime(),
        )
      view.setPadding(clear.left, clear.top, clear.right, clear.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  // The page on this screen, made by the window library (again after a renderer ended).
  private var page: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    page = webView
  }

  // Told before `super`, which makes the web view's side forget this screen: from then on
  // a call from the core to the Kotlin side would end the kept process. A turn of the
  // phone keeps the screen for the one that follows.
  override fun onDestroy() {
    if (!isChangingConfigurations) StayPlugin.screen(false)
    if (now?.get() === this) now = null
    super.onDestroy()
  }

  companion object {
    @Volatile private var now: java.lang.ref.WeakReference<MainActivity>? = null

    // The launcher's screen now. The app's plugins are made once a process, with the
    // first screen: after the player swiped it away and opened the launcher again in a
    // kept process (a game, a call), that one is gone, and a screen started from it
    // (the account's pages, a share, the game) may not open.
    fun screen(first: Activity): Activity =
      now?.get()?.takeUnless { it.isFinishing || it.isDestroyed } ?: first
  }
}
