package to.fenek.launcher

import android.app.Activity
import android.content.res.Configuration
import android.os.Build
import android.os.Bundle
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import android.view.View
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import kotlin.math.roundToInt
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
    // Before the plugins read the screen's links (GamePlugin), which may happen in it.
    restored = savedInstanceState != null
    super.onCreate(savedInstanceState)
    now = java.lang.ref.WeakReference(this)
    leftForGame = false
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
    fitStatusBar()
    keepStatusBar(content)
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val low = lowScreen()
      val bars =
        if (low) WindowInsetsCompat.Type.tappableElement()
        else WindowInsetsCompat.Type.systemBars()
      val cutout = WindowInsetsCompat.Type.displayCutout()
      val clear = insets.getInsets(bars or cutout or WindowInsetsCompat.Type.ime())
      // The hidden status bar still counts as tappable, and older Androids keep its room in
      // every inset: on a low screen only a camera cutout holds the page from the top,
      // unless the status bar came back with the keyboard.
      val typing = insets.isVisible(WindowInsetsCompat.Type.ime())
      if (low && typing && barReturns) barBack = true
      val top = if (low && !barBack) insets.getInsets(cutout).top else clear.top
      if (low && barBack && !typing) hideBarAgain(view)
      view.setPadding(clear.left, top, clear.right, clear.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }

  // On its side a phone is low: the status bar steps aside (a swipe from the top brings it
  // back), and the page goes under the thin gesture line; the three navigation buttons keep
  // their room. The same screens as the page's own rule (src/lib/phoneScreen.ts).
  private fun lowScreen(): Boolean =
    resources.configuration.run { screenHeightDp <= 500 && screenWidthDp in 601..1000 }

  private fun fitStatusBar() {
    WindowCompat.getInsetsController(window, window.decorView).run {
      systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
      if (lowScreen()) {
        hide(WindowInsetsCompat.Type.statusBars())
      } else {
        show(WindowInsetsCompat.Type.statusBars())
      }
    }
  }

  // The status bar stands over a low screen although it was asked to hide.
  private var barBack = false

  // This phone brings the bar back with its keyboard: told once, it then holds for every
  // keyboard, because the system does not always tell when the bar goes and comes later.
  private var barReturns = false

  // Android before 11 brings the hidden status bar back when the keyboard opens and leaves
  // it over the page's top. The page then makes room for it, and it is hidden again once
  // the keyboard is gone.
  @Suppress("DEPRECATION")
  private fun keepStatusBar(content: View) {
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) return
    window.decorView.setOnSystemUiVisibilityChangeListener { shown ->
      barBack = lowScreen() && shown and View.SYSTEM_UI_FLAG_FULLSCREEN == 0
      if (barBack) barReturns = true
      ViewCompat.requestApplyInsets(content)
    }
  }

  private var hidingAgain = false

  // The window still counts as asking for a hidden bar, so asking once more changes nothing:
  // the wish is taken back first and made anew after the frames in between.
  private fun hideBarAgain(view: View) {
    if (hidingAgain) return
    hidingAgain = true
    WindowCompat.getInsetsController(window, window.decorView)
      .show(WindowInsetsCompat.Type.statusBars())
    view.postDelayed({
      hidingAgain = false
      fitStatusBar()
      barBack = false
      ViewCompat.requestApplyInsets(view)
    }, 100)
  }

  // A turn keeps this screen (configChanges in the manifest).
  override fun onConfigurationChanged(newConfig: Configuration) {
    super.onConfigurationChanged(newConfig)
    fitStatusBar()
    ViewCompat.requestApplyInsets(findViewById(android.R.id.content))
    page?.let(::fitText)
  }

  // The page's words follow the phone's font size up to 130 %: at Android's largest, 200 %,
  // tabs ran over each other and names broke every two letters.
  private fun fitText(web: WebView) {
    web.settings.textZoom =
      (resources.configuration.fontScale * 100).roundToInt().coerceAtMost(MAX_TEXT_ZOOM)
  }

  // The page on this screen, made by the window library (again after a renderer ended).
  private var page: WebView? = null

  override fun onWebViewCreate(webView: WebView) {
    super.onWebViewCreate(webView)
    page = webView
    fitText(webView)
  }

  // Told before `super`, which makes the web view's side forget this screen: from then on
  // a call from the core to the Kotlin side would end the kept process. A turn of the
  // phone keeps the screen for the one that follows.
  override fun onDestroy() {
    if (!isChangingConfigurations) StayPlugin.screen(false)
    if (now?.get() === this) now = null
    super.onDestroy()
    // The window library never ends its web view, so a screen closed for a game would keep
    // its page and renderer bound; this one is ended here. A call the core still makes to
    // it is refused by the web view with a warning, never a crash.
    if (closedForGame) {
      page?.let { web ->
        (web.parent as? android.view.ViewGroup)?.removeView(web)
        web.stopLoading()
        web.destroy()
        android.util.Log.i("game", "launcher screen: page ended")
      }
      page = null
    }
  }

  // Set when this screen closes for a game, never for a turn of the phone.
  private var closedForGame = false

  // Whether Android made this screen again from its saved state (a turn, a change of the
  // phone's settings): the links of its intent were read by the screen before it.
  var restored = false
    private set

  // Back in sight while a game runs, by any way at all (the recent apps, the app's icon,
  // the notification, a link): Android's single task then ends the LauncherBack under
  // the game without showing it, and this screen must stay (game/GamePlugin.kt,
  // leaveLauncher).
  override fun onRestart() {
    super.onRestart()
    LauncherBack.waiting = false
  }

  // The same, for a screen that was never stopped: a link or the app's icon in the first
  // moments of a game's start, or beside the game in split screen, comes as a new intent
  // with no restart, and the LauncherBack under the game is gone as well.
  override fun onNewIntent(intent: android.content.Intent) {
    LauncherBack.waiting = false
    super.onNewIntent(intent)
  }

  // Closes this screen while a game plays (game/GamePlugin.kt, leaveLauncher): its renderer
  // first stops being one Android keeps, then the screen and its web view end.
  fun closeForGame() {
    closedForGame = true
    leftForGame = true
    page?.setRendererPriorityPolicy(WebView.RENDERER_PRIORITY_WAIVED, true)
    finish()
  }

  companion object {
    private const val MAX_TEXT_ZOOM = 130

    @Volatile private var now: java.lang.ref.WeakReference<MainActivity>? = null

    // Whether this screen was closed for a game (game/GamePlugin.kt, leaveLauncher), so
    // LauncherBack opens it again when the launcher's task comes back; a screen made since
    // says it no longer is.
    @Volatile var leftForGame = false

    // The launcher's screen now. The app's plugins are made once a process, with the
    // first screen: after the player swiped it away and opened the launcher again in a
    // kept process (a game, a call), that one is gone, and a screen started from it
    // (the account's pages, a share, the game) may not open.
    fun screen(first: Activity): Activity =
      now?.get()?.takeUnless { it.isFinishing || it.isDestroyed } ?: first
  }
}
