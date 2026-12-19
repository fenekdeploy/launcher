package to.fenek.launcher.game

import android.view.InputDevice
import android.view.MotionEvent
import android.view.View

// A mouse on a Chromebook, a tablet or a phone with one plugged in (stage 16). In the
// menus it is a pointer like any other; while the game holds the cursor (looking around)
// the view captures it, so it turns the camera without stopping at the screen's edge.
// Captured, Android hands over how far the mouse moved; the game host takes positions and
// turns them back into moves from the last position it got (glfw.c pointer_event,
// sdl.c pointer), so the moves are added up from the mouse's last place on the screen.
class MouseCapture(
  private val view: View,
  private val button: (Int) -> Int,
  private val grabbed: () -> Boolean,
) {
  // A mouse moved or pressed in this game: only then is anything captured.
  var seen = false
  private var x = 0f
  private var y = 0f
  private var lastX = 0f
  private var lastY = 0f
  // When a mouse event last asked for the capture again (see at).
  private var askedAt = 0L

  init {
    view.setOnCapturedPointerListener { _, event -> captured(event) }
  }

  /**
   * A mouse's place on the screen while it is not captured. A mouse plugged in while the
   * game already holds the cursor, or one Android let go of without a focus change (the
   * keyboard closing, a refused request), sends its events here: while the game wants the
   * cursor it is asked for again, at most twice a second, so a phone that keeps refusing
   * is not asked on every move. A touchpad (`mouse` false) is never asked for here.
   */
  fun at(atX: Float, atY: Float, mouse: Boolean) {
    seen = true
    if (atX.isFinite() && atY.isFinite()) {
      lastX = atX
      lastY = atY
    }
    val now = android.os.SystemClock.uptimeMillis()
    if (mouse && now - askedAt >= ASK_AGAIN_MS && !view.hasPointerCapture() && grabbed()) {
      askedAt = now
      follow(true)
    }
  }

  /** Captures while the game holds the cursor and the window has focus, else lets go. */
  fun follow(grabbed: Boolean) {
    val want = grabbed && seen && view.hasWindowFocus()
    if (want && !view.hasPointerCapture()) {
      x = lastX
      y = lastY
      view.requestPointerCapture()
    } else if (!want && view.hasPointerCapture()) {
      view.releasePointerCapture()
    }
  }

  private fun captured(event: MotionEvent): Boolean {
    // A touchpad captured gives its fingers' places, not moves: it stays the system's.
    if (!event.isFromSource(InputDevice.SOURCE_MOUSE_RELATIVE)) return false
    when (event.actionMasked) {
      MotionEvent.ACTION_MOVE, MotionEvent.ACTION_HOVER_MOVE -> {
        var dx = event.x
        var dy = event.y
        for (i in 0 until event.historySize) {
          dx += event.getHistoricalX(i)
          dy += event.getHistoricalY(i)
        }
        if (!dx.isFinite() || !dy.isFinite()) return true
        x += dx
        y += dy
        GameHost.pointer(2, 1, 0, x, y)
      }
      MotionEvent.ACTION_BUTTON_PRESS -> GameHost.pointer(0, 1, button(event.actionButton), x, y)
      MotionEvent.ACTION_BUTTON_RELEASE -> GameHost.pointer(1, 1, button(event.actionButton), x, y)
      MotionEvent.ACTION_SCROLL ->
        GameHost.scroll(event.getAxisValue(MotionEvent.AXIS_HSCROLL), event.getAxisValue(MotionEvent.AXIS_VSCROLL))
    }
    return true
  }

  private companion object {
    const val ASK_AGAIN_MS = 500L
  }
}
