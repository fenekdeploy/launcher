package to.fenek.launcher.game

import android.util.Log
import kotlin.math.abs

// The gyroscope's arithmetic checked on a real phone, in debug builds only: the game
// screen runs these as it opens and says how many passed, and the phone lab's play test
// (.github/android-lab/play.mjs) fails on any that did not. The release build has none of it.
object GyroChecks {
  private const val MOUSE = 0.15f
  private const val STEP = 5_000_000L

  // The phone's own rates that make these screen rates at a display rotation.
  private fun device(sx: Float, sy: Float, sz: Float, rotation: Int): FloatArray =
    when (rotation) {
      1 -> floatArrayOf(-sy, sx, sz)
      2 -> floatArrayOf(-sx, -sy, sz)
      3 -> floatArrayOf(sy, -sx, sz)
      else -> floatArrayOf(sx, sy, sz)
    }

  // Turns the phone at these screen rates for `readings` readings STEP apart, and takes the
  // way every `perFrame` readings; gives the whole way.
  private fun turned(
    sx: Float,
    sy: Float,
    sz: Float,
    rotation: Int = 1,
    settings: GyroSettings = GyroSettings(on = true),
    readings: Int = 201,
    perFrame: Int = 1,
    step: Long = STEP,
  ): FloatArray {
    val turn = GyroTurn()
    turn.settings = settings
    turn.rotation = rotation
    val g = device(sx, sy, sz, rotation)
    val total = FloatArray(2)
    for (i in 0 until readings) {
      turn.add(g[0] + settings.bias[0], g[1] + settings.bias[1], g[2] + settings.bias[2], 1_000_000_000L + i * step)
      if ((i + 1) % perFrame == 0 || i == readings - 1) {
        val way = turn.take(MOUSE)
        total[0] += way[0]
        total[1] += way[1]
      }
    }
    return total
  }

  private fun near(a: Float, b: Float, within: Float = 0.01f) = abs(a - b) <= within * maxOf(1f, abs(b))

  private val checks: List<Pair<String, () -> Boolean>> =
    listOf(
      "mouse scale" to {
        near(GyroMath.degreesPerPixel(0.5f), 0.15f, 0.001f) &&
          GyroMath.degreesPerPixel(Float.NaN) == GyroMath.degreesPerPixel(0.5f) &&
          GyroMath.degreesPerPixel(5f) == GyroMath.degreesPerPixel(1f) &&
          GyroMath.degreesPerPixel(-1f) > 0f
      },
      "one second" to {
        // A turn to the left at 1 rad/s for a second: 57.3° at sensitivity 3 is 1146 pixels
        // to the left at 0.15° a pixel.
        val way = turned(0f, 1f, 0f)
        near(way[0], -57.29578f * 3f / MOUSE) && near(way[1], 0f)
      },
      "frame rate" to {
        val every = turned(0f, 1f, 0f, perFrame = 1)
        val fewer = turned(0f, 1f, 0f, perFrame = 7)
        val slower = turned(0f, 1f, 0f, readings = 51, step = 4 * STEP)
        near(every[0], fewer[0]) && near(every[0], slower[0])
      },
      "rotation" to {
        val left90 = turned(0f, 1f, 0f, rotation = 1)
        val left270 = turned(0f, 1f, 0f, rotation = 3)
        val up90 = turned(1f, 0f, 0f, rotation = 1)
        val up270 = turned(1f, 0f, 0f, rotation = 3)
        left90[0] < 0f && near(left90[0], left270[0]) && up90[1] < 0f && near(up90[1], up270[1]) &&
          near(up90[0], 0f) && near(left270[1], 0f)
      },
      "tilt" to {
        val tilt = turned(0f, 0f, 1f, settings = GyroSettings(on = true, steer = GyroSettings.TILT))
        val turnOnly = turned(0f, 0f, 1f)
        tilt[0] < 0f && near(tilt[0], -57.29578f * 3f / MOUSE) && near(turnOnly[0], 0f)
      },
      "invert" to {
        val usual = turned(1f, 0f, 0f)
        val inverted = turned(1f, 0f, 0f, settings = GyroSettings(on = true, invertY = true))
        usual[1] < 0f && near(inverted[1], -usual[1])
      },
      "sensitivity" to {
        val low = turned(0f, 1f, 0f, settings = GyroSettings(on = true, sensitivity = 1f))
        near(low[0], -57.29578f / MOUSE)
      },
      "junk readings" to {
        val turn = GyroTurn()
        turn.settings = GyroSettings(on = true)
        turn.add(0f, 0f, 0f, 1_000_000_000L)
        turn.add(Float.NaN, 1f, 0f, 1_005_000_000L)
        turn.add(1000f, 0f, 0f, 1_010_000_000L)
        turn.add(1f, 1f, 1f, 1_005_000_000L)
        turn.add(1f, 1f, 1f, 3_000_000_000L)
        turn.add(Float.POSITIVE_INFINITY, 0f, 0f, 3_005_000_000L)
        val way = turn.take(MOUSE)
        way[0] == 0f && way[1] == 0f && turn.take(0f).all { it == 0f } && turn.take(Float.NaN).all { it == 0f }
      },
      "frame limit" to {
        val way = turned(0f, 30f, 0f, readings = 9, perFrame = 9)
        near(way[0], -GyroMath.MAX_FRAME_DEGREES * 3f / MOUSE)
      },
      "reset" to {
        val turn = GyroTurn()
        turn.settings = GyroSettings(on = true)
        turn.add(0f, 0f, 1f, 1_000_000_000L)
        turn.add(0f, 0f, 1f, 1_005_000_000L)
        turn.reset()
        turn.add(0f, 0f, 1f, 1_010_000_000L)
        turn.take(MOUSE).all { it == 0f }
      },
      "bias" to {
        val bias = floatArrayOf(0.05f, -0.02f, 0.01f)
        val still = turned(0f, 0f, 0f, settings = GyroSettings(on = true, bias = bias))
        near(still[0], 0f) && near(still[1], 0f)
      },
      "steady" to {
        val big = turned(0f, 1f, 0f, settings = GyroSettings(on = true, steady = true), readings = 2)
        val bigPlain = turned(0f, 1f, 0f, readings = 2)
        val small = turned(0f, 0.01f, 0f, settings = GyroSettings(on = true, steady = true), readings = 2)
        val smallPlain = turned(0f, 0.01f, 0f, readings = 2)
        near(big[0], bigPlain[0]) && abs(small[0]) < abs(smallPlain[0]) / 2
      },
      "settings junk" to {
        val junk =
          GyroSettings.from(
            mapOf(
              "gyroOn" to "yes",
              "gyroMode" to "everything",
              "gyroSensitivity" to Float.NaN,
              "gyroSteer" to 3,
              "gyroInvertY" to 1,
              "gyroBiasX" to 5f,
              "gyroBiasY" to Float.NEGATIVE_INFINITY,
              "gyroBiasZ" to "0.05",
            ),
          )
        val big = GyroSettings.from(mapOf("gyroSensitivity" to 1e9f, "gyroOn" to true, "gyroMode" to "aiming"))
        !junk.on && junk.mode == GyroSettings.ALWAYS && junk.sensitivity == GyroSettings.USUAL_SENSITIVITY &&
          junk.steer == GyroSettings.TURN && !junk.invertY && junk.bias[0] == GyroSettings.MAX_BIAS &&
          junk.bias[1] == 0f && junk.bias[2] == 0f && big.sensitivity == GyroSettings.MAX_SENSITIVITY && big.on &&
          big.mode == GyroSettings.AIMING
      },
      "settings kept" to {
        val one = GyroSettings(true, GyroSettings.TOUCHING, 4.5f, GyroSettings.TILT, true, true, floatArrayOf(0.01f, -0.02f, 0.03f))
        val two = GyroSettings.from(one.values())
        two.on && two.mode == one.mode && two.sensitivity == one.sensitivity && two.steer == one.steer &&
          two.invertY && two.steady && two.bias.contentEquals(one.bias) && !GyroSettings().on
      },
      "calibration" to {
        val still = GyroCalibration()
        for (i in 0 until 200) still.add(0.02f + (if (i % 2 == 0) 0.01f else -0.01f), -0.01f, 0f)
        val (bias, said) = still.result()
        val moved = GyroCalibration()
        for (i in 0 until 200) moved.add(if (i == 100) 0.8f else 0f, 0f, 0f)
        val drifting = GyroCalibration()
        for (i in 0 until 200) drifting.add(0.3f, 0f, 0f)
        val few = GyroCalibration()
        for (i in 0 until 5) few.add(0f, 0f, 0f)
        said == GyroCalibration.DONE && bias != null && near(bias[0], 0.02f, 0.05f) &&
          moved.result().second == GyroCalibration.MOVED && drifting.result().second == GyroCalibration.MOVED &&
          few.result().second == GyroCalibration.FEW
      },
    )

  // Runs every check and says, in fixed words and numbers, how many passed and which did
  // not.
  @JvmStatic
  fun run() {
    val failed = ArrayList<String>()
    for ((name, check) in checks) {
      val passed =
        try {
          check()
        } catch (e: RuntimeException) {
          false
        }
      if (!passed) failed.add(name)
    }
    val passed = checks.size - failed.size
    val line = "gyro checks: $passed passed, ${failed.size} failed" + if (failed.isEmpty()) "" else ": ${failed.joinToString(", ")}"
    Log.i("game", line)
  }
}
