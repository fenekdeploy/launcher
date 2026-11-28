package to.fenek.launcher.game

import android.util.Log

// The FPS counter's arithmetic (FpsMeter) checked on a real phone, in debug builds
// only: the game screen runs these as it opens and says how many passed, and the phone
// lab's play test (.github/android-lab/play.mjs) fails on any that did not.
object FpsChecks {
  // The host's slices as it hands them over: `slices` pairs of frames and longest frame.
  private fun raw(vararg slices: Pair<Int, Int>): IntArray =
    IntArray(FpsMeter.SLICES * 2).also { out ->
      for ((i, s) in slices.withIndex()) {
        out[2 * i] = s.first
        out[2 * i + 1] = s.second
      }
    }

  private fun bars(raw: IntArray, filled: Int) = IntArray(FpsMeter.SLICES - 1).also { FpsMeter.fill(raw, filled, it) }

  private val checks: List<Pair<String, () -> Boolean>> =
    listOf(
      "steady 60" to {
        // Five whole slices of 15 frames of 16.7 ms, then the running one.
        val r = raw(15 to 167, 15 to 167, 15 to 167, 15 to 167, 15 to 167, 3 to 167)
        val b = bars(r, 6)
        FpsMeter.lastSecond(r, 6) == 60 && b.last() == 60 && b[b.size - 5] == 60 && b[b.size - 6] == 0
      },
      "a stutter shows" to {
        // 12 frames in a quarter second, one of them 200 ms: 5 frames a second at most.
        val r = raw(12 to 2000, 1 to 100)
        val b = bars(r, 2)
        b.last() == 5 && FpsMeter.lastSecond(r, 2) == 12
      },
      "odd input" to {
        val b = IntArray(FpsMeter.SLICES - 1)
        FpsMeter.fill(IntArray(3), 99, b)
        val none = b.all { it == 0 }
        FpsMeter.fill(raw(-5 to 10, 1 to 0), 2, b)
        none && b.all { it == 0 } && FpsMeter.lastSecond(IntArray(0), 5) == 0 &&
          FpsMeter.lastSecond(raw(Int.MAX_VALUE to 1, 0 to 0), 2) == 1000
      },
      "memory" to {
        FpsMeter.residentBytes("123456 2000 300 4 0 500 0", 4096) == 2000L * 4096 &&
          FpsMeter.residentBytes(null, 4096) == 0L && FpsMeter.residentBytes("1", 4096) == 0L &&
          FpsMeter.residentBytes("1 -2", 4096) == 0L && FpsMeter.residentBytes("1 99999999999999", 4096) == 0L
      },
      "gigabytes" to {
        FpsMeter.gigabytes(1_503_238_553L, ",") == "1,4" && FpsMeter.gigabytes(0L, ".") == "0.0"
      },
      "heat" to {
        FpsMeter.heatOf(0) == 0 && FpsMeter.heatOf(1) == 0 && FpsMeter.heatOf(2) == 1 &&
          FpsMeter.heatOf(3) == 2 && FpsMeter.heatOf(6) == 2 && FpsMeter.heatOf(-1) == 0
      },
      "strain words" to {
        FpsMeter.strainWords(0, false) == "cool ok" && FpsMeter.strainWords(1, true) == "warm low" &&
          FpsMeter.strainWords(2, false) == "hot ok" && FpsMeter.strainWords(9, true) == "hot low"
      },
      "why it lags" to {
        val slow = IntArray(FpsMeter.SLICES - 1) { 24 }
        val smooth = IntArray(FpsMeter.SLICES - 1) { 60 }
        val starting = IntArray(FpsMeter.SLICES - 1).also { it[it.size - 1] = 10 }
        FpsMeter.causeOf(1, true, slow) == FpsMeter.HOT && FpsMeter.causeOf(0, true, smooth) == FpsMeter.MEMORY &&
          FpsMeter.causeOf(0, false, slow) == FpsMeter.HEAVY && FpsMeter.causeOf(0, false, smooth) == FpsMeter.NONE &&
          FpsMeter.causeOf(0, false, starting) == FpsMeter.NONE
      },
    )

  @JvmStatic
  fun run() {
    var passed = 0
    val failed = mutableListOf<String>()
    for ((name, check) in checks) {
      val ok =
        try {
          check()
        } catch (e: RuntimeException) {
          false
        }
      if (ok) passed++ else failed += name
    }
    Log.i("game", "fps checks: $passed passed, ${failed.size} failed")
    for (name in failed) Log.w("game", "fps check failed: $name")
  }
}
