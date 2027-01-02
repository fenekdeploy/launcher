package to.fenek.launcher.game

import android.app.Activity
import android.content.ClipboardManager
import to.fenek.launcher.MainActivity
import android.app.ActivityManager
import android.content.Context
import android.content.Intent
import android.os.Handler
import android.os.LocaleList
import android.os.Looper
import android.os.Process
import android.view.accessibility.AccessibilityManager
import android.webkit.WebView
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject
import to.fenek.launcher.LauncherBack
import to.fenek.launcher.LauncherExit
import to.fenek.launcher.OldWebView
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

@InvokeArg
class StartArgs {
  lateinit var launch: String
}

@InvokeArg
class OldWebViewArgs {
  lateinit var title: String
  lateinit var body: String
  lateinit var facts: String
  lateinit var store: String
  lateinit var settings: String
  lateinit var close: String
  lateinit var tip: String
}

@InvokeArg
class TouchArgs {
  // What TouchPlan.from reads, as JSON text; a null layout is the installation's own.
  lateinit var plan: String
  var layouts: String = "[]"
}

@InvokeArg
class ExitArgs {
  var pid: Int = 0
}

// The core's way to the game screen (src-tauri/src/launch/android.rs). It runs in
// the app's main process. No capability names this plugin, so the interface cannot call
// it: only the core does, with a launch it compiled and checked.
@TauriPlugin
class GamePlugin(private val activity: Activity) : Plugin(activity) {
  // A launch no game screen took (its process ended first) goes with the app's next
  // start, and half a minute after it was kept: it carries the access token.
  override fun load(webView: WebView) {
    GameLaunch.forget(activity)
    takeFrom(activity)
  }

  // The game screen's "Invite friends" (stage 15) and its link windows
  // (GameLinkSheet) bring the launcher back with ACTION_SCREEN; the interface then asks
  // once which screen to open. Only a word of SCREENS goes across: the launcher's activity
  // is the app's entry, so any app could send the action, and all it does is open one of
  // those screens for the game that runs.
  @Volatile private var wanted: String? = null

  private fun screenOf(intent: Intent?): String? {
    if (intent?.action != ACTION_SCREEN) return null
    return intent.getStringExtra(EXTRA_SCREEN)?.takeIf { it in SCREENS }
  }

  override fun onNewIntent(intent: Intent) {
    take(intent)
  }

  // A launcher screen made again in a kept process (closed for a game on a phone short of
  // memory, MainActivity.closeForGame) gets "Invite friends", a game link or an App Link
  // as the intent it starts with, not as a new one, and the plugins are not loaded again:
  // read it there, once, and leave the rest of the intent to the other plugins.
  override fun onResume(activity: androidx.appcompat.app.AppCompatActivity) {
    val screen = MainActivity.screen(activity)
    if (screen === this.activity) return
    takeFrom(screen)
  }

  // A screen's links, read once: taken out of its intent, and never from a screen Android
  // made again from its saved state, which starts with the same intent as the one before.
  private fun takeFrom(screen: Activity) {
    if ((screen as? MainActivity)?.restored == true) return
    val intent = screen.intent ?: return
    if (take(intent)) {
      screen.intent = Intent(intent).apply {
        action = Intent.ACTION_MAIN
        data = null
        removeExtra(EXTRA_SCREEN)
      }
    }
  }

  // Whether the intent carried something for the interface.
  private fun take(intent: Intent?): Boolean {
    var took = false
    screenOf(intent)?.let { wanted = it; took = true }
    codeOf(intent)?.let { linkCode = it; took = true }
    takeOf(intent)?.let { takeLink = it; took = true }
    (playOf(intent) ?: inviteOf(intent))?.let { siteLink = it; took = true }
    return took
  }

  // A computer's sign-in code from https://oauth.lapi.sh/link?code=… (stage 6): Android
  // opens that page in the app (App Links, verified against the server's assetlinks.json).
  // Only the code goes across, and only when it looks like one; the core checks it again,
  // and the player confirms on a screen that names the computer. Nothing is decided here.
  @Volatile private var linkCode: String? = null

  private fun codeOf(intent: Intent?): String? {
    if (intent?.action != Intent.ACTION_VIEW) return null
    val uri = intent.data ?: return null
    if (uri.scheme != "https" || uri.host != LINK_HOST || uri.path != "/link") return null
    val code = uri.getQueryParameter("code") ?: return null
    return code.takeIf { it.length <= 16 && it.all { c -> c.isLetterOrDigit() || c == '-' } }
  }

  // A computer's QR code for an installation from https://fenek.to/take#…: Android
  // opens that page in the app (App Links, verified against fenek.to's assetlinks.json).
  // Only what follows `#` goes across, and only when it has the link's characters; the
  // core reads it again and the computer's player confirms. Nothing is decided here.
  @Volatile private var takeLink: String? = null

  private fun takeOf(intent: Intent?): String? {
    if (intent?.action != Intent.ACTION_VIEW) return null
    val uri = intent.data ?: return null
    if (uri.scheme != "https" || uri.host != TAKE_HOST || uri.path != "/take") return null
    val fragment = uri.encodedFragment ?: return null
    return fragment.takeIf { f ->
      f.length <= 256 && f.all { c -> c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' || c in "-_.,:[]" }
    }
  }

  // A server's page on our site, https://fenek.to/[<language>/]play/<number or name>[/<build>]
  // Android opens it in the app (App Links, as /take). It goes across as the
  // launcher's own `fenek://play/…` link, made only of the path's number or short name, a
  // build from 1 to 4 and a `from` word; the core reads it again and asks the service for
  // a name's number. The link only opens the server's screen.
  @Volatile private var siteLink: String? = null

  private fun playOf(intent: Intent?): String? {
    if (intent?.action != Intent.ACTION_VIEW) return null
    val uri = intent.data ?: return null
    if (uri.scheme != "https" || uri.host != TAKE_HOST) return null
    var parts = uri.pathSegments ?: return null
    if (parts.size > 4) return null
    if (parts.firstOrNull() != "play") {
      val lang = parts.firstOrNull() ?: return null
      if (lang.length !in 2..7 || !lang.all { c -> c in 'a'..'z' || c == '-' }) return null
      parts = parts.drop(1)
    }
    if (parts.size !in 2..3 || parts[0] != "play") return null
    val server = parts[1]
    if (server.length !in 1..40 || !server.all { c -> c in 'a'..'z' || c in '0'..'9' || c == '-' }) {
      return null
    }
    val build = parts.getOrNull(2)
    if (build != null && build !in listOf("1", "2", "3", "4")) return null
    val from = uri.getQueryParameter("from")
    val word = from?.takeIf { w -> w.length in 1..16 && w.all { c -> c in 'a'..'z' } }
    return buildString {
      append("fenek://play/").append(server)
      if (build != null) append('/').append(build)
      if (word != null) append("?from=").append(word)
    }
  }

  // A player's invite: https://fenek.to/i/<code> as an App Link, or the invite
  // page's `fenek://invite/<code>`. Only the code's eight letters and digits go across, as
  // the launcher's own link; the core reads it again and the player decides.
  private fun inviteOf(intent: Intent?): String? {
    if (intent?.action != Intent.ACTION_VIEW) return null
    val uri = intent.data ?: return null
    val parts = uri.pathSegments ?: return null
    val code = when {
      uri.scheme == "https" && uri.host == TAKE_HOST && parts.size == 2 && parts[0] == "i" -> parts[1]
      uri.scheme == "fenek" && uri.host == "invite" && parts.size == 1 -> parts[0]
      else -> return null
    }
    if (code.length != 8 || !code.all { c -> c in 'a'..'z' || c in 'A'..'Z' || c in '0'..'9' }) {
      return null
    }
    return "fenek://invite/$code"
  }

  @Command
  fun wantedSite(invoke: Invoke) {
    val link = siteLink
    siteLink = null
    invoke.resolve(JSObject().put("link", link ?: ""))
  }

  @Command
  fun wantedTake(invoke: Invoke) {
    val link = takeLink
    takeLink = null
    invoke.resolve(JSObject().put("fragment", link ?: ""))
  }

  @Command
  fun wantedLink(invoke: Invoke) {
    val code = linkCode
    linkCode = null
    invoke.resolve(JSObject().put("code", code ?: ""))
  }

  @Command
  fun wantedScreen(invoke: Invoke) {
    val screen = wanted
    wanted = null
    invoke.resolve(JSObject().put("screen", screen ?: ""))
  }


  // The launcher did what a link window asked (GameLinkSheet: a pack or a mod added from
  // the phone): back to the game screen's own task, never a new game screen.
  @Command
  fun toGame(invoke: Invoke) {
    val manager = activity.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
    val task = manager.appTasks.firstOrNull { it.taskInfo?.baseActivity?.className == GameActivity::class.java.name }
    task?.moveToFront()
    invoke.resolve(JSObject().put("shown", task != null))
  }

  @Command
  fun start(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(StartArgs::class.java)
      // The core starts one game at a time: a game process still here is a leftover.
      endLeftover(":game")
      // A class cache's dump still going (GameCds) ends: the new game comes first, and
      // the dump comes again after it. Said before the pid is read: a dump that has not
      // written its pid yet sees it and waits.
      try {
        GameCds.gameStarts(activity)
      } catch (e: java.io.IOException) {
        android.util.Log.w("game", "class cache: the game's start not written")
      }
      GameCds.dumpPid(activity)?.let { endLeftover(":tool", it) }
      val keptAt = GameLaunch.keep(activity, args.launch)
      GameEnd.follow(activity, ":game", args.launch)
      // A new game screen in a task of its own: the task of a game that ended from outside
      // (Stop in the launcher, Android's low-memory killer) is still there, and started
      // into it Android would bring back the old screen from its saved state, which the
      // game screen takes for the recent apps and closes, so the game never came.
      val screen = MainActivity.screen(activity)
      val game =
        Intent(activity, GameActivity::class.java)
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
      if (leaves(args.launch)) {
        // LauncherBack goes into the launcher's task under the game, never shown, and holds
        // it while the launcher's screen is closed: the task comes back when the game ends.
        LauncherBack.waiting = true
        screen.startActivities(arrayOf(Intent(screen, LauncherBack::class.java), game))
        leaving++
        leaveLauncher(screen, 0, leaving)
      } else {
        screen.startActivity(game)
      }
      Handler(Looper.getMainLooper()).postDelayed({ GameLaunch.forget(activity, keptAt) }, FORGET_AFTER_MS)
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // One step of a mod loader's installer (stage 13): the core's ToolLaunch, kept for
  // the `:tool` process (ToolService), which runs it and ends.
  @Command
  fun tool(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(StartArgs::class.java)
      endLeftover(":tool")
      GameLaunch.keep(activity, args.launch, ToolLaunch.NAME)
      GameEnd.follow(activity, ":tool", args.launch)
      activity.startService(Intent(activity, ToolService::class.java))
      invoke.resolve()
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // After a game: the class cache's dump that game left (GameCds), in the `:tool`
  // process. Answers whether one started: not while that process runs an installer's
  // step, nor while a new game runs (the core asks for up to a minute after the last
  // one), whose dump comes after a later game.
  @Command
  fun cds(invoke: Invoke) {
    try {
      val started = GameCds.pending(activity) && running(":tool").isEmpty() && running(":game").isEmpty() && !GameCds.gameStartedLately(activity)
      if (started) {
        activity.startService(Intent(activity, ToolService::class.java).setAction(ToolService.ACTION_CDS))
      }
      invoke.resolve(JSObject().put("started", started))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // Why Android ended the launcher's own process last time (LauncherExit): fixed
  // words, a signal, file names and Java class and method names only.
  @Command
  fun launcherExit(invoke: Invoke) {
    try {
      val args = invoke.parseArgs(ExitArgs::class.java)
      val found = LauncherExit.of(activity, args.pid)
      if (found == null) {
        invoke.resolve(JSObject().put("reason", "unknown"))
        return
      }
      val frames = JSArray()
      for (frame in found.exit.frames) frames.put(frame)
      val javaFrames = JSArray()
      for (frame in found.javaFrames) javaFrames.put(frame)
      val answer =
        JSObject()
          .put("reason", found.exit.reason)
          .put("signal", found.exit.signal)
          .put("importance", found.exit.importance)
          .put("frames", frames)
          .put("javaFrames", javaFrames)
      found.exception?.let { answer.put("exception", it) }
      invoke.resolve(answer)
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // The phone's graphics chip by OpenGL ES's name, the Android version and the phone's
  // maker and model, for a computer's "Give to the phone …?" (GameDevice).
  @Command
  fun device(invoke: Invoke) {
    try {
      val (gpu, driver) = GameDevice.words()
      invoke.resolve(
        JSObject()
          .put("gpu", gpu)
          .put("driver", driver)
          .put("android", GameDevice.android())
          .put("model", GameDevice.model())
          .put("chromebook", GameDevice.chromebook(activity))
          .put("x86", GameDevice.x86),
      )
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // What the phone's Vulkan driver offers and the system build it was read on
  // (VulkanCheck). An empty answer means the check did not finish.
  @Command
  fun vulkan(invoke: Invoke) {
    try {
      invoke.resolve(JSObject().put("answer", VulkanCheck.answer()).put("build", VulkanCheck.build()))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // The system build alone, to know whether the kept Vulkan check still holds;
  // the core marks the phone as being checked before it asks for `vulkan`.
  @Command
  fun systemBuild(invoke: Invoke) {
    try {
      invoke.resolve(JSObject().put("build", VulkanCheck.build()))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // Whether a screen reader is on (src-tauri/src/launch/onboarding.rs): touch
  // exploration is what TalkBack and the phone makers' own readers turn on. Off for sure
  // lets the core skip Minecraft's first-start accessibility screen.
  @Command
  fun screenReader(invoke: Invoke) {
    try {
      val manager = activity.getSystemService(AccessibilityManager::class.java)
      if (manager == null) {
        invoke.reject("no accessibility service")
        return
      }
      invoke.resolve(JSObject().put("on", manager.isEnabled && manager.isTouchExplorationEnabled))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // The licences of the game's libraries this APK carries, for the About screen: the
  // engine's (assets/game/licenses, one folder per part, and versions.txt) and the Java
  // runtime's (assets/game/jre/legal, one folder per module, the same text kept once).
  // The core checks the answer again (src-tauri/src/game_licenses.rs).
  @Command
  fun licenses(invoke: Invoke) {
    try {
      val parts = JSArray()
      var total = 0
      fun read(path: String): ByteArray? {
        val bytes = activity.assets.open(path).use { it.readBytes() }
        return if (bytes.size > MAX_TEXT || total + bytes.size > MAX_TOTAL) null else bytes
      }
      fun text(path: String): String? =
        read(path)?.let {
          total += it.size
          String(it, Charsets.UTF_8)
        }
      fun part(name: String, files: List<Pair<String, String>>) {
        if (files.isEmpty()) return
        val list = JSArray()
        for ((file, body) in files) list.put(JSObject().put("name", file).put("text", body))
        parts.put(JSObject().put("name", name).put("files", list))
      }
      val engine = "$GAME_ASSETS/licenses"
      for (name in activity.assets.list(engine).orEmpty().sorted()) {
        val inside = activity.assets.list("$engine/$name").orEmpty().sorted()
        part(name, inside.mapNotNull { file -> text("$engine/$name/$file")?.let { file to it } })
      }
      val legal = "$GAME_ASSETS/jre/legal"
      val seen = HashSet<String>()
      val jre = ArrayList<Pair<String, String>>()
      for (module in activity.assets.list(legal).orEmpty().sorted()) {
        for (file in activity.assets.list("$legal/$module").orEmpty().sorted()) {
          val bytes = read("$legal/$module/$file") ?: continue
          val body = String(bytes, Charsets.UTF_8)
          if (seen.add(body)) {
            total += bytes.size
            jre.add("$module/$file" to body)
          }
        }
      }
      part("openjdk", jre)
      val versions =
        runCatching { activity.assets.open("$engine/versions.txt").use { String(it.readBytes(), Charsets.UTF_8) } }
          .getOrDefault("")
      invoke.resolve(JSObject().put("versions", versions).put("parts", parts))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // The phone's WebView: its package, its name and its version.
  // The core compares the version; the page may not run at all.
  @Command
  fun webView(invoke: Invoke) {
    try {
      val (pkg, name, version) = OldWebView.current(activity) ?: return invoke.reject("none")
      invoke.resolve(JSObject().put("package", pkg).put("name", name).put("version", version))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  // The touch controls in the launcher (TouchEditor): pictures of layouts as this
  // phone's game screen places them.
  @Command
  fun touchPictures(invoke: Invoke) = touch(invoke) { screen, plan, layouts ->
    invoke.resolve(JSObject(TouchPictures.of(screen, plan, layouts).toString()))
  }

  // Layouts from elsewhere made fit for an installation's mods and its player
  // (TouchControls.received).
  @Command
  fun touchReceived(invoke: Invoke) = touch(invoke) { screen, plan, layouts ->
    val received = plan.controls(screen).received(TouchLayout.parse(layouts.getJSONObject(0).toString()))
    invoke.resolve(JSObject().put("layout", JSObject(received.json())))
  }

  // Opens the editor; answers once it is closed, whether the player kept the layout.
  @Command
  fun touchEdit(invoke: Invoke) = touch(invoke) { screen, plan, _ ->
    TouchEditorActivity.open(screen, plan) { kept -> invoke.resolve(JSObject().put("kept", kept)) }
  }

  // Where the layout for every installation is (TouchLayout.forAll).
  @Command
  fun touchForAll(invoke: Invoke) =
    invoke.resolve(JSObject().put("path", TouchLayout.forAll(activity).absolutePath))

  // The player pressed "Paste a code": only then is the system's clipboard read, and only
  // as much as a code in a message takes.
  @Command
  fun touchPaste(invoke: Invoke) {
    activity.runOnUiThread {
      val text =
        try {
          activity.getSystemService(ClipboardManager::class.java)
            ?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()
        } catch (e: RuntimeException) {
          null
        }
      invoke.resolve(JSObject().put("text", (text ?: "").take(2 * TouchLayout.MAX_CODE)))
    }
  }

  private fun touch(invoke: Invoke, then: (Activity, TouchPlan, JSONArray) -> Unit) {
    try {
      val args = invoke.parseArgs(TouchArgs::class.java)
      val plan = TouchPlan.from(activity, JSONObject(args.plan))
      val layouts = JSONArray(args.layouts)
      activity.runOnUiThread {
        try {
          then(MainActivity.screen(activity), plan, layouts)
        } catch (e: Exception) {
          refused(invoke, e)
        }
      }
    } catch (e: Exception) {
      refused(invoke, e)
    }
  }

  // Said in Android's log by the name of what went wrong and where, never its words: they
  // may hold a path or a label.
  private fun refused(invoke: Invoke, e: Exception) {
    val at = e.stackTrace.firstOrNull { it.className.startsWith("to.fenek.") }
    android.util.Log.w("game", "touch: ${invoke.command} refused, ${e.javaClass.simpleName} at ${at?.fileName}:${at?.lineNumber}")
    invoke.reject(e.javaClass.simpleName)
  }

  // The "update your phone's browser" screen over the white page, with the core's words in
  // the launcher's language. The package to open is read here again, never taken from them.
  @Command
  fun oldWebView(invoke: Invoke) {
    val args = invoke.parseArgs(OldWebViewArgs::class.java)
    val pkg = OldWebView.current(activity)?.first ?: return invoke.reject("none")
    val words =
      OldWebView.Words(args.title, args.body, args.facts, args.store, args.settings, args.close, args.tip)
    activity.runOnUiThread { OldWebView.show(MainActivity.screen(activity), words, pkg) }
    invoke.resolve()
  }

  // The phone's preferred BCP-47 languages in order, reading Activity configuration
  // locales first (respects Android 13+ per-app locales and Android 8+ LocaleList),
  // then LocaleList.getDefault() and Locale.getDefault().
  @Command
  fun locales(invoke: Invoke) {
    try {
      val seen = LinkedHashSet<String>()
      fun add(locale: Locale?) {
        if (locale == null || seen.size >= MAX_LOCALES) return
        val tag = locale.toLanguageTag().trim()
        if (tag.isNotEmpty() && !tag.equals("und", ignoreCase = true)) {
          seen.add(tag)
        }
      }
      fun addList(list: LocaleList?) {
        if (list == null) return
        for (i in 0 until list.size()) {
          if (seen.size >= MAX_LOCALES) break
          add(list[i])
        }
      }
      addList(activity.resources.configuration.locales)
      addList(LocaleList.getDefault())
      add(Locale.getDefault())
      val out = JSArray()
      for (tag in seen) out.put(tag)
      invoke.resolve(JSObject().put("locales", out))
    } catch (e: Exception) {
      invoke.reject(e.javaClass.simpleName)
    }
  }

  companion object {
    const val ACTION_SCREEN = "to.fenek.launcher.action.SCREEN"
    const val EXTRA_SCREEN = "screen"
    // As SCREENS in src-tauri/src/launch/phone.rs (a test checks both).
    val SCREENS =
      setOf(
        "worlds", "gallery",
        "catalog-resourcepacks", "catalog-shaderpacks", "catalog-mods",
        "add-resourcepacks", "add-shaderpacks", "add-mods",
        "files-resourcepacks", "files-shaderpacks", "files-mods",
      )
    private const val LINK_HOST = "oauth.lapi.sh"
    private const val TAKE_HOST = "fenek.to"
    // Longer than the core waits for the game screen (PID_WAIT_STARTED in launch/android.rs).
    private const val FORGET_AFTER_MS = 75_000L
    private const val LEAVE_STEP_MS = 5_000L
    private const val LEAVE_TRIES = 12
    private const val GAME_ASSETS = "game"
    // The core's own bounds (game_licenses.rs).
    private const val MAX_TEXT = 512 * 1024
    private const val MAX_TOTAL = 8 * 1024 * 1024
    private const val MAX_LOCALES = 16
  }

  private fun running(process: String): List<ActivityManager.RunningAppProcessInfo> {
    val manager = activity.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
    val name = activity.packageName + process
    return manager.runningAppProcesses.orEmpty().filter {
      it.processName == name && it.uid == Process.myUid()
    }
  }

  // Whether the core asked the launcher's screen to close while this game plays (phone.rs,
  // leave_launcher): a phone short of memory.
  private fun leaves(launch: String): Boolean =
    try {
      org.json.JSONObject(launch).optBoolean("leave_launcher", false)
    } catch (e: org.json.JSONException) {
      false
    }

  // The launcher's screen closes while the game plays, and its web view's process with it
  // (70 to 100 MB on the lab's phones, which an empty page did not give back): once the
  // game's process is there, the service keeps the launcher's and the screen is out of
  // sight. Tried every few seconds for a minute, once a game; a screen the player opens
  // again during the game stays.
  // Which game's tries go on: a newer game's start ends an older one's.
  private var leaving = 0

  private fun leaveLauncher(screen: Activity, tries: Int, game: Int) {
    Handler(Looper.getMainLooper()).postDelayed({
      val main = screen as? MainActivity
      if (game == leaving && main != null && !main.isFinishing && !main.isDestroyed && tries < LEAVE_TRIES) {
        val hidden = !main.lifecycle.currentState.isAtLeast(androidx.lifecycle.Lifecycle.State.STARTED)
        if (!LauncherBack.waiting) {
          android.util.Log.i("game", "launcher screen: kept, the player came back to it")
        } else if (hidden && to.fenek.launcher.stay.StayService.kept && running(":game").isNotEmpty()) {
          android.util.Log.i("game", "launcher screen: closed while the game plays")
          main.closeForGame()
        } else {
          leaveLauncher(screen, tries + 1, game)
        }
      }
    }, LEAVE_STEP_MS)
  }

  // The app's process `process` (only the one of `pid`, when given) ends.
  private fun endLeftover(process: String, pid: Int? = null) {
    val leftover = running(process).filter { pid == null || it.pid == pid }
    for (process in leftover) Process.killProcess(process.pid)
    // Until each is gone (its /proc entry with it), so the new one does not meet the old one
    // still holding its files; a short wait at most, since this runs on the main thread.
    val until = android.os.SystemClock.uptimeMillis() + 1_500
    while (leftover.any { java.io.File("/proc/${it.pid}").exists() } && android.os.SystemClock.uptimeMillis() < until) {
      Thread.sleep(20)
    }
  }
}
