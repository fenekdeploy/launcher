package to.fenek.launcher.game

import kotlin.math.roundToInt

// The game's frame on the phone's screen: the game draws a frame a percent of the
// screen on each side and Android stretches it over the whole screen, so a weak graphics
// chip has fewer pixels to fill. The touch controls stay a view of their own over the
// game, sharp at any percent. Checked on the phone by FrameChecks (debug builds).
object GameFrame {
  // The whole screen; the least percent the launcher's core sends; its step.
  const val WHOLE = 100
  const val LEAST = 50
  const val STEP = 5
  // The frame is never smaller than this on its long and short side.
  const val MIN_LONG = 320
  const val MIN_SHORT = 180

  /** The launch's percent (phone.rs, resolution): 50 to 100 in steps of 5, else the whole screen. */
  fun percent(value: Any?): Int {
    val number =
      when (value) {
        is Int -> value.toLong()
        is Long -> value
        else -> return WHOLE
      }
    return if (number in LEAST..WHOLE && number % STEP == 0L) number.toInt() else WHOLE
  }

  /**
   * The frame's width and height on a screen of `width` by `height` at `percent`: even
   * numbers, at least 320 by 180 (or the screen, if it is smaller), at most the screen;
   * null for the whole screen.
   */
  fun size(width: Int, height: Int, percent: Int): IntArray? {
    if (width <= 0 || height <= 0 || percent >= WHOLE || percent < LEAST) return null
    val landscape = width >= height
    val w = side(width, percent, if (landscape) MIN_LONG else MIN_SHORT)
    val h = side(height, percent, if (landscape) MIN_SHORT else MIN_LONG)
    return if (w == width && h == height) null else intArrayOf(w, h)
  }

  private fun side(screen: Int, percent: Int, least: Int): Int {
    val even = (screen * percent / 100f).roundToInt() and 1.inv()
    return even.coerceAtLeast(minOf(least, screen)).coerceAtMost(screen)
  }
}
