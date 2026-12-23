package to.fenek.launcher.game

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.util.Log
import java.io.File
import org.json.JSONObject

// Whether the game plays its own world now (stage 15), from what our skins mod
// writes into the run's share folder (`-Dfenekskins.share`, "Invite friends to a
// single-player world"): its game.json, at most 4 KiB, rewritten at least every 10 s and
// stale after 30. The game screen shows "Invite friends" in its menus only then. Only the
// world's presence is taken from it; nothing of it is logged.
object GameWorld {
  private const val PROPERTY = "-Dfenekskins.share="
  private const val MOST = 4096
  private const val STALE_MS = 30_000L

  /** The launcher in front on one of its screens for the game screen's link windows
   * (GameLinkSheet; GamePlugin.ACTION_SCREEN): only a word of GamePlugin.SCREENS goes. */
  fun toLauncher(activity: Activity, screen: String) {
    if (screen !in GamePlugin.SCREENS) return
    try {
      activity.startActivity(
        Intent(GamePlugin.ACTION_SCREEN)
          .setClassName(activity.packageName, "to.fenek.launcher.MainActivity")
          .putExtra(GamePlugin.EXTRA_SCREEN, screen)
          .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
      )
    } catch (e: Exception) {
      Log.e("game", "the launcher did not open: ${e.javaClass.simpleName}")
    }
  }

  /** The share folder the launch names, when it is the app's own; else null. */
  fun shareOf(context: Context, jvm: List<String>): File? {
    val path = jvm.lastOrNull { it.startsWith(PROPERTY) }?.removePrefix(PROPERTY) ?: return null
    return try {
      GameLaunch.own(context, path)
    } catch (e: Exception) {
      null
    }
  }

  /** The mod's request for "Invite friends" from the game's own "Open to LAN" screen
   * (shot.json, act `invite`), its `seq` and `at`; null when there is none. The core answers
   * it; the game screen only brings the launcher to the front, which the core cannot do over
   * the game, and only as often as InviteGate lets it. */
  fun invite(share: File): Pair<Long, Long>? =
    try {
      small(File(share, "shot.json"))?.let { JSONObject(it) }
        ?.takeIf { it.optString("act") == "invite" }
        ?.let { it.optLong("seq", 0L) to it.optLong("at", 0L) }
    } catch (e: Exception) {
      null
    }

  /** A regular file of at most MOST bytes, whole; the bytes are counted as they are read,
   * since the game may write the file meanwhile. */
  private fun small(file: File): String? {
    if (!file.isFile) return null
    val bytes = ByteArray(MOST + 1)
    var length = 0
    file.inputStream().use {
      while (length < bytes.size) {
        val read = it.read(bytes, length, bytes.size - length)
        if (read < 0) break
        length += read
      }
    }
    return if (length > MOST) null else String(bytes, 0, length, Charsets.UTF_8)
  }

  /** Whether game.json in `share` says a world of the game's own is loaded now. */
  fun own(share: File, now: Long = System.currentTimeMillis()): Boolean =
    try {
      val text = small(File(share, "game.json"))
      if (text == null) {
        false
      } else {
        val json = JSONObject(text)
        val at = json.optLong("at", 0L)
        json.optInt("v", 0) == 1 && now - at in 0..STALE_MS && json.optJSONObject("world") != null
      }
    } catch (e: Exception) {
      false
    }
}

// Which of the mod's requests bring the launcher over the game, by the core's rules for them
// (src-tauri/src/gallery/game.rs, Gate): each number once and only rising, written within 30 s
// of now, a few a minute, so a mod cannot keep the player out of the game. Apart from
// Android, so the debug checks (InviteChecks) can test it.
class InviteGate(private var last: Long) {
  private val taken = ArrayDeque<Long>()

  /** Whether the request `seq`, written at `at`, is to be followed `now` (both in ms since
   * 1970); `clock` is a clock that only goes forward. */
  fun take(seq: Long, at: Long, now: Long, clock: Long): Boolean {
    if (seq <= last) return false
    last = seq
    if (at < now - WAIT_MS || at > now + WAIT_MS) return false
    while (taken.isNotEmpty() && clock - taken.first() >= WINDOW_MS) taken.removeFirst()
    if (taken.size >= MOST) return false
    taken.addLast(clock)
    return true
  }

  companion object {
    const val WAIT_MS = 30_000L
    const val WINDOW_MS = 60_000L
    const val MOST = 5
  }
}
