package to.fenek.launcher.game

import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.max

// Looking around by turning the phone: the arithmetic,
// kept apart from Android so the debug build's checks (GyroChecks) run it as it is. The
// gyroscope gives how fast the phone turns; the turn is added up by the sensor's own times,
// turned into the cursor's way by the game's mouse sensitivity, and sent like a finger's.

// The player's gyroscope settings. They belong to the phone, not to an installation: they
// live in the app's own preferences (PREFS), never in launcher-touch.json or a layout code,
// so no one else's layout turns the gyroscope on.
class GyroSettings(
  val on: Boolean = false,
  val mode: String = ALWAYS,
  // Degrees the view turns for each degree the phone turns.
  val sensitivity: Float = USUAL_SENSITIVITY,
  // Left and right by turning the phone (TURN) or by tilting it like a wheel (TILT).
  val steer: String = TURN,
  val invertY: Boolean = false,
  // Smooths only the smallest movements (the hand's shake); larger ones go as they are.
  val steady: Boolean = false,
  // The drift found by calibration, in rad/s along the phone's own axes.
  val bias: FloatArray = FloatArray(3),
) {
  fun with(
    on: Boolean = this.on,
    mode: String = this.mode,
    sensitivity: Float = this.sensitivity,
    steer: String = this.steer,
    invertY: Boolean = this.invertY,
    steady: Boolean = this.steady,
    bias: FloatArray = this.bias,
  ) = GyroSettings(on, mode, sensitivity, steer, invertY, steady, bias.copyOf())

  // The settings as preferences keep them.
  fun values(): Map<String, Any> =
    mapOf(
      "gyroOn" to on,
      "gyroMode" to mode,
      "gyroSensitivity" to sensitivity,
      "gyroSteer" to steer,
      "gyroInvertY" to invertY,
      "gyroSteady" to steady,
      "gyroBiasX" to bias[0],
      "gyroBiasY" to bias[1],
      "gyroBiasZ" to bias[2],
    )

  companion object {
    const val PREFS = "gyro"

    // When it turns the view while the player is in the world: always, while a finger is on
    // the screen, or while aiming (using held with the crosshair, a finger on the world with
    // the tap schemes). Never in the game's menus.
    const val ALWAYS = "always"
    const val TOUCHING = "touching"
    const val AIMING = "aiming"
    val MODES = listOf(ALWAYS, TOUCHING, AIMING)
    const val TURN = "turn"
    const val TILT = "tilt"
    val STEERS = listOf(TURN, TILT)

    const val MIN_SENSITIVITY = 0.5f
    const val MAX_SENSITIVITY = 10f
    const val USUAL_SENSITIVITY = 3f

    // The most drift a calibration may keep, in rad/s (about 5.7° a second): a phone that
    // drifts more was not lying still.
    const val MAX_BIAS = 0.1f

    // Reads preferences as anyone could have written them: a value of the wrong kind, out
    // of bounds or not a number is the usual one.
    fun from(values: Map<String, *>): GyroSettings {
      fun flag(key: String) = values[key] as? Boolean ?: false
      fun word(key: String, allowed: List<String>) = (values[key] as? String)?.takeIf { it in allowed } ?: allowed[0]
      fun number(key: String): Float? = (values[key] as? Number)?.toFloat()?.takeIf { !it.isNaN() && !it.isInfinite() }
      val sensitivity = number("gyroSensitivity")?.coerceIn(MIN_SENSITIVITY, MAX_SENSITIVITY) ?: USUAL_SENSITIVITY
      val bias = FloatArray(3)
      for ((i, key) in listOf("gyroBiasX", "gyroBiasY", "gyroBiasZ").withIndex()) {
        bias[i] = number(key)?.coerceIn(-MAX_BIAS, MAX_BIAS) ?: 0f
      }
      return GyroSettings(
        on = flag("gyroOn"),
        mode = word("gyroMode", MODES),
        sensitivity = sensitivity,
        steer = word("gyroSteer", STEERS),
        invertY = flag("gyroInvertY"),
        steady = flag("gyroSteady"),
        bias = bias,
      )
    }
  }
}

object GyroMath {
  // Faster than any phone's gyroscope measures (about 2000° a second): a reading past it
  // is junk.
  const val MAX_RATE = 40f
  // A gap longer than this between two readings (the sensor paused, the game was away) is
  // not a turn: the next reading starts again.
  const val MAX_GAP_NANOS = 50_000_000L
  // The most the view turns in one frame, in degrees, whatever the readings say.
  const val MAX_FRAME_DEGREES = 30f

  // How many degrees the game turns the view for each pixel the cursor moves, from
  // options.txt's mouseSensitivity (0 to 1, 0.5 is «100 %»): the game multiplies the way
  // by 8 × (0.6 s + 0.2)³ and turns 0.15° for each of those.
  fun degreesPerPixel(mouseSensitivity: Float): Float {
    val s = if (mouseSensitivity.isNaN()) 0.5f else mouseSensitivity.coerceIn(0f, 1f)
    val f = 0.6f * s + 0.2f
    return 1.2f * f * f * f
  }

  // The phone's turn rates (rad/s about its own x, y and z, as Android gives them) as the
  // screen's: x to the screen's right, y to its top, z out of it, for the display's
  // rotation (Surface.ROTATION_0 to _270 as 0 to 3). At ROTATION_90 the phone lies turned
  // a quarter to the left (its top to the screen's left): its x points up the screen and
  // its y to the screen's left, so the screen's x is the phone's -y and its y the phone's
  // x; ROTATION_270 is the other way round. Android's own sensor samples map them so.
  fun screenRates(gx: Float, gy: Float, gz: Float, rotation: Int): FloatArray =
    when (rotation) {
      1 -> floatArrayOf(-gy, gx, gz)
      2 -> floatArrayOf(-gx, -gy, gz)
      3 -> floatArrayOf(gy, -gx, gz)
      else -> floatArrayOf(gx, gy, gz)
    }
}

// Adds up the phone's turn between frames, from the sensor's thread, and gives it to the
// frame as the cursor's way in pixels. Each reading counts by the time since the one before
// by the sensor's own clock, so the view turns as far at 30 frames a second as at 120.
class GyroTurn {
  @Volatile var settings = GyroSettings()
  // Surface.ROTATION_*, read again each time the screen turns.
  @Volatile var rotation = 1

  private val lock = Any()
  private var lastNanos = 0L
  // Degrees the view should turn: to the left and up are positive.
  private var yaw = 0f
  private var pitch = 0f
  private val steady = Steady()

  // A reading from the gyroscope: rad/s about the phone's axes, at `nanos` by its clock.
  fun add(gx: Float, gy: Float, gz: Float, nanos: Long) {
    synchronized(lock) {
      val last = lastNanos
      lastNanos = nanos
      if (!(gx.isFinite() && gy.isFinite() && gz.isFinite())) return
      if (abs(gx) > GyroMath.MAX_RATE || abs(gy) > GyroMath.MAX_RATE || abs(gz) > GyroMath.MAX_RATE) return
      if (last == 0L) return
      val gap = nanos - last
      if (gap <= 0 || gap > GyroMath.MAX_GAP_NANOS) return
      val now = settings
      val screen = GyroMath.screenRates(gx - now.bias[0], gy - now.bias[1], gz - now.bias[2], rotation)
      // Turning the phone to the left turns it about the screen's up axis; tilting it like a
      // wheel, about the axis out of the screen. Tilting its top towards the player turns
      // it about the screen's x and looks up.
      var left = if (now.steer == GyroSettings.TILT) screen[2] else screen[1]
      var up = screen[0]
      if (now.steady) {
        val smooth = steady.apply(left, up)
        left = smooth[0]
        up = smooth[1]
      }
      val seconds = gap / 1e9f
      yaw += left * seconds * DEGREES
      pitch += up * seconds * DEGREES
    }
  }

  // The turn since the last frame as the cursor's way in pixels (x to the right, y down),
  // at most MAX_FRAME_DEGREES, and starts adding up again.
  fun take(degreesPerPixel: Float): FloatArray {
    val taken =
      synchronized(lock) {
        val both = floatArrayOf(yaw, pitch)
        yaw = 0f
        pitch = 0f
        both
      }
    val left = taken[0]
    val up = taken[1]
    val now = settings
    if (!(degreesPerPixel > 0f)) return FloatArray(2)
    val limit = GyroMath.MAX_FRAME_DEGREES
    val k = now.sensitivity / degreesPerPixel
    val dx = -left.coerceIn(-limit, limit) * k
    val dy = -up.coerceIn(-limit, limit) * k * (if (now.invertY) -1f else 1f)
    return floatArrayOf(dx, dy)
  }

  // Drops what was added up and the last reading's time: when the gyroscope starts, when
  // the game comes back and when the screen turns, so the view does not jump.
  fun reset() {
    synchronized(lock) {
      lastNanos = 0L
      yaw = 0f
      pitch = 0f
      steady.clear()
    }
  }

  private companion object {
    // Degrees in a radian.
    const val DEGREES = 57.29578f
  }
}

// "Remove jitter": tiered smoothing. Below LOW rad/s a reading goes into a short average,
// above HIGH it goes as it is, and between them it is shared out, so a slow, deliberate turn
// is not held back and a hand's shake is.
class Steady {
  private val xs = FloatArray(SIZE)
  private val ys = FloatArray(SIZE)
  private var at = 0

  fun apply(x: Float, y: Float): FloatArray {
    val speed = hypot(x, y)
    val direct = ((speed - LOW) / (HIGH - LOW)).coerceIn(0f, 1f)
    xs[at] = x * (1 - direct)
    ys[at] = y * (1 - direct)
    at = (at + 1) % SIZE
    return floatArrayOf(x * direct + xs.average().toFloat(), y * direct + ys.average().toFloat())
  }

  fun clear() {
    xs.fill(0f)
    ys.fill(0f)
    at = 0
  }

  companion object {
    const val SIZE = 8
    const val LOW = 0.03f
    const val HIGH = 0.08f
  }
}

// Calibration: the phone lies still for two seconds and the average reading is its drift.
// A phone that moved meanwhile, or drifts more than MAX_BIAS, keeps nothing.
class GyroCalibration {
  private val samples = ArrayList<FloatArray>()

  fun add(gx: Float, gy: Float, gz: Float) {
    if (!(gx.isFinite() && gy.isFinite() && gz.isFinite())) return
    if (samples.size < MAX_SAMPLES) samples.add(floatArrayOf(gx, gy, gz))
  }

  // The drift, or why there is none: FEW readings, or the phone MOVED.
  fun result(): Pair<FloatArray?, String> {
    if (samples.size < MIN_SAMPLES) return null to FEW
    val mean = FloatArray(3)
    for (s in samples) for (i in 0..2) mean[i] += s[i] / samples.size
    var most = 0f
    for (s in samples) for (i in 0..2) most = max(most, abs(s[i] - mean[i]))
    if (most > STILL) return null to MOVED
    if (mean.any { abs(it) > GyroSettings.MAX_BIAS }) return null to MOVED
    return mean to DONE
  }

  companion object {
    const val DONE = "done"
    const val FEW = "few"
    const val MOVED = "moved"
    // How long the phone lies still, and the readings that takes at the least and the most.
    const val MILLIS = 2000L
    const val MIN_SAMPLES = 40
    const val MAX_SAMPLES = 2000
    // A reading this far from the average (rad/s, about 6° a second) is the phone moving.
    const val STILL = 0.1f
  }
}
