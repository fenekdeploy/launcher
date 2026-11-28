package to.fenek.launcher.game

import android.content.Context
import android.util.Log
import java.io.File
import java.io.IOException

// The phone lab's hand on the game's resolution (stage 3), in debug builds only: the
// frames test (.github/android-lab/frames.mjs) writes `files/frame-lab.txt` with a percent
// (50 to 100 in steps of 5) and removes it after; the game screen changes its frame to it
// while the game runs, as the "Resolution, %" row of the game's "Controls" window will.
// Read twice a second; anything else in it, or a file over 16 bytes, is no word at all.
object FrameLab {
  private const val FILE = "frame-lab.txt"
  private const val EVERY_MILLIS = 500L
  private const val MAX_BYTES = 16L

  @JvmStatic
  fun watch(context: Context, onPercent: (Int) -> Unit) {
    val file = File(context.filesDir, FILE)
    Thread(
        {
          var said: Int? = null
          while (true) {
            val percent = read(file)
            if (percent != null && percent != said) {
              said = percent
              Log.i("game", "frame lab: $percent")
              onPercent(percent)
            }
            try {
              Thread.sleep(EVERY_MILLIS)
            } catch (e: InterruptedException) {
              break
            }
          }
        },
        "frame-lab",
      )
      .apply { isDaemon = true }
      .start()
  }

  private fun read(file: File): Int? {
    val text =
      try {
        if (file.isFile && file.length() <= MAX_BYTES) file.readText().trim() else null
      } catch (e: IOException) {
        null
      } catch (e: SecurityException) {
        null
      } ?: return null
    val number = text.toIntOrNull() ?: return null
    // GameFrame takes 100 for a percent it does not know; the lab's word must be one.
    return number.takeIf { GameFrame.percent(it) == it }
  }
}
