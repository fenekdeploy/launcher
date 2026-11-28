package to.fenek.launcher.game

import android.util.Log
import org.json.JSONObject

// The screen rate's rules (PaceRules and PacePlan) checked on a real phone, in debug
// builds only: the game screen runs these as it opens and says how many passed, and the
// phone lab's play test (.github/android-lab/play.mjs) fails on any that did not.
object PaceChecks {
  private val honor = listOf(60f, 90f, 120f)
  private val moto = listOf(60f, 90f)

  private val checks: List<Pair<String, () -> Boolean>> =
    listOf(
      "choices" to {
        PaceRules.choice("auto") == PaceRules.AUTO && PaceRules.choice("60") == PaceRules.SIXTY &&
          PaceRules.choice("max") == PaceRules.MOST && PaceRules.choice("120") == PaceRules.AUTO &&
          PaceRules.choice(null) == PaceRules.AUTO && PaceRules.choice("") == PaceRules.AUTO
      },
      "strong auto is the highest" to { PaceRules.pick(honor, PaceRules.AUTO, true, 120, false) == 120f },
      "other auto is sixty" to {
        PaceRules.pick(moto, PaceRules.AUTO, false, 120, false) == 60f &&
          PaceRules.pick(honor, PaceRules.AUTO, false, 120, false) == 60f
      },
      "max on a middle phone" to { PaceRules.pick(moto, PaceRules.MOST, false, 120, false) == 90f },
      "sixty on a strong phone" to { PaceRules.pick(honor, PaceRules.SIXTY, true, 120, false) == 60f },
      "held at sixty" to {
        PaceRules.pick(honor, PaceRules.MOST, true, 120, true) == 60f &&
          PaceRules.pick(honor, PaceRules.AUTO, true, 120, true) == 60f
      },
      "the cap" to {
        PaceRules.pick(listOf(60f, 120f, 144f), PaceRules.MOST, true, 120, false) == 120f &&
          PaceRules.pick(listOf(60f, 120f, 144f), PaceRules.MOST, true, 144, false) == 144f
      },
      "near sixty" to { PaceRules.pick(listOf(59.94f, 120f), PaceRules.AUTO, false, 120, false) == 59.94f },
      "no sixty leaves the screen" to {
        PaceRules.pick(listOf(90f), PaceRules.AUTO, false, 120, false) == null &&
          PaceRules.pick(listOf(), PaceRules.AUTO, true, 120, false) == null &&
          PaceRules.pick(listOf(Float.NaN, 500f), PaceRules.MOST, true, 120, false) == null
      },
      "offers more" to {
        PaceRules.offersMore(honor, 120) && PaceRules.offersMore(moto, 120) && !PaceRules.offersMore(listOf(60f), 120) &&
          !PaceRules.offersMore(listOf(60f, 144f), 120)
      },
      "rate words" to {
        PaceRules.rateWord(60) == "60" && PaceRules.rateWord(90) == "90" && PaceRules.rateWord(120) == "120" &&
          PaceRules.rateWord(144) == "144"
      },
      "plan" to {
        val plan = PacePlan.from(JSONObject("""{"strong":true,"max_hz":90,"hot_status":3,"cool_seconds":60,"off":["cores","x"]}"""))
        plan.strong && plan.maxHz == 90 && plan.hotStatus == 3 && plan.coolSeconds == 60 && !plan.on("cores") && plan.on("hint")
      },
      "plan junk" to {
        val plan = PacePlan.from(JSONObject("""{"strong":"yes","max_hz":500,"hot_status":0,"cool_seconds":"60","off":"cores"}"""))
        !plan.strong && plan.maxHz == 120 && plan.hotStatus == 2 && plan.coolSeconds == 120 && plan.off.isEmpty() &&
          PacePlan.from(null).maxHz == 120
      },
      "phone kept it lower" to {
        PaceRules.phoneKept(120f, 60f) && PaceRules.phoneKept(120f, 90f) && !PaceRules.phoneKept(120f, 119.9f) &&
          !PaceRules.phoneKept(60f, 30f) && !PaceRules.phoneKept(120f, Float.NaN) && !PaceRules.phoneKept(120f, 0f)
      },
      "hint" to {
        val plan = PacePlan.from(JSONObject("""{"hint_setting":1,"hint_choice":1}"""))
        val junk = PacePlan.from(JSONObject("""{"hint_setting":7,"hint_choice":"1"}"""))
        plan.hintSetting == 1 && plan.hintChoice == 1 && junk.hintSetting == 0 && junk.hintChoice == 0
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
    Log.i("game", "pace checks: $passed passed, ${failed.size} failed")
    for (name in failed) Log.w("game", "pace check failed: $name")
  }
}
