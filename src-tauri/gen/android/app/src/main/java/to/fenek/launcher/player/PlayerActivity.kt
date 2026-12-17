package to.fenek.launcher.player

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.RenderProcessGoneDetail
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.FrameLayout
import android.widget.ImageButton
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.core.view.WindowInsetsCompat

// The feed's videos and streams on a phone (src-tauri/src/feed/phone.rs). A computer
// plays them in a window of its own; Android gives the app one window, and a second
// window of the window library took the launcher's own screen: the launcher's page was
// gone behind the player, with no way back to it, and a launcher opened again after the
// app was swiped away stayed an empty dark green screen. So the player is
// a screen of the app's own, and back closes it.
//
// It shows our play page (feed.lapi.sh/play/…) and the embedded players it frames, as the
// computer's player window does (`navigation_allowed` in src-tauri/src/feed/player.rs);
// the providers' own pages open in the browser, anything else opens nothing. A round back
// button over the video's corner closes it too; a player's own
// full screen covers it, and back leaves that first. Nothing of
// the pages stays after the screen closes, as the computer's window is incognito.
class PlayerActivity : Activity() {
  private lateinit var web: WebView
  private lateinit var root: FrameLayout
  // A player's full-screen view (its own button), over the page until it leaves.
  private var full: View? = null
  private var fullDone: WebChromeClient.CustomViewCallback? = null

  @SuppressLint("SetJavaScriptEnabled")
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val url = intent.getStringExtra(EXTRA_URL)?.let(Uri::parse)
    // Opened again by the system after the app's process ended: nothing to play.
    if (url == null || !page(url)) {
      finish()
      return
    }
    shown?.finish()
    shown = this
    title = intent.getStringExtra(EXTRA_TITLE).orEmpty()
    window.decorView.setBackgroundColor(Color.BLACK)
    // Light icons on the black: a light system theme would draw them black on black.
    bars().apply {
      isAppearanceLightStatusBars = false
      isAppearanceLightNavigationBars = false
    }
    root = FrameLayout(this)
    root.setBackgroundColor(Color.BLACK)
    web = WebView(this)
    web.setBackgroundColor(Color.BLACK)
    web.settings.apply {
      javaScriptEnabled = true
      domStorageEnabled = true
      allowFileAccess = false
      allowContentAccess = false
      javaScriptCanOpenWindowsAutomatically = false
      mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
      setSupportMultipleWindows(false)
      setGeolocationEnabled(false)
      saveFormData = false
      // The play page asks for autoplay, as the computer's window plays at once.
      mediaPlaybackRequiresUserGesture = false
    }
    web.webViewClient =
      object : WebViewClient() {
        // Android ended the player's renderer or it crashed: the player closes, instead of
        // Android ending the whole app with it.
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
          finish()
          return true
        }

        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean {
          val to = request.url
          if (allowed(to)) return false
          // "Open in the browser" and the players' own links.
          if (request.isForMainFrame || request.hasGesture()) browse(to)
          return true
        }
      }
    web.webChromeClient =
      object : WebChromeClient() {
        override fun onShowCustomView(view: View, callback: CustomViewCallback) {
          leaveFull()
          full = view
          fullDone = callback
          root.addView(view, ViewGroup.LayoutParams(-1, -1))
          // A video's own full screen has the whole screen, the bars come back on a swipe.
          bars().apply {
            systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            hide(WindowInsetsCompat.Type.systemBars())
          }
        }

        override fun onHideCustomView() {
          leaveFull()
        }
      }
    root.addView(web, ViewGroup.LayoutParams(-1, -1))
    root.addView(backButton(intent.getStringExtra(EXTRA_BACK).orEmpty()))
    setContentView(root)
    // Clear of the status bar, the navigation bar and a camera cutout.
    ViewCompat.setOnApplyWindowInsetsListener(root) { view, insets ->
      val clear =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or WindowInsetsCompat.Type.displayCutout(),
        )
      view.setPadding(clear.left, clear.top, clear.right, clear.bottom)
      WindowInsetsCompat.CONSUMED
    }
    // Back on Android 13 and newer comes as a back callback under predictive back.
    if (Build.VERSION.SDK_INT >= 33) {
      onBackInvokedDispatcher.registerOnBackInvokedCallback(
        android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
      ) {
        back()
      }
    }
    web.loadUrl(url.toString())
  }

  // 44 dp round, dark and see-through, 6 dp from the top corner on the reading side.
  private fun backButton(word: String): ImageButton {
    fun dp(v: Float) =
      TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, v, resources.displayMetrics).toInt()
    val button = ImageButton(this)
    button.setImageResource(to.fenek.launcher.R.drawable.ic_player_back)
    button.background =
      GradientDrawable().apply {
        shape = GradientDrawable.OVAL
        setColor(0x8C000000.toInt())
      }
    button.contentDescription = word.take(MAX_WORD)
    button.setOnClickListener { back() }
    val size = dp(44f)
    button.layoutParams =
      FrameLayout.LayoutParams(size, size, Gravity.TOP or Gravity.START).apply {
        marginStart = dp(6f)
        topMargin = dp(6f)
      }
    return button
  }

  // Back leaves a player's full screen first, then closes the player.
  private fun back() {
    if (full != null) {
      fullDone?.onCustomViewHidden()
      leaveFull()
    } else {
      finish()
    }
  }

  private fun bars() = WindowCompat.getInsetsController(window, window.decorView)

  private fun leaveFull() {
    if (full != null) bars().show(WindowInsetsCompat.Type.systemBars())
    full?.let { root.removeView(it) }
    full = null
    fullDone = null
  }

  @Deprecated("Back leaves the full screen, then the player.")
  override fun onBackPressed() {
    back()
  }

  // The providers' own pages, in the browser; nothing else leaves the player.
  private fun browse(url: Uri) {
    if (!plain(url) || url.host !in BROWSER_HOSTS) return
    try {
      startActivity(Intent(Intent.ACTION_VIEW, url).addCategory(Intent.CATEGORY_BROWSABLE))
    } catch (e: Exception) {
      // No browser on the phone: the link opens nothing.
    }
  }

  override fun onPause() {
    super.onPause()
    if (this::web.isInitialized) web.onPause()
  }

  override fun onResume() {
    super.onResume()
    if (this::web.isInitialized) web.onResume()
  }

  override fun onDestroy() {
    if (shown === this) shown = null
    if (this::web.isInitialized) forgetPages()
    super.onDestroy()
  }

  // What the pages left: their cookies, their storage and the history.
  private fun forgetPages() {
    leaveFull()
    val cookies = CookieManager.getInstance()
    for (host in FRAME_HOSTS + PLAY_HOST) {
      val site = "https://$host"
      cookies.getCookie(site)?.split(";")?.forEach { pair ->
        val name = pair.substringBefore('=').trim()
        if (name.isNotEmpty()) {
          cookies.setCookie(site, "$name=; Max-Age=0")
          cookies.setCookie(site, "$name=; Max-Age=0; Path=/; Secure")
        }
      }
      WebStorage.getInstance().deleteOrigin(site)
    }
    cookies.flush()
    web.stopLoading()
    web.clearHistory()
    web.visibility = View.GONE
    root.removeView(web)
    web.destroy()
  }

  companion object {
    private const val EXTRA_URL = "url"
    private const val EXTRA_TITLE = "title"
    private const val EXTRA_BACK = "back"
    private const val MAX_WORD = 60
    private const val PLAY_HOST = "feed.lapi.sh"
    private val FRAME_HOSTS = listOf("www.youtube-nocookie.com", "player.twitch.tv")
    private val BROWSER_HOSTS =
      setOf("www.youtube.com", "youtube.com", "m.youtube.com", "youtu.be", "www.twitch.tv", "twitch.tv", "m.twitch.tv")
    private val VIDEO = Regex("[A-Za-z0-9_-]{11}")
    private val LOGIN = Regex("[a-z0-9_]{3,25}")

    // The player open now, to close it when another video starts; cleared as it ends.
    @SuppressLint("StaticFieldLeak") private var shown: PlayerActivity? = null

    private fun plain(url: Uri): Boolean =
      url.scheme == "https" && url.port == -1 && url.userInfo == null

    // A play page of ours: the only address the player opens on.
    fun page(url: Uri): Boolean {
      if (!plain(url) || url.host != PLAY_HOST) return false
      val path = url.path ?: return false
      return path.removePrefix("/play/yt/").let { it != path && VIDEO.matches(it) } ||
        path.removePrefix("/play/twitch/").let { it != path && LOGIN.matches(it) }
    }

    // Where the player may go: our play pages and the embedded players they frame.
    fun allowed(url: Uri): Boolean {
      if (url.scheme == "about") return url.schemeSpecificPart == "blank" || url.schemeSpecificPart == "srcdoc"
      if (page(url)) return true
      if (!plain(url)) return false
      return when (url.host) {
        "www.youtube-nocookie.com" -> url.path.orEmpty().startsWith("/embed/")
        "player.twitch.tv" -> true
        else -> false
      }
    }

    fun open(from: Activity, url: String, title: String, back: String) {
      from.runOnUiThread {
        val intent =
          Intent(from, PlayerActivity::class.java)
            .putExtra(EXTRA_URL, url)
            .putExtra(EXTRA_TITLE, title)
            .putExtra(EXTRA_BACK, back)
        from.startActivity(intent)
      }
    }
  }
}
