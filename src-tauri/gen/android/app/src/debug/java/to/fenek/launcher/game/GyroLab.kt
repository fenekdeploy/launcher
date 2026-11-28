package to.fenek.launcher.game

import android.content.Context
import android.os.SystemClock
import java.io.File
import java.io.IOException
import kotlin.math.abs

// The phone lab's hand on the gyroscope (stage 3), in debug builds only: the play test
// (.github/android-lab/play.mjs) writes `files/gyro-lab.txt` with `off`, `real` or
// `fake X Y Z` (rad/s along the phone's axes, at most 10 each) and removes it after. Read
// at most every quarter of a second; anything else in it, or a file over 128 bytes, is no
// word at all, and the player's own settings hold.
class GyroLab(context: Context) : GyroLabControl {
  private val file = File(context.filesDir, FILE)
  private var readAt = 0L
  private var word: String? = null
  private val rates = FloatArray(3)

  override fun word(): String? {
    val now = SystemClock.uptimeMillis()
    if (now - readAt >= EVERY_MILLIS) {
      readAt = now
      word = read()
    }
    return word
  }

  override fun rates(): FloatArray = synchronized(rates) { rates.copyOf() }

  private fun read(): String? {
    val text =
      try {
        if (file.isFile && file.length() <= MAX_BYTES) file.readText() else null
      } catch (e: IOException) {
        null
      } catch (e: SecurityException) {
        null
      } ?: return null
    val parts = text.trim().split(Regex("\\s+"))
    return when (parts.firstOrNull()) {
      GyroLabControl.OFF, GyroLabControl.REAL -> if (parts.size == 1) parts[0] else null
      GyroLabControl.FAKE -> {
        val numbers = parts.drop(1).map { it.toFloatOrNull() }
        if (numbers.size != 3 || numbers.any { it == null || !it.isFinite() || abs(it) > MAX_RATE }) return null
        synchronized(rates) { for (i in 0..2) rates[i] = numbers[i] ?: 0f }
        GyroLabControl.FAKE
      }
      else -> null
    }
  }

  private companion object {
    const val FILE = "gyro-lab.txt"
    const val EVERY_MILLIS = 250L
    const val MAX_BYTES = 128L
    const val MAX_RATE = 10f
  }
}
