package to.fenek.launcher.game

import android.app.ActivityManager
import android.content.Context
import android.os.Build
import android.os.PowerManager
import android.system.Os
import android.system.OsConstants
import java.io.File
import java.util.Locale

// What the FPS counter over the game shows, taken once a second: the frames the
// game showed (the host counts them where a frame goes to the screen, gamehost.c, for
// OpenGL and Vulkan alike), the memory the game's process holds, whether the phone is
// short of memory (Android's own flag, the one it closes apps by) and how hot it is.
internal class FpsMeter(context: Context) {
  private val activities = context.getSystemService(Context.ACTIVITY_SERVICE) as? ActivityManager
  private val power = context.getSystemService(Context.POWER_SERVICE) as? PowerManager
  private val raw = IntArray(SLICES * 2)
  private val info = ActivityManager.MemoryInfo()

  // The last half minute, oldest first: frames a second in each quarter second, at most
  // what its longest frame allows, so a stutter shows; 0 for none.
  val bars = IntArray(SLICES - 1)
  var fps = 0
    private set
  var bytes = 0L
    private set
  var lowMemory = false
    private set
  // 0 cool, 1 warm (the phone slows down a little), 2 hot.
  var heat = 0
    private set

  /** Frames a second over the last five seconds, by the same count as [fps]: for the
   * debug build's line the phone lab holds against SurfaceFlinger. */
  fun fiveSeconds(): Double {
    val filled =
      try {
        GameHost.frames(raw)
      } catch (e: UnsatisfiedLinkError) {
        0
      }
    return framesIn(raw, filled, 20) / 5.0
  }

  fun sample() {
    val filled =
      try {
        GameHost.frames(raw)
      } catch (e: UnsatisfiedLinkError) {
        0
      }
    fill(raw, filled, bars)
    fps = lastSecond(raw, filled)
    bytes = resident(statm())
    strain()
  }

  /** Only the memory flag and the heat, without the frames. */
  fun strain() {
    lowMemory =
      try {
        activities?.getMemoryInfo(info)
        activities != null && info.lowMemory
      } catch (e: RuntimeException) {
        false
      }
    heat = if (Build.VERSION.SDK_INT >= 29) heatOf(power?.currentThermalStatus ?: 0) else 0
  }

  /**
   * For the debug build's log (the phone lab): the fastest core's clock now and its top, in
   * MHz, the phone's free memory and the game's, in MB, the heat and Android's low flag.
   */
  fun stateLine(): String {
    fun mhz(file: String): Int =
      (0 until 16).maxOf { cpu ->
        try {
          File("/sys/devices/system/cpu/cpu$cpu/cpufreq/$file").readText().trim().toInt() / 1000
        } catch (e: Exception) {
          0
        }
      }
    val free =
      try {
        activities?.getMemoryInfo(info)
        info.availMem / 1_048_576
      } catch (e: RuntimeException) {
        -1L
      }
    val game = resident(statm()) / 1_048_576
    return "cpu ${mhz("scaling_cur_freq")} of ${mhz("cpuinfo_max_freq")} MHz, free $free MB, " +
      "game $game MB, heat $heat, low ${if (lowMemory) "yes" else "no"}"
  }

  /** Why the game lags now, if it does: the heat first, then the memory, then the game. */
  fun cause(): Int = causeOf(heat, lowMemory, bars)

  private fun statm(): String? =
    try {
      File("/proc/self/statm").bufferedReader().use { it.readLine() }?.take(256)
    } catch (e: Exception) {
      null
    }

  private fun resident(line: String?): Long = residentBytes(line, PAGE)

  companion object {
    // The host's slices: 120 of a quarter second (FRAME_SLICES in gamehost.c).
    const val SLICES = 120
    const val SLICE_MS = 250
    const val NONE = 0
    const val HOT = 1
    const val MEMORY = 2
    const val HEAVY = 3
    // Below this many frames a second the game is too heavy, as the chart's yellow says.
    const val SMOOTH = 30
    const val JERKY = 20

    private val PAGE: Long =
      try {
        Os.sysconf(OsConstants._SC_PAGESIZE).takeIf { it in 1024L..1048576L } ?: 4096L
      } catch (e: Exception) {
        4096L
      }

    /**
     * The host's slices (`filled` of them, two ints each: frames, longest frame in 0.1 ms,
     * the last one still running) as frames a second into `bars`, oldest first, the
     * running slice left out. Anything odd counts as no frames.
     */
    fun fill(raw: IntArray, filled: Int, bars: IntArray) {
      bars.fill(0)
      val done = (filled.coerceIn(0, raw.size / 2) - 1).coerceAtLeast(0)
      val take = minOf(done, bars.size)
      for (k in 0 until take) {
        val slice = done - take + k
        val frames = raw[2 * slice]
        val longest = raw[2 * slice + 1]
        if (frames <= 0) continue
        var rate = frames * (1000 / SLICE_MS)
        if (longest > 0) rate = minOf(rate, (10_000 + longest / 2) / longest)
        bars[bars.size - take + k] = rate.coerceIn(0, 1000)
      }
    }

    /** Frames shown in the last second: the four whole slices before the running one. */
    fun lastSecond(raw: IntArray, filled: Int): Int =
      framesIn(raw, filled, 4).coerceAtMost(1000L).toInt()

    /** Frames shown in the `slices` whole slices before the running one. */
    fun framesIn(raw: IntArray, filled: Int, slices: Int): Long {
      val done = (filled.coerceIn(0, raw.size / 2) - 1).coerceAtLeast(0)
      var sum = 0L
      for (slice in maxOf(0, done - slices) until done) sum += raw[2 * slice].coerceAtLeast(0)
      return sum
    }

    /** The resident set of `/proc/self/statm` (its second number, in pages) in bytes. */
    fun residentBytes(line: String?, page: Long): Long {
      val parts = line?.trim()?.split(' ')?.filter { it.isNotEmpty() } ?: return 0
      val pages = parts.getOrNull(1)?.takeIf { it.length <= 12 && it.all(Char::isDigit) }?.toLongOrNull() ?: return 0
      return if (pages > Long.MAX_VALUE / page) 0 else pages * page
    }

    /** PowerManager's thermal status as the counter's heat: moderate warm, severe and up hot. */
    fun heatOf(status: Int): Int =
      when {
        status >= 3 -> 2
        status >= 2 -> 1
        else -> 0
      }

    fun causeOf(heat: Int, lowMemory: Boolean, bars: IntArray): Int {
      if (heat > 0) return HOT
      if (lowMemory) return MEMORY
      // The last five seconds, those with frames: mostly under SMOOTH is a heavy game.
      var shown = 0
      var slow = 0
      for (i in maxOf(0, bars.size - 20) until bars.size) {
        if (bars[i] <= 0) continue
        shown++
        if (bars[i] < SMOOTH) slow++
      }
      return if (shown >= 8 && slow * 2 > shown) HEAVY else NONE
    }

    // The run's file of the game's worst heat and memory, read by the core.
    const val STRAIN_FILE = "phone-state"

    /** The worst heat and memory as the core's words: `cool ok`, `warm low`, `hot ok`. */
    fun strainWords(heat: Int, lowMemory: Boolean): String =
      (if (heat >= 2) "hot" else if (heat == 1) "warm" else "cool") + if (lowMemory) " low" else " ok"

    /** Gigabytes with one decimal, in the language's decimal mark: `1,4`. */
    fun gigabytes(bytes: Long, decimal: String): String =
      String.format(Locale.ROOT, "%.1f", bytes / 1_073_741_824.0).replace(".", decimal)
  }
}
