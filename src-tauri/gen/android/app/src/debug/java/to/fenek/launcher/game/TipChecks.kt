package to.fenek.launcher.game

import android.util.Log
import org.json.JSONArray

// The start screen's tips (StartTips) checked on a real phone, in debug builds only,
// as PaceChecks is; the phone lab's play test fails on any that did not pass.
object TipChecks {
  private val all = listOf("slowStart", "fastScreen", "gyro", "gamepad", "fps").map { StartTip(it, "$it {hz}") }

  private fun ids(fastHz: Int?, gyro: Boolean, gamepad: Boolean, seen: Map<String, Int> = mapOf()) =
    StartTips.pick(all, fastHz, gyro, gamepad) { seen[it] ?: 0 }.map { it.id }

  private val checks: List<Pair<String, () -> Boolean>> =
    listOf(
      "what the phone lacks" to { ids(null, false, false) == listOf("slowStart", "fps") },
      "what the phone has" to { ids(120, true, true) == all.map { it.id } },
      "seen twice" to { ids(null, false, false, mapOf("slowStart" to 2, "fps" to 1)) == listOf("fps") },
      "the rate" to { StartTips.pick(all, 120, false, false) { 0 }[1].text == "fastScreen 120" },
      "junk" to {
        val junk = """[7, {"id":"fps"}, {"id":"../x","text":"a"}, {"id":"fps","text":" "}, {"id":"fps","text":"a\nb"},
          {"id":"fps","text":"ok"}, {"id":"fps","text":"again"}, {"id":3,"text":"a"}]"""
        StartTips.from(JSONArray(junk)) == listOf(StartTip("fps", "ok")) && StartTips.from(null).isEmpty() &&
          StartTips.from(JSONArray().put(org.json.JSONObject().put("id", "a").put("text", "x".repeat(257)))).isEmpty()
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
    Log.i("game", "tip checks: $passed passed, ${failed.size} failed")
    for (name in failed) Log.w("game", "tip check failed: $name")
  }
}
