package to.fenek.launcher.game

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.min

// The arrow in the game's menus: a finger moves it
// like a touchpad, a tap clicks at its tip, a hold picks up and drags. The arithmetic, kept
// apart from Android so the debug build's checks (PointerChecks) run it as it is.

// The player's arrow settings. They belong to the phone, not to an installation: they live
// in the app's own preferences (PREFS), like the gyroscope's.
class PointerSettings(
  // The arrow in the menus, or the finger itself as the mouse (the usual).
  val arrow: Boolean = false,
  // The arrow's size in dp, one of SIZES.
  val size: Int = USUAL_SIZE,
  // How far the arrow goes for the finger's way, percent.
  val speed: Int = USUAL_SPEED,
  // The arrow stops in a container slot's middle, where the skins mod says the slots are.
  val snap: Boolean = true,
) {
  fun with(arrow: Boolean = this.arrow, size: Int = this.size, speed: Int = this.speed, snap: Boolean = this.snap) =
    PointerSettings(arrow, size, speed, snap)

  // The settings as preferences keep them.
  fun values(): Map<String, Any> = mapOf("pointerArrow" to arrow, "pointerSize" to size, "pointerSpeed" to speed, "pointerSnap" to snap)

  override fun equals(other: Any?) =
    other is PointerSettings && other.arrow == arrow && other.size == size && other.speed == speed && other.snap == snap

  override fun hashCode() = (if (arrow) 1 else 0) + 31 * size + 961 * speed + (if (snap) 29791 else 0)

  companion object {
    const val PREFS = "pointer"
    val SIZES = listOf(20, 28, 36)
    const val USUAL_SIZE = 28
    const val MIN_SPEED = 50
    const val MAX_SPEED = 200
    const val SPEED_STEP = 25
    const val USUAL_SPEED = 100

    // Reads preferences as anyone could have written them: a value of the wrong kind or
    // out of bounds is the usual one.
    fun from(values: Map<String, *>): PointerSettings {
      val arrow = values["pointerArrow"] as? Boolean ?: false
      val size = (values["pointerSize"] as? Int)?.takeIf { it in SIZES } ?: USUAL_SIZE
      val speed =
        (values["pointerSpeed"] as? Int)?.takeIf { it in MIN_SPEED..MAX_SPEED && (it - MIN_SPEED) % SPEED_STEP == 0 } ?: USUAL_SPEED
      val snap = values["pointerSnap"] as? Boolean ?: true
      return PointerSettings(arrow, size, speed, snap)
    }
  }
}

object PointerMath {
  // A tap: let go within TAP_MS, having moved no more than TAP_SLOP dp. A hold: still for
  // HOLD_MS, then the left button is down until the finger lets go.
  const val TAP_MS = 250L
  const val TAP_SLOP = 8f
  const val HOLD_MS = 300L

  // Faster than SLOW dp a millisecond, the arrow goes further than the finger, up to
  // MOST_GAIN times at FAST: a slow finger aims, a quick one crosses the screen.
  private const val SLOW = 0.3f
  private const val FAST = 2.0f
  private const val MOST_GAIN = 2.5f

  // How much further than the finger the arrow goes, for a move of `dx`, `dy` dp in `ms`.
  fun gain(dx: Float, dy: Float, ms: Long, speed: Int): Float {
    val base = speed.coerceIn(PointerSettings.MIN_SPEED, PointerSettings.MAX_SPEED) / 100f
    if (ms <= 0) return base
    val rate = hypot(dx, dy) / ms
    if (rate <= SLOW) return base
    val share = min(1f, (rate - SLOW) / (FAST - SLOW))
    return base * (1f + (MOST_GAIN - 1f) * share)
  }

  // The arrow's next place: moved by the finger's way times the gain, kept on the screen.
  fun moved(x: Float, y: Float, dx: Float, dy: Float, gain: Float, width: Float, height: Float): Pair<Float, Float> {
    val nx = (x + dx * gain).coerceIn(0f, maxOf(0f, width - 1))
    val ny = (y + dy * gain).coerceIn(0f, maxOf(0f, height - 1))
    return nx to ny
  }

  // Whether a finger that came down `ms` ago and went `dx`, `dy` dp from there was a tap.
  fun tap(ms: Long, dx: Float, dy: Float): Boolean = ms < TAP_MS && abs(dx) <= TAP_SLOP && abs(dy) <= TAP_SLOP && hypot(dx, dy) <= TAP_SLOP

  // Whether a finger still down after `ms`, gone `dx`, `dy` dp, now holds.
  fun hold(ms: Long, dx: Float, dy: Float): Boolean = ms >= HOLD_MS && hypot(dx, dy) <= TAP_SLOP
}

// Where an open container's slots are, as the skins mod says it in the run's `slots`
// file: the menus' size in the game's units, then each slot's top left corner.
class GameSlots(val width: Int, val height: Int, val corners: IntArray) {
  override fun equals(other: Any?) =
    other is GameSlots && other.width == width && other.height == height && other.corners.contentEquals(corners)

  // Whether a slot is inside a rectangle of a view `across` by `down`.
  fun hits(left: Float, top: Float, right: Float, bottom: Float, across: Float, down: Float): Boolean {
    if (across <= 0f || down <= 0f) return false
    val x = width / across
    val y = height / down
    for (i in 0 until corners.size - 1 step 2) {
      val inX = corners[i] < right * x && corners[i] + SLOT > left * x
      if (inX && corners[i + 1] < bottom * y && corners[i + 1] + SLOT > top * y) return true
    }
    return false
  }

  override fun hashCode() = width + 31 * height + 961 * corners.contentHashCode()

  companion object {
    // A slot is drawn 16 units wide, one apart from the next: its cell is 18.
    const val SLOT = 16
    const val MOST = 400
    const val MOST_BYTES = 8192

    // The file's line, or null for anything but what the mod writes: two sizes, then
    // pairs of corners inside them, at most MOST.
    fun from(line: String): GameSlots? {
      if (line.length > MOST_BYTES) return null
      val words = line.trim().split(' ')
      if (words.size < 4 || words.size % 2 != 0 || words.size > 2 + 2 * MOST) return null
      val numbers = IntArray(words.size)
      for (i in words.indices) {
        val word = words[i]
        if (word.isEmpty() || word.length > 6 || !word.all { it in '0'..'9' }) return null
        numbers[i] = word.toInt()
      }
      val width = numbers[0]
      val height = numbers[1]
      if (width < 1 || height < 1) return null
      for (i in 2 until numbers.size step 2) {
        if (numbers[i] > width || numbers[i + 1] > height) return null
      }
      return GameSlots(width, height, numbers.copyOfRange(2, numbers.size))
    }
  }
}

object PointerSnap {
  // How far round a slot's picture the arrow still counts as in it, in the game's units:
  // half the gap to the next slot.
  private const val ROUND = 1

  // The middle of the slot the arrow at `x`, `y` (pixels of a view `width` by `height`)
  // is in, in the view's pixels, or null when it is in none.
  fun snapped(slots: GameSlots?, x: Float, y: Float, width: Float, height: Float): Pair<Float, Float>? {
    if (slots == null || width <= 0f || height <= 0f) return null
    val sx = width / slots.width
    val sy = height / slots.height
    val gx = x / sx
    val gy = y / sy
    var best: Pair<Float, Float>? = null
    var bestFar = Float.MAX_VALUE
    val c = slots.corners
    for (i in 0 until c.size - 1 step 2) {
      val left = c[i] - ROUND
      val top = c[i + 1] - ROUND
      val right = c[i] + GameSlots.SLOT + ROUND
      val bottom = c[i + 1] + GameSlots.SLOT + ROUND
      if (gx < left || gx >= right || gy < top || gy >= bottom) continue
      val mx = c[i] + GameSlots.SLOT / 2f
      val my = c[i + 1] + GameSlots.SLOT / 2f
      val far = hypot(gx - mx, gy - my)
      if (far < bestFar) {
        bestFar = far
        best = (mx * sx) to (my * sy)
      }
    }
    return best
  }
}
