package to.fenek.launcher.game

import android.util.Log

// Which requests of the mod's "Invite friends" bring the launcher over the game
// (InviteGate), checked on a real phone in debug builds only, like FpsChecks.
object InviteChecks {
  private const val NOW = 1_000_000L

  // The clock runs with the time unless a check moves them apart.
  private fun InviteGate.at(seq: Long, now: Long, written: Long = now) = take(seq, written, now, now)

  private val checks: List<Pair<String, () -> Boolean>> =
    listOf(
      "a press" to { InviteGate(3).at(4, NOW) },
      "left from an earlier run" to { !InviteGate(3).at(3, NOW) },
      "the same press again" to
        {
          val gate = InviteGate(0)
          gate.at(1, NOW) && !gate.at(1, NOW + 500)
        },
      "written long ago" to { !InviteGate(0).at(1, NOW, NOW - InviteGate.WAIT_MS - 1) },
      "written ahead of now" to { !InviteGate(0).at(1, NOW, NOW + InviteGate.WAIT_MS + 1) },
      "a time that is no time" to { !InviteGate(0).at(1, NOW, Long.MIN_VALUE) },
      "only a few a minute" to
        {
          val gate = InviteGate(0)
          (1L..100L).count { gate.at(it, NOW + it * 500) } == InviteGate.MOST
        },
      "again a minute later" to
        {
          val gate = InviteGate(0)
          (1L..5L).all { gate.at(it, NOW) } &&
            !gate.at(6, NOW + InviteGate.WINDOW_MS - 1) &&
            gate.at(7, NOW + InviteGate.WINDOW_MS)
        },
      "the clock set back opens nothing" to
        {
          val gate = InviteGate(0)
          (1L..5L).all { gate.at(it, NOW) } && !gate.take(6, NOW - 90_000, NOW - 90_000, NOW + 500)
        },
    )

  @JvmStatic
  fun run() {
    val failed = checks.filter { !it.second() }.map { it.first }
    Log.i("game", "invite checks: ${checks.size - failed.size} passed, ${failed.size} failed")
    for (name in failed) Log.w("game", "invite check failed: $name")
  }
}
