package to.fenek.launcher.game

import android.util.Log

// When the game counts as using the local network (GameLan), checked on a real phone in
// debug builds only, like FpsChecks.
object LanChecks {
  private val checks: List<Pair<String, Boolean>> =
    listOf(
      "the list of worlds" to LanRules.inUse(sequenceOf("Render thread", "LanServerDetect")),
      "a world open to LAN" to LanRules.inUse(sequenceOf("Server thread", "LanServerPinger")),
      "played alone" to !LanRules.inUse(sequenceOf("Render thread", "Server thread", "LanServer", "")),
      "no threads" to !LanRules.inUse(emptySequence()),
      "never asked" to LanRules.mayAsk(0L, 5L),
      "asked yesterday" to !LanRules.mayAsk(LanRules.WEEK_MS, LanRules.WEEK_MS + 86_400_000L),
      "asked a week ago" to LanRules.mayAsk(5L, 5L + LanRules.WEEK_MS),
      "the clock moved back" to LanRules.mayAsk(10L, 5L),
    )

  @JvmStatic
  fun run() {
    val failed = checks.filter { !it.second }.map { it.first }
    Log.i("game", "lan checks: ${checks.size - failed.size} passed, ${failed.size} failed")
    for (name in failed) Log.w("game", "lan check failed: $name")
  }
}
