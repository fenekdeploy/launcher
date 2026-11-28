package to.fenek.launcher.game

import android.content.Context
import android.hardware.Sensor
import android.hardware.SensorEvent
import android.hardware.SensorEventListener
import android.hardware.SensorManager
import android.os.Handler
import android.os.HandlerThread
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import to.fenek.launcher.BuildConfig
import java.util.Locale
import kotlin.math.hypot
import kotlin.math.roundToInt

// What the phone lab asks of the gyroscope (stage 3), in debug builds only (the
// debug source set's GyroLab, driven by a file the lab writes): OFF, REAL (on, with the
// sensor), FAKE (on, with made-up turn rates in place of the sensor's), or null for the
// player's own settings. A release build has no GyroLab, so nothing here ever answers.
interface GyroLabControl {
  fun word(): String?

  // The made-up rates while the word is FAKE, in rad/s along the phone's axes.
  fun rates(): FloatArray

  companion object {
    const val OFF = "off"
    const val REAL = "real"
    const val FAKE = "fake"
  }
}

// The gyroscope's side on Android: listens to TYPE_GYROSCOPE on a thread of its own
// only while the view should turn by it (TouchControls says when: the gyroscope is on, the
// game holds the cursor, the game's screen is in front and the mode's condition holds), and
// stops otherwise, so it costs no battery in the menus, on pause or with the game away. Its
// readings never leave the phone: nothing of them is logged, counted or sent.
class GyroLook(context: Context) : SensorEventListener {
  private val manager = context.getSystemService(SensorManager::class.java)
  private val sensor: Sensor? = manager?.getDefaultSensor(Sensor.TYPE_GYROSCOPE)
  private val prefs = context.getSharedPreferences(GyroSettings.PREFS, Context.MODE_PRIVATE)
  private val turn = GyroTurn()
  private var thread: HandlerThread? = null
  private var listening = false
  private val lab: GyroLabControl? = if (BuildConfig.DEBUG) labFor(context) else null
  private var labWord: String? = null
  // While the lab's rates turn the view: the way taken, for its check.
  private var labPixels = 0f
  private var labDegreesPerPixel = 0f
  // And its frames: those that turned, and why the others did not (fixed words).
  private var labFrames = 0
  private val labIdle = LinkedHashMap<String, Int>()

  // Whether the phone has a gyroscope: without one its settings are not shown.
  val present: Boolean get() = sensor != null

  var settings: GyroSettings = read()
    private set

  private fun read(): GyroSettings =
    try {
      GyroSettings.from(prefs.all)
    } catch (e: RuntimeException) {
      GyroSettings()
    }

  // The settings a frame goes by: the player's, or in the phone lab's debug build its word
  // over them (on and always, or off).
  fun current(): GyroSettings {
    val word = lab?.word()
    if (word != labWord) {
      if (labWord == GyroLabControl.FAKE) {
        Log.i(
          TAG,
          "gyro lab: turned ${labPixels.roundToInt()} px, " +
            "${String.format(Locale.ROOT, "%.4f", labDegreesPerPixel)} degrees a px, " +
            "sensitivity ${String.format(Locale.ROOT, "%.1f", settings.sensitivity)}, " +
            "frames $labFrames" + labIdle.entries.joinToString("") { ", ${it.key} ${it.value}" },
        )
      }
      if (word == GyroLabControl.REAL) {
        sensor?.let { Log.i(TAG, "gyro lab: sensor ${String.format(Locale.ROOT, "%.2f", it.power)} mA, every ${it.minDelay} us at the most") }
      }
      labPixels = 0f
      labDegreesPerPixel = 0f
      labFrames = 0
      labIdle.clear()
      labWord = word
      // The readings come from somewhere else now.
      stop()
    }
    return when (word) {
      null -> settings
      GyroLabControl.OFF -> settings.with(on = false)
      else -> settings.with(on = true, mode = GyroSettings.ALWAYS)
    }
  }

  // Reads the settings again (after the player changed them).
  fun reload() {
    settings = read()
    turn.settings = settings
  }

  fun save(next: GyroSettings) {
    val edit = prefs.edit()
    for ((key, value) in next.values()) {
      when (value) {
        is Boolean -> edit.putBoolean(key, value)
        is Float -> edit.putFloat(key, value)
        is String -> edit.putString(key, value)
      }
    }
    edit.apply()
    settings = next
    turn.settings = next
  }

  // Each frame: listens while `active`, at the display's `rotation` (Surface.ROTATION_*). A
  // new rotation drops what was added up, so the view does not jump as the screen turns.
  // `idle` says in a fixed word why a frame is not active, for the lab's turn.
  fun follow(active: Boolean, rotation: Int, idle: String = "") {
    if (labWord == GyroLabControl.FAKE) {
      if (active) labFrames++ else labIdle[idle] = (labIdle[idle] ?: 0) + 1
    }
    if (rotation != turn.rotation) {
      turn.rotation = rotation
      turn.reset()
    }
    if (active) start() else stop()
  }

  // The turn since the last frame, as the cursor's way in pixels.
  fun take(degreesPerPixel: Float): FloatArray {
    val way = turn.take(degreesPerPixel)
    if (labWord == GyroLabControl.FAKE) {
      labPixels += hypot(way[0], way[1])
      labDegreesPerPixel = degreesPerPixel
    }
    return way
  }

  private fun start() {
    if (listening) return
    if (labWord == GyroLabControl.FAKE) {
      startFake()
      return
    }
    val gyro = sensor ?: return
    val sensors = manager ?: return
    turn.settings = settings
    turn.reset()
    val looper = HandlerThread("gyro").also { it.start() }
    thread = looper
    val handler = Handler(looper.looper)
    // Up to 200 readings a second, which needs no permission (HIGH_SAMPLING_RATE_SENSORS
    // is for faster ones); a system that still refuses gets the game's usual rate.
    listening =
      try {
        sensors.registerListener(this, gyro, RATE_MICROS, handler)
      } catch (e: SecurityException) {
        sensors.registerListener(this, gyro, SensorManager.SENSOR_DELAY_GAME, handler)
      }
    if (!listening) {
      looper.quitSafely()
      thread = null
      Log.w(TAG, "gyro: the sensor did not start")
    }
  }

  // The lab's made-up rates, 200 a second on a thread of their own, with the drift the
  // calibration kept added so the turn comes out as the rates say.
  private fun startFake() {
    val from = lab ?: return
    turn.settings = settings
    turn.reset()
    val looper = HandlerThread("gyro-lab").also { it.start() }
    thread = looper
    val handler = Handler(looper.looper)
    val bias = settings.bias.copyOf()
    handler.post(
      object : Runnable {
        override fun run() {
          val r = from.rates()
          turn.add(r[0] + bias[0], r[1] + bias[1], r[2] + bias[2], SystemClock.elapsedRealtimeNanos())
          handler.postDelayed(this, RATE_MICROS / 1000L)
        }
      },
    )
    listening = true
    faking = true
  }

  private var faking = false

  fun stop() {
    if (!listening) return
    if (!faking) manager?.unregisterListener(this)
    faking = false
    listening = false
    thread?.quitSafely()
    thread = null
    turn.reset()
  }

  // Calibration (stage 2): the phone lies still for GyroCalibration.MILLIS while a listener
  // and a thread of its own (the editor is open, so the turning one is stopped) gather the
  // readings; then `done` gets, on the main thread, the drift or why there is none. False
  // when the sensor does not start.
  private val main = Handler(Looper.getMainLooper())
  private var calibrating: SensorEventListener? = null
  private var calibrationThread: HandlerThread? = null

  fun calibrate(done: (FloatArray?, String) -> Unit): Boolean {
    cancelCalibration()
    val gyro = sensor ?: return false
    val sensors = manager ?: return false
    val counting = GyroCalibration()
    val listener =
      object : SensorEventListener {
        override fun onSensorChanged(event: SensorEvent) {
          if (event.values.size >= 3) counting.add(event.values[0], event.values[1], event.values[2])
        }

        override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}
      }
    val looper = HandlerThread("gyro-calibration").also { it.start() }
    val handler = Handler(looper.looper)
    val started =
      try {
        sensors.registerListener(listener, gyro, RATE_MICROS, handler)
      } catch (e: SecurityException) {
        sensors.registerListener(listener, gyro, SensorManager.SENSOR_DELAY_GAME, handler)
      }
    if (!started) {
      looper.quitSafely()
      return false
    }
    calibrating = listener
    calibrationThread = looper
    // On the readings' own thread, so the last of them is in before the result.
    handler.postDelayed(
      {
        sensors.unregisterListener(listener)
        val (bias, why) = counting.result()
        main.post {
          if (calibrating !== listener) return@post
          calibrating = null
          calibrationThread = null
          looper.quitSafely()
          Log.i(TAG, "gyro: calibration $why")
          done(bias, why)
        }
      },
      GyroCalibration.MILLIS,
    )
    return true
  }

  // Stops a calibration under way; its `done` is not called.
  fun cancelCalibration() {
    val listener = calibrating ?: return
    manager?.unregisterListener(listener)
    calibrating = null
    calibrationThread?.quitSafely()
    calibrationThread = null
  }

  override fun onSensorChanged(event: SensorEvent) {
    if (event.values.size < 3) return
    turn.add(event.values[0], event.values[1], event.values[2], event.timestamp)
  }

  override fun onAccuracyChanged(sensor: Sensor?, accuracy: Int) {}

  private companion object {
    const val TAG = "game"
    const val RATE_MICROS = 5000

    fun labFor(context: Context): GyroLabControl? =
      try {
        Class.forName("to.fenek.launcher.game.GyroLab").getConstructor(Context::class.java).newInstance(context) as? GyroLabControl
      } catch (e: ReflectiveOperationException) {
        null
      }
  }
}
