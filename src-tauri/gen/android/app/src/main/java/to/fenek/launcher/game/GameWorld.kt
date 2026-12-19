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
  private const val MOST = 4096L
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

  /** Whether game.json in `share` says a world of the game's own is loaded now. */
  fun own(share: File, now: Long = System.currentTimeMillis()): Boolean =
    try {
      val file = File(share, "game.json")
      if (!file.isFile || file.length() > MOST) {
        false
      } else {
        val json = JSONObject(file.readText(Charsets.UTF_8))
        val at = json.optLong("at", 0L)
        json.optInt("v", 0) == 1 && now - at in 0..STALE_MS && json.optJSONObject("world") != null
      }
    } catch (e: Exception) {
      false
    }
}
