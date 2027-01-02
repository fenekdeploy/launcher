package to.fenek.launcher.game

import android.content.Context
import android.util.Log
import java.io.File
import java.io.IOException

/**
 * Whether a fix of the engine runs on this phone: a file with its folder's name and
 * how many starts in a row did not get to a frame with it. After [MAX_UNDRAWN] the game takes
 * the APK's own engine, until the update server names another fix, whose folder is another.
 */
object EngineFix {
  private const val TAG = "game"
  private const val FILE = "engine-fix"
  private const val MAX_UNDRAWN = 2

  private fun file(context: Context) = File(context.noBackupFilesDir, FILE)

  /** The fix for this start, counted as not drawn until [drawn]; null for the APK's own. */
  fun take(context: Context, home: File): File? {
    val file = file(context)
    try {
      val words = if (file.isFile && file.length() < 200) file.readText().trim().split(' ') else listOf()
      val undrawn = if (words.size == 2 && words[0] == home.name) words[1].toIntOrNull() ?: 0 else 0
      if (undrawn >= MAX_UNDRAWN) {
        Log.w(TAG, "engine fix: off, $MAX_UNDRAWN starts with it did not draw")
        return null
      }
      file.writeText("${home.name} ${undrawn + 1}\n")
    } catch (e: IOException) {
      Log.w(TAG, "engine fix: its starts are not counted, ${e.javaClass.simpleName}")
    }
    return home
  }

  /** The game drew its first frame with the fix that [take] gave. */
  fun drawn(context: Context) {
    file(context).delete()
  }
}
