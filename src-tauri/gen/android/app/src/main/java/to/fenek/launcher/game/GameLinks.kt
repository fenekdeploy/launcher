package to.fenek.launcher.game

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.Choreographer
import java.io.File
import java.io.IOException
import java.net.URI
import java.net.URISyntaxException

// Links and folders the game asks to open: 26.x
// through SDL_OpenURL, older games through "xdg-open" and java.awt.Desktop, which our Java
// runtimes hand to the game host (android/jre/*/open.diff). The game already asks the
// player before it opens a link from chat; any mod can ask too, so only a web page or a
// folder of this game's own is taken. A web page opens in the phone's browser, over the
// game (a Custom Tab where the browser has them), at most one every few seconds; with
// parental safe chat on a window says so and shows the link as a code for a
// parent's phone. A folder opens its window over the game (GameLinkSheet). The log names
// kinds, never a link.
class GameLinks(private val activity: Activity, private val sheet: GameLinkSheet) {
  // The game's own folder; null for the phone lab's check, which has only the cache.
  var gameDir: File? = null
  var safe = false
  private var lastWeb = 0L

  private val frame = object : Choreographer.FrameCallback {
    override fun doFrame(frameTimeNanos: Long) {
      // A few a frame: a mod that asks without end does not hold the frame.
      for (i in 0 until 4) {
        val target = GameHost.takeLink() ?: break
        take(target)
      }
      Choreographer.getInstance().postFrameCallback(this)
    }
  }

  fun start() = Choreographer.getInstance().postFrameCallback(frame)

  fun stop() = Choreographer.getInstance().removeFrameCallback(frame)

  private fun take(target: String) {
    when (val link = read(target, listOfNotNull(gameDir, activity.cacheDir))) {
      is Link.Web -> web(link.uri)
      is Link.Folder -> {
        Log.i(TAG, "link: folder ${link.kind}")
        sheet.folder(link.file)
      }
      is Link.Refused -> Log.w(TAG, "link: refused, ${link.why}")
    }
  }

  private fun web(uri: Uri) {
    val now = SystemClock.elapsedRealtime()
    if (now - lastWeb < WEB_EVERY_MS) {
      Log.w(TAG, "link: web too soon after the last")
      return
    }
    lastWeb = now
    if (safe) {
      Log.i(TAG, "link: web kept closed, safe chat")
      sheet.safeLink(uri.toString(), uri.host ?: "")
      return
    }
    val intent = Intent(Intent.ACTION_VIEW, uri).addCategory(Intent.CATEGORY_BROWSABLE)
    // A Custom Tab over the game where the browser has them; any browser otherwise. The
    // session extra alone asks for one, with no library.
    intent.putExtras(Bundle().apply { putBinder(CUSTOM_TAB_SESSION, null) })
    try {
      activity.startActivity(intent)
      Log.i(TAG, "link: web opened")
    } catch (e: ActivityNotFoundException) {
      Log.w(TAG, "link: web, no browser")
      sheet.note(sheet.words["noBrowser"])
    } catch (e: SecurityException) {
      Log.w(TAG, "link: web, the browser refused")
    }
  }

  sealed class Link {
    class Web(val uri: Uri) : Link()

    // `kind` is the folder's own word in the game's folder ("resourcepacks", "saves") or
    // "other".
    class Folder(val file: File, val kind: String) : Link()

    class Refused(val why: String) : Link()
  }

  companion object {
    private const val TAG = "game"
    private const val WEB_EVERY_MS = 3_000L
    private const val CUSTOM_TAB_SESSION = "android.support.customtabs.extra.SESSION"
    private const val MAX_CHARS = 4096
    // The game's folders named in the log; any other is "other".
    private val KINDS =
      setOf("resourcepacks", "shaderpacks", "saves", "backups", "screenshots", "mods", "logs", "crash-reports", "datapacks", "config")

    // What a target is: a web page, a folder (or file) inside one of `roots`, or refused.
    fun read(target: String, roots: List<File>): Link {
      if (target.isEmpty() || target.length > MAX_CHARS || target.any { it < ' ' || it == '\u007f' }) {
        return Link.Refused("not a link")
      }
      val scheme = target.substringBefore(':', "").lowercase()
      return when (scheme) {
        "http", "https" -> web(target)
        "file" -> folder(target, roots)
        else -> Link.Refused("scheme")
      }
    }

    private fun web(target: String): Link {
      val uri =
        try {
          URI(target)
        } catch (e: URISyntaxException) {
          return Link.Refused("web link not right")
        }
      if (uri.host.isNullOrEmpty() || uri.rawUserInfo != null) return Link.Refused("web link not right")
      // "HTTPS://…" is a web page too, but Android's browsers match the scheme in lower case.
      return Link.Web(Uri.parse(uri.toASCIIString()).normalizeScheme())
    }

    private fun folder(target: String, roots: List<File>): Link {
      // file:/a, file:///a (a URI, escaped) or, from LWJGL 2, "file://" and a raw path. A
      // folder's link has no query or fragment: a "?" or "#" is a raw path's own.
      val path = filePath(target)
      if (path.isNullOrEmpty() || !path.startsWith("/")) return Link.Refused("folder not right")
      val file =
        try {
          File(path).canonicalFile
        } catch (e: IOException) {
          return Link.Refused("folder not right")
        }
      val root =
        roots.firstNotNullOfOrNull { root ->
          val own =
            try {
              root.canonicalFile
            } catch (e: IOException) {
              null
            }
          own?.takeIf { file == it || file.path.startsWith(it.path + File.separator) }
        } ?: return Link.Refused("folder outside the game")
      return Link.Folder(file, kindOf(file, root))
    }

    internal fun filePath(target: String): String? {
      val raw = RAW_FILE.replaceFirst(target, "")
      val uri =
        try {
          URI(target)
        } catch (e: URISyntaxException) {
          return raw
        }
      return if (uri.rawQuery == null && uri.rawFragment == null) uri.path else raw
    }

    private val RAW_FILE = Regex("^file:(//)?", RegexOption.IGNORE_CASE)

    // The nearest folder of the game's own kinds, from the folder up to the root.
    private fun kindOf(file: File, root: File): String {
      var at: File? = file
      while (at != null && at != root) {
        if (at.name in KINDS) return at.name
        at = at.parentFile
      }
      return "other"
    }
  }
}
