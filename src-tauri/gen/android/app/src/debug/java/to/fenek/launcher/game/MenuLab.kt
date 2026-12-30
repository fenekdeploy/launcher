package to.fenek.launcher.game

import android.util.Log
import android.view.SurfaceView

// Test Lab's play of 1.16.5 (LabPlay.MENU), in debug builds only: a game before 1.20 opens no
// world by itself and nobody touches the phone, so this presses its menu: "Singleplayer",
// the lab's world, the only one in the list (commands/lab_play.rs), and "Play Selected
// World". The places are the game's own pixels, where 1.16.5 draws them. A press with
// nothing under it does no harm, so the three go round from the start until the game holds
// the cursor: the player is in the world.
object MenuLab {
  // Between two presses, for the next screen to open, and after the last one, for the world.
  private const val SCREEN_MS = 3000L
  private const val WORLD_MS = 20_000L
  // A game that is not in the world by then is not going to be: LabPlay's play ends soon.
  private const val ROUNDS = 12

  @JvmStatic
  fun run(view: SurfaceView) {
    Thread(
        {
          try {
            for (round in 1..ROUNDS) {
              for (press in 0..2) {
                Thread.sleep(if (press == 0) WORLD_MS else SCREEN_MS)
                if (GameHost.grabbed()) {
                  Log.i("game", "menu lab: in the world")
                  return@Thread
                }
                press(view, press)
              }
              Log.i("game", "menu lab: round $round")
            }
          } catch (e: InterruptedException) {
            Thread.currentThread().interrupt()
          }
        },
        "menu-lab",
      )
      .apply { isDaemon = true }
      .start()
  }

  private fun press(view: SurfaceView, which: Int) {
    val frame = view.holder.surfaceFrame
    if (view.width <= 0 || view.height <= 0 || frame.width() <= 0 || frame.height() <= 0) return
    // The scale the game picks by itself: the largest that leaves it 320 by 240.
    val scale = minOf(frame.width() / 320, frame.height() / 240).coerceAtLeast(1)
    val middle = frame.width() / scale / 2
    val height = frame.height() / scale
    val (x, y) =
      when (which) {
        0 -> middle to height / 4 + 58
        1 -> middle to 66
        else -> middle - 79 to height - 42
      }
    // The host takes places of the screen, not of the game's frame (GameHost.frame).
    val screenX = x.toFloat() * scale * view.width / frame.width()
    val screenY = y.toFloat() * scale * view.height / frame.height()
    GameHost.pointer(2, 1, 0, screenX, screenY)
    Thread.sleep(100)
    GameHost.pointer(0, 1, 0, screenX, screenY)
    Thread.sleep(100)
    GameHost.pointer(1, 1, 0, screenX, screenY)
  }
}
