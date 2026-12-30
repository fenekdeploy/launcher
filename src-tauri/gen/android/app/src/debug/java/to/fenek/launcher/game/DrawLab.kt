package to.fenek.launcher.game

import android.util.Log
import java.io.File
import java.io.IOException

// Test Lab's looks at a phone that draws slowly (LabPlay.LOOKS), in debug builds only: one
// play of about seven minutes answers several questions, since a phone of the free plan is
// one play a day. The game host notes the drawing thread's native code all the way
// (`game.native`), and the running game changes at fixed times, each change said in the
// log: at half the resolution the frames stay if the graphics chip was not the limit, and
// with the game's own F1 its interface is drawn no more. The plain game comes back between
// the two, so heat does not pass for an effect.
object DrawLab {
  private const val F1 = 131 // KeyEvent.KEYCODE_F1

  // Seconds since the game's start, its word for the log, what changes.
  private class Change(val at: Long, val word: String, val percent: Int? = null, val interfaceKey: Boolean = false)

  private val CHANGES =
    listOf(
      Change(140, "half resolution", percent = 50),
      Change(200, "plain", percent = 100),
      Change(260, "no interface", interfaceKey = true),
      Change(320, "plain again", interfaceKey = true),
    )

  @JvmStatic
  fun run(run: File, onPercent: (Int) -> Unit) {
    Thread(
        {
          try {
            File(run, "game.native").writeText("\n")
            var passed = 0L
            for (change in CHANGES) {
              Thread.sleep((change.at - passed) * 1000)
              passed = change.at
              Log.i("game", "draw lab: ${change.word}")
              change.percent?.let(onPercent)
              if (change.interfaceKey) {
                GameHost.key(F1, 0, 0)
                Thread.sleep(60)
                GameHost.key(F1, 1, 0)
              }
            }
          } catch (e: IOException) {
            Log.w("game", "draw lab: the run's folder cannot be written")
          } catch (e: InterruptedException) {
            Thread.currentThread().interrupt()
          }
        },
        "draw-lab",
      )
      .apply { isDaemon = true }
      .start()
  }
}
