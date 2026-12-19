package to.fenek.launcher.game

import android.graphics.Rect
import android.os.Build
import android.util.Log
import android.view.View
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import kotlin.math.roundToInt

// Keeps what the player types in sight over the phone's keyboard: chat at the bottom,
// signs, books and search fields. The game screen is full-screen, so Android does not
// shrink it for the keyboard; this lifts the game's picture by as much of it as the
// keyboard covers, and the game host moves touches by the same amount (GameHost.lift).
// An SDL game that says where its text field is (SDL_SetTextInputArea) is lifted only
// until that field clears the keyboard. A floating keyboard covers nothing and lifts
// nothing. The surface is a SurfaceView, which follows its view's translation.
class KeyboardLift(
  private val root: View,
  private val picture: View,
  // The game frame's height against the screen's: the text field's place is in
  // the frame's pixels.
  private val frameY: () -> Float,
) {
  private var lift = 0
  private var covered = 0
  private val seen = Rect()

  init {
    if (Build.VERSION.SDK_INT >= 30) {
      // Android 11 and newer say how much of the window the keyboard covers.
      ViewCompat.setOnApplyWindowInsetsListener(root) { _, insets ->
        val ime = insets.getInsets(WindowInsetsCompat.Type.ime()).bottom
        update(if (insets.isVisible(WindowInsetsCompat.Type.ime())) ime else 0)
        insets
      }
    } else {
      // Older Android sends a full-screen window no keyboard insets: the part of the
      // window still in view says it. A strip under an eighth of the window is the
      // navigation bar, not a keyboard.
      root.viewTreeObserver.addOnGlobalLayoutListener {
        root.getWindowVisibleDisplayFrame(seen)
        val at = IntArray(2)
        root.getLocationOnScreen(at)
        val hidden = at[1] + root.height - seen.bottom
        update(if (hidden > root.height / 8) hidden else 0)
      }
    }
  }

  private fun update(keyboard: Int) {
    val now = keyboard.coerceIn(0, root.height)
    val next = if (now == 0) 0 else lift(now)
    if (now == covered && next == lift) return
    covered = now
    if (next != lift) {
      lift = next
      picture.translationY = -next.toFloat()
      GameHost.lift(next)
    }
    // Numbers only, for the phone lab.
    Log.i("game", "keyboard: covers $now, lift $next")
  }

  private fun lift(keyboard: Int): Int {
    val bottom = GameHost.textArea()
    if (bottom < 0) return keyboard
    val scale = frameY().takeIf { it.isFinite() && it > 0f } ?: 1f
    // The field's bottom on the screen, with a little room under it.
    val field = (bottom / scale + ROOM_DP * root.resources.displayMetrics.density).roundToInt()
    return (field - (root.height - keyboard)).coerceIn(0, keyboard)
  }

  private companion object {
    const val ROOM_DP = 8
  }
}
