package to.fenek.launcher.game

import android.util.Log

// The game frame's arithmetic (GameFrame) checked on a real phone, in debug builds
// only: the game screen runs these as it opens and says how many passed, and the phone
// lab's play test (.github/android-lab/play.mjs) fails on any that did not.
object FrameChecks {
  private fun same(size: IntArray?, w: Int, h: Int) = size != null && size[0] == w && size[1] == h

  private val checks: List<Pair<String, () -> Boolean>> =
    listOf(
      "percents" to {
        GameFrame.percent(75) == 75 && GameFrame.percent(50) == 50 && GameFrame.percent(100) == 100 &&
          GameFrame.percent(75L) == 75 && GameFrame.percent(45) == 100 && GameFrame.percent(77) == 100 &&
          GameFrame.percent(105) == 100 && GameFrame.percent(-75) == 100 && GameFrame.percent(0) == 100 &&
          GameFrame.percent(75.0) == 100 && GameFrame.percent("75") == 100 && GameFrame.percent(null) == 100 &&
          GameFrame.percent(Long.MAX_VALUE) == 100 && GameFrame.percent(75L + (1L shl 32)) == 100
      },
      "whole screen" to {
        GameFrame.size(2400, 1080, 100) == null && GameFrame.size(2400, 1080, 45) == null &&
          GameFrame.size(0, 1080, 75) == null && GameFrame.size(2400, -1, 75) == null
      },
      "three quarters" to { same(GameFrame.size(2400, 1080, 75), 1800, 810) },
      "half" to { same(GameFrame.size(2400, 1080, 50), 1200, 540) },
      "even sides" to { same(GameFrame.size(1612, 720, 75), 1208, 540) && same(GameFrame.size(2412, 1081, 60), 1446, 648) },
      "odd screen" to { same(GameFrame.size(1601, 721, 50), 800, 360) },
      "small screen" to { same(GameFrame.size(500, 280, 50), 320, 180) && GameFrame.size(300, 170, 50) == null },
      "portrait" to { same(GameFrame.size(1080, 2400, 50), 540, 1200) && same(GameFrame.size(280, 500, 50), 180, 320) },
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
    Log.i("game", "frame checks: $passed passed, ${failed.size} failed")
    for (name in failed) Log.w("game", "frame check failed: $name")
  }
}
