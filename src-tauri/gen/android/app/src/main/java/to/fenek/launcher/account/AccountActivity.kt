package to.fenek.launcher.account

import android.annotation.SuppressLint
import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.view.View
import android.view.ViewGroup
import android.webkit.RenderProcessGoneDetail
import android.widget.FrameLayout
import android.webkit.CookieManager
import android.webkit.WebResourceRequest
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject

// The launcher account's pages on our server (on a computer, stage 6 here), in a
// screen of the app's own: Android gives the app one window, so the computer's account
// window becomes this. It loads our server's pages and Cloudflare's Turnstile only; any
// other address opens nothing. `/app/done?code=…&state=…` is never loaded: the address goes
// to the core (src-tauri/src/auth/phone.rs), which checks it again and trades the code with
// its own PKCE verifier. Nothing of the pages stays after the screen closes, as the
// computer's window is incognito: their cookies, storage and cache go.
class AccountActivity : Activity() {
  private lateinit var web: WebView
  private var origin: Uri = Uri.EMPTY
  private var answer = JSObject()
  // The core's question this screen answers as it closes.
  private var mine: Invoke? = null

  @SuppressLint("SetJavaScriptEnabled")
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val url = intent.getStringExtra(EXTRA_URL)
    val from = intent.getStringExtra(EXTRA_ORIGIN)
    mine = waiting
    waiting = null
    // Opened again by the system after the app's process ended: nobody asked.
    if (url == null || from == null || mine == null) {
      mine?.resolve(JSObject())
      mine = null
      finish()
      return
    }
    shown = this
    origin = Uri.parse(from)
    web = WebView(this)
    val ground = intent.getIntExtra(EXTRA_GROUND, 0)
    if (ground != 0) {
      web.setBackgroundColor(ground)
      window.decorView.setBackgroundColor(ground)
    }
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
      cacheMode = WebSettings.LOAD_NO_CACHE
    }
    web.webViewClient =
      object : WebViewClient() {
        override fun shouldOverrideUrlLoading(view: WebView, request: WebResourceRequest): Boolean =
          !take(request.url)

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
          // A redirect the check above did not see (a server's 30x) stops here too.
          if (!take(Uri.parse(url))) view.stopLoading()
        }

        // Android ended the pages' renderer (low memory) or it crashed: the screen closes
        // as if left, instead of Android ending the whole app with it.
        override fun onRenderProcessGone(view: WebView, detail: RenderProcessGoneDetail): Boolean {
          finish()
          return true
        }
      }
    // In a frame that keeps clear of the bars: a web view draws its page under its own
    // padding, so the frame takes it.
    val frame = FrameLayout(this)
    frame.addView(web, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
    setContentView(frame)
    // Clear of the status bar, the navigation bar and the keyboard, as the launcher.
    ViewCompat.setOnApplyWindowInsetsListener(frame) { view, insets ->
      val clear =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or
            WindowInsetsCompat.Type.displayCutout() or
            WindowInsetsCompat.Type.ime(),
        )
      view.setPadding(clear.left, clear.top, clear.right, clear.bottom)
      WindowInsetsCompat.CONSUMED
    }
    // Back on Android 13 and newer comes as a back callback, not onBackPressed(), under
    // predictive back: without its own callback the system closes the screen instead of
    // stepping back inside the account WebView.
    if (Build.VERSION.SDK_INT >= 33) {
      onBackInvokedDispatcher.registerOnBackInvokedCallback(
        android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT,
      ) {
        if (this::web.isInitialized && web.canGoBack()) web.goBack() else finish()
      }
    }
    web.loadUrl(url)
  }

  // Whether `url` may load. The finished pages close the screen with the address for the
  // core; browser handoff closes the screen with its mode; the deleted page loads and is noted.
  private fun take(url: Uri): Boolean {
    if (url.scheme == "about") return true
    val ours = url.scheme == origin.scheme && url.host == origin.host && url.port == origin.port
    if (ours && url.path == DONE_PATH) {
      answer = JSObject().put("done", url.toString())
      finish()
      return false
    }
    if (ours && url.path == HANDOFF_PATH) {
      val mode = url.getQueryParameter("go")
      if (mode == "google" || mode == "discord" || mode == "passkey") {
        answer = JSObject().put("handoff", mode)
        finish()
        return false
      }
    }
    if (ours && url.path == DELETED_PATH) answer = JSObject().put("deleted", true)
    return ours || url.scheme == "https" && url.host == TURNSTILE
  }

  @Deprecated("The back gesture goes back a page, then leaves.")
  override fun onBackPressed() {
    if (this::web.isInitialized && web.canGoBack()) web.goBack() else super.onBackPressed()
  }

  override fun onDestroy() {
    if (shown === this) shown = null
    if (this::web.isInitialized) forgetPages()
    mine?.resolve(answer)
    mine = null
    super.onDestroy()
  }

  // What the pages left: their cookies, their storage, the cache and the history.
  private fun forgetPages() {
    val cookies = CookieManager.getInstance()
    val port = if (origin.port > 0) ":${origin.port}" else ""
    for (site in listOf("${origin.scheme}://${origin.host}$port", "https://$TURNSTILE")) {
      val url = Uri.parse(site)
      cookies.getCookie(site)?.split(";")?.forEach { pair ->
        val name = pair.substringBefore('=').trim()
        if (name.isNotEmpty()) forgetCookie(cookies, url, name)
      }
      WebStorage.getInstance().deleteOrigin(site)
    }
    cookies.flush()
    web.clearHistory()
    // LOAD_NO_CACHE keeps sign-in pages off disk; clearing disk cache here would wipe
    // the process-wide WebView cache shared with the main launcher screen.
    web.clearCache(false)
    web.clearFormData()
    web.visibility = View.GONE
    (web.parent as? ViewGroup)?.removeView(web)
    web.destroy()
  }

  // A delete takes only when it names the cookie as it was set: a __Host- or __Secure-
  // cookie needs Secure and Path=/, one set for a domain needs that domain. The cookie
  // string names neither, so every way it could have been set is deleted.
  private fun forgetCookie(cookies: CookieManager, url: Uri, name: String) {
    val site = url.toString()
    val secure = if (url.scheme == "https") "; Secure" else ""
    val gone = "$name=; Max-Age=0"
    cookies.setCookie(site, gone)
    cookies.setCookie(site, "$gone; Path=/$secure")
    if (name.startsWith("__Host-")) return
    val labels = (url.host ?: return).split('.')
    for (from in 0..labels.size - 2) {
      val domain = labels.drop(from).joinToString(".")
      cookies.setCookie(site, "$gone; Domain=$domain; Path=/$secure")
    }
  }

  companion object {
    private const val EXTRA_URL = "url"
    private const val EXTRA_ORIGIN = "origin"
    private const val EXTRA_GROUND = "ground"
    private const val DONE_PATH = "/app/done"
    private const val HANDOFF_PATH = "/browser-handoff"
    private const val DELETED_PATH = "/app/deleted"
    private const val TURNSTILE = "challenges.cloudflare.com"

    // The core's question until its screen is made; touched on the main thread only.
    private var waiting: Invoke? = null
    // The screen open now, to close it when another sign-in starts; cleared as it ends.
    @SuppressLint("StaticFieldLeak") private var shown: AccountActivity? = null

    fun open(from: Activity, invoke: Invoke, url: String, origin: String, ground: Int) {
      from.runOnUiThread {
        // One sign-in at a time: the screen open now closes and answers that it was left.
        shown?.finish()
        waiting?.resolve(JSObject())
        waiting = invoke
        val intent =
          Intent(from, AccountActivity::class.java)
            .putExtra(EXTRA_URL, url)
            .putExtra(EXTRA_ORIGIN, origin)
            .putExtra(EXTRA_GROUND, ground)
        from.startActivity(intent)
      }
    }
  }
}
