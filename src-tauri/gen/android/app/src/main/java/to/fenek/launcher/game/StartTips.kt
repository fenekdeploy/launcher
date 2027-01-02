package to.fenek.launcher.game

import org.json.JSONArray

/** A tip of the start screen, its words in the launcher's language. */
data class StartTip(val id: String, val text: String)

// Which of the launch's tips (src-tauri/src/start_tips.rs) this phone shows now, apart from
// Android, so the debug checks (TipChecks) can test it: the core leaves out what it knows
// not to fit, and here goes the rest.
object StartTips {
  // How many starts each tip was shown on, by its ID: the phone's own.
  const val PREFS = "start-tips"
  // A tip a player has seen this often is not shown again.
  const val TIMES = 2
  const val SHOWN_MS = 8000L
  private const val MAX = 32
  private const val MAX_TEXT = 256
  private val ID = Regex("^[a-zA-Z]{1,32}$")

  fun from(json: JSONArray?): List<StartTip> {
    if (json == null) return listOf()
    val tips = ArrayList<StartTip>()
    for (i in 0 until minOf(json.length(), MAX)) {
      val one = json.optJSONObject(i) ?: continue
      val id = one.opt("id") as? String ?: continue
      val text = one.opt("text") as? String ?: continue
      if (!ID.matches(id) || tips.any { it.id == id }) continue
      if (text.isBlank() || text.length > MAX_TEXT || text.any { it < ' ' }) continue
      tips += StartTip(id, text)
    }
    return tips
  }

  /**
   * The tips to show, in their order: `fastHz` is the higher rate the player may turn on
   * (null when there is none, or it is on), `seen` how often a tip was shown before.
   */
  fun pick(tips: List<StartTip>, fastHz: Int?, gyro: Boolean, gamepad: Boolean, seen: (String) -> Int): List<StartTip> =
    tips
      .filter {
        when (it.id) {
          "fastScreen" -> fastHz != null
          "gyro" -> gyro
          "gamepad" -> gamepad
          else -> true
        } && seen(it.id) < TIMES
      }
      .map { if (fastHz == null) it else it.copy(text = it.text.replace("{hz}", fastHz.toString())) }
}
