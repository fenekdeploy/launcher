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

  // Each thread's CPU ticks at the last look, for [busyThreads].
  private var ticksBefore = HashMap<Int, Long>()
  private var kernelBefore = HashMap<Int, Long>()

  /**
   * For the debug build's log (the phone lab): the game's busiest threads over the time
   * since the last call, as `name percent/system percent` of one core, busiest first (the
   * system part is time in the kernel, such as the graphics driver's calls). Thread names are the
   * game's and Java's own (Render thread, Server thread, C2 CompilerThre…), kept to plain
   * characters.
   */
  // The render thread's minor page faults at the last look, for [renderCalls].
  private var faultsBefore = -1L

  /**
   * For the debug build's log (the phone lab): where the game's render thread is, looked at
   * `looks` times `gapMs` apart: `user` when it runs its own code, else the system call it is
   * in (an ioctl by its request, the graphics driver's way in), most often first; then its
   * minor page faults since the last call.
   */
  fun renderCalls(looks: Int, gapMs: Long): String {
    val task =
      (File("/proc/self/task").listFiles() ?: return "none").take(512).firstOrNull { task ->
        try {
          File(task, "comm").readText().trim() == "Render thread"
        } catch (e: Exception) {
          false
        }
      } ?: return "none"
    val seen = HashMap<String, Int>()
    repeat(looks.coerceIn(1, 200)) {
      val line =
        try {
          File(task, "syscall").bufferedReader().use { it.readLine() }?.take(200)
        } catch (e: Exception) {
          null
        }
      val where = callOf(line)
      seen[where] = (seen[where] ?: 0) + 1
      try {
        Thread.sleep(gapMs.coerceIn(1L, 1000L))
      } catch (e: InterruptedException) {
        return "none"
      }
    }
    val faults =
      try {
        File(task, "stat").bufferedReader().use { it.readLine() }?.take(1024)?.let { minorFaults(it) }
      } catch (e: Exception) {
        null
      } ?: -1L
    val newFaults = if (faults >= 0 && faultsBefore >= 0) faults - faultsBefore else -1L
    faultsBefore = faults
    val calls = seen.entries.sortedByDescending { it.value }.take(6).joinToString(", ") { "${it.key} ${it.value}" }
    return "$calls; faults $newFaults"
  }

  // Each kind's mapping starts at the last look, for [memoryMaps].
  private var mapsBefore = HashMap<String, HashSet<Long>>()

  /**
   * For the debug build's log (the phone lab): the process's mappings by kind, `gpu` (the
   * graphics driver's, /dev/kgsl or /dev/mali), `malloc` (the C heap) and `anon` (other
   * nameless memory), each as `count MB new`, where new counts mappings that were not there
   * at the last look: memory taken and given back again and again shows there.
   */
  fun memoryMaps(): String {
    val starts = HashMap<String, HashSet<Long>>()
    val kb = HashMap<String, Long>()
    try {
      File("/proc/self/maps").bufferedReader().useLines { lines ->
        for (line in lines.take(65_536)) {
          val kind = mapKind(line) ?: continue
          val range = line.substringBefore(' ').split('-')
          val start = range.getOrNull(0)?.takeIf { it.length <= 16 }?.toLongOrNull(16) ?: continue
          val end = range.getOrNull(1)?.takeIf { it.length <= 16 }?.toLongOrNull(16) ?: continue
          starts.getOrPut(kind) { HashSet() }.add(start)
          kb[kind] = (kb[kind] ?: 0L) + (end - start) / 1024
        }
      }
    } catch (e: Exception) {
      return "none"
    }
    val said =
      listOf("gpu", "malloc", "anon").joinToString(", ") { kind ->
        val now = starts[kind] ?: HashSet()
        val before = mapsBefore[kind]
        val new = if (before == null) -1 else now.count { it !in before }
        "$kind ${now.size} ${(kb[kind] ?: 0L) / 1024} $new"
      }
    mapsBefore = starts
    return said
  }

  fun busyThreads(seconds: Int): String {
    val now = HashMap<Int, Long>()
    val kernel = HashMap<Int, Long>()
    val names = HashMap<Int, String>()
    val tasks = File("/proc/self/task").listFiles() ?: return "none"
    for (task in tasks.take(512)) {
      val tid = task.name.toIntOrNull() ?: continue
      val line =
        try {
          File(task, "stat").bufferedReader().use { it.readLine() }?.take(1024)
        } catch (e: Exception) {
          null
        } ?: continue
      val (name, ticks, system) = threadTicks(line) ?: continue
      now[tid] = ticks
      kernel[tid] = system
      names[tid] = name
    }
    val tick = maxOf(1L, CLOCK_TICKS * seconds)
    val busy =
      now.entries
        .map { (tid, ticks) ->
          Triple(
            names.getValue(tid),
            ticks - (ticksBefore[tid] ?: ticks),
            kernel.getValue(tid) - (kernelBefore[tid] ?: kernel.getValue(tid)),
          )
        }
        .filter { it.second > 0 }
        .sortedByDescending { it.second }
        .take(5)
    ticksBefore = now
    kernelBefore = kernel
    return if (busy.isEmpty()) "none"
    else busy.joinToString(", ") { (name, ticks, system) -> "$name ${ticks * 100 / tick}/${system * 100 / tick}" }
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

    private val CLOCK_TICKS: Long =
      try {
        Os.sysconf(OsConstants._SC_CLK_TCK).takeIf { it in 1L..10_000L } ?: 100L
      } catch (e: Exception) {
        100L
      }

    /**
     * A thread's `syscall` line as a short word: `user` when it runs its own code, `ioctl`
     * and the request in hex, or `call` and the number; `unknown` for anything else.
     */
    fun callOf(line: String?): String {
      val parts = line?.trim()?.split(' ') ?: return "unknown"
      val first = parts.firstOrNull() ?: return "unknown"
      if (first == "running") return "user"
      val number = first.takeIf { it.length <= 4 }?.toIntOrNull() ?: return "unknown"
      if (number < 0) return "user"
      // 29 is ioctl on arm64; its second argument is the request.
      if (number == 29) {
        val request = parts.getOrNull(2)?.removePrefix("0x")?.takeIf { it.length in 1..16 && it.all { c -> c in "0123456789abcdef" } }
        return if (request == null) "ioctl" else "ioctl $request"
      }
      return "call $number"
    }

    private val SPACES = Regex("\\s+")

    /** A `/proc/self/maps` line's kind for [memoryMaps], or null for one it does not count. */
    fun mapKind(line: String): String? {
      val parts = line.trim().split(SPACES, limit = 6)
      val path = parts.getOrNull(5)?.trim() ?: ""
      return when {
        path.startsWith("/dev/kgsl") || path.startsWith("/dev/mali") -> "gpu"
        path.startsWith("[anon:libc_malloc") || path.startsWith("[anon:scudo") -> "malloc"
        path.isEmpty() || path.startsWith("[anon:") -> "anon"
        else -> null
      }
    }

    /** A thread's `stat` line's minor page faults (field 10), or null. */
    fun minorFaults(line: String): Long? {
      val close = line.lastIndexOf(')')
      if (close < 0) return null
      return line.substring(close + 1).trim().split(' ').getOrNull(7)?.takeIf { it.length <= 15 }?.toLongOrNull()
    }

    /**
     * A thread's `stat` line as its name (plain characters only), its user plus system CPU
     * ticks and its system ticks alone, or null for a line that is not one.
     */
    fun threadTicks(line: String): Triple<String, Long, Long>? {
      val open = line.indexOf('(')
      val close = line.lastIndexOf(')')
      if (open < 0 || close <= open) return null
      val name =
        line.substring(open + 1, close).filter { it.isLetterOrDigit() && it.code < 128 || it in " _-" }
          .trim().take(16).ifEmpty { "thread" }
      // After the name: state is field 3, utime 14 and stime 15 (proc(5)).
      val fields = line.substring(close + 1).trim().split(' ')
      val user = fields.getOrNull(11)?.takeIf { it.length <= 15 }?.toLongOrNull() ?: return null
      val system = fields.getOrNull(12)?.takeIf { it.length <= 15 }?.toLongOrNull() ?: return null
      return Triple(name, user + system, system)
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
