package to.fenek.launcher.game

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import android.view.Display
import android.view.Surface
import org.json.JSONObject
import to.fenek.launcher.BuildConfig
import java.io.File
import kotlin.math.abs
import kotlin.math.roundToInt

// Steady frames on the phone: the screen's refresh rate, Android's sustained
// performance mode, and through the game host the frame hint and the big cores.
//
// A strong phone gets its screen's highest rate up to 120 Hz, any other exactly 60 Hz
// (60 frames on a 90 Hz screen land on it unevenly); the player's "Screen refresh rate"
// in Controls can say 60 Hz or the highest instead. While the phone is hot or saves its
// battery the screen goes back to 60 Hz, and up again only after it has been cool for two
// minutes. The launch's `pace` says how strong the phone is, the bounds the update server
// may tune, and which parts it turned off for this phone (phone.rs, PhonePace).
//
// Some phones keep a game below the rate it asks for by their maker's own rule (an Honor
// at 60 Hz). The screen's real rate is looked at after each ask; when it stays lower,
// Controls says the phone decided so and shows the way to the phone's own setting, named
// as the launch's hint says.

/** The launch's part: whether the phone is strong, the highest rate, heat bounds, parts off. */
class PacePlan(
  val strong: Boolean = false,
  val maxHz: Int = PaceRules.MAX_HZ,
  // PowerManager's thermal status from which the phone is hot (2: moderate).
  val hotStatus: Int = 2,
  val coolSeconds: Int = 120,
  val off: Set<String> = setOf(),
  // Which of the phone's setting names (TouchWords.rateSettings, rateChoices) to show.
  val hintSetting: Int = 0,
  val hintChoice: Int = 0,
) {
  fun on(part: String) = part !in off

  companion object {
    val PARTS = setOf(PaceRules.RATE, PaceRules.HINT, PaceRules.SUSTAINED, PaceRules.CORES, PaceRules.THREADS)

    /** The launch's `pace`, each value bounded; the usual plan for anything not right. */
    fun from(json: JSONObject?): PacePlan {
      if (json == null) return PacePlan()
      val usual = PacePlan()
      fun whole(name: String, low: Int, high: Int, otherwise: Int): Int {
        val value = json.opt(name)
        return if (value is Int && value in low..high) value else otherwise
      }
      val off = mutableSetOf<String>()
      json.optJSONArray("off")?.let { list ->
        for (i in 0 until minOf(list.length(), PARTS.size)) list.optString(i).takeIf { it in PARTS }?.let { off += it }
      }
      return PacePlan(
        strong = json.optBoolean("strong", false),
        maxHz = whole("max_hz", 60, 144, usual.maxHz),
        hintSetting = whole("hint_setting", 0, 1, 0),
        hintChoice = whole("hint_choice", 0, 1, 0),
        hotStatus = whole("hot_status", 1, 6, usual.hotStatus),
        coolSeconds = whole("cool_seconds", 30, 900, usual.coolSeconds),
        off = off,
      )
    }
  }
}

/** What the screen runs at now, why it is held lower, if it is, and the rate asked for. */
data class PaceNow(val hz: Int, val held: String?, val asked: Int = hz)

// The rules, apart from Android, so the debug checks (PaceChecks) can test them.
object PaceRules {
  const val MAX_HZ = 120
  // The player's choices.
  const val AUTO = "auto"
  const val SIXTY = "60"
  const val MOST = "max"
  val CHOICES = listOf(AUTO, SIXTY, MOST)
  // The parts the update server may turn off for a phone.
  const val RATE = "rate"
  const val HINT = "hint"
  const val SUSTAINED = "sustained"
  const val CORES = "cores"
  const val THREADS = "threads"
  // Why the screen is held at 60 Hz.
  const val HOT = "hot"
  const val SAVER = "saver"
  // The phone itself keeps the screen lower than asked.
  const val PHONE = "phone"

  fun choice(value: String?): String = value?.takeIf { it in CHOICES } ?: AUTO

  /** The rates of `rates` the game may have: 30 Hz to `maxHz`, each once, lowest first. */
  fun usable(rates: List<Float>, maxHz: Int): List<Float> =
    rates.filter { it.isFinite() && it >= 29.5f && it <= maxHz + 0.5f }.sortedBy { it }.distinctBy { it.roundToInt() }

  /** The screen's rate nearest to 60 Hz (59 to 61), or null. */
  fun sixty(rates: List<Float>): Float? = rates.filter { abs(it - 60f) <= 1.01f }.minByOrNull { abs(it - 60f) }

  /** Whether the screen offers more than 60 Hz within the bounds: only then is there a choice. */
  fun offersMore(rates: List<Float>, maxHz: Int): Boolean = usable(rates, maxHz).any { it > 61.5f }

  /**
   * The rate to ask for: the highest usable one when the choice or a strong phone's "auto"
   * wants it and nothing holds the screen; else the one at 60 Hz. Null leaves the screen as
   * Android has it (no 60 Hz mode, or nothing usable).
   */
  fun pick(rates: List<Float>, choice: String, strong: Boolean, maxHz: Int, held: Boolean): Float? {
    val usable = usable(rates, maxHz)
    if (usable.isEmpty()) return null
    val high = !held && (choice == MOST || (choice == AUTO && strong))
    return if (high) usable.last() else sixty(usable)
  }

  /**
   * Whether the phone kept the screen lower than the high rate asked for: what it shows is
   * more than 5 Hz under it. A screen still switching is looked at again later.
   */
  fun phoneKept(asked: Float, shown: Float): Boolean =
    asked > 61.5f && shown.isFinite() && shown > 0f && shown < asked - 5f

  /** The rate's word for the anonymous counts. */
  fun rateWord(hz: Int): String =
    when {
      hz <= 61 -> "60"
      hz <= 91 -> "90"
      hz <= 121 -> "120"
      else -> "144"
    }
}

class GamePace(private val activity: Activity, val plan: PacePlan, private val run: File?) {
  private val power = activity.getSystemService(Context.POWER_SERVICE) as PowerManager
  private val main = Handler(Looper.getMainLooper())
  private var surface: Surface? = null
  private var started = false
  private var thermal = 0
  private var saver = false
  // Until when the screen stays at 60 Hz after the phone cooled down.
  private var coolUntil = 0L
  private var heldBefore: String? = null
  // For the counts: the highest rate the game had, and whether heat or the saver held it.
  private var topHz = 0
  private var wasHot = false
  private var wasSaver = false
  private var wasPhone = false
  private var said: String? = null
  // The high rate asked for, while one is, and whether the phone keeps the screen lower.
  private var asked: Float? = null
  private var phoneKept = false
  private var looking = false

  /** The player's choice, set from Controls; the screen follows at once. */
  var choice: String = PaceRules.AUTO
    set(value) {
      field = PaceRules.choice(value)
      apply()
    }

  /** Told on the main thread whenever the rate or the reason changes. */
  var onNow: ((PaceNow) -> Unit)? = null
  var now = PaceNow(60, null)
    private set

  private val thermalListener: Any? =
    if (Build.VERSION.SDK_INT >= 29) {
      PowerManager.OnThermalStatusChangedListener { status ->
        thermal = status
        apply()
      }
    } else {
      null
    }

  private val saverReceiver =
    object : BroadcastReceiver() {
      override fun onReceive(context: Context, intent: Intent) {
        saver = power.isPowerSaveMode
        apply()
      }
    }

  private val again = Runnable { apply() }

  // The screen's real rate, a moment after a high one was asked for and then every ten
  // seconds while it is: a maker's rule may keep it lower.
  private val look =
    object : Runnable {
      override fun run() {
        looking = false
        val want = asked ?: return
        if (!started) return
        val kept = PaceRules.phoneKept(want, display()?.refreshRate ?: 0f)
        if (kept != phoneKept) {
          phoneKept = kept
          apply()
        }
        if (started && asked != null && !looking) {
          looking = true
          main.postDelayed(this, LOOK_AGAIN_MS)
        }
      }
    }

  fun start() {
    if (started) return
    started = true
    saver = power.isPowerSaveMode
    if (Build.VERSION.SDK_INT >= 29) {
      thermal = power.currentThermalStatus
      power.addThermalStatusListener(activity.mainExecutor, thermalListener as PowerManager.OnThermalStatusChangedListener)
    }
    // The system's own broadcast: nothing from other apps.
    val saverChanged = IntentFilter(PowerManager.ACTION_POWER_SAVE_MODE_CHANGED)
    if (Build.VERSION.SDK_INT >= 33) {
      activity.registerReceiver(saverReceiver, saverChanged, Context.RECEIVER_NOT_EXPORTED)
    } else {
      activity.registerReceiver(saverReceiver, saverChanged)
    }
    // Sustained performance: steadier clocks for long play, only where the phone has it.
    if (plan.on(PaceRules.SUSTAINED) && power.isSustainedPerformanceModeSupported) {
      activity.window.setSustainedPerformanceMode(true)
      Log.i(TAG, "pace: sustained on")
    }
    apply()
  }

  // The phone lab's `threads` test plays the same land without it too (debug only).
  private val labThreadsOff = BuildConfig.DEBUG && File(activity.filesDir, "lab-threads-off").isFile

  fun stop() {
    if (!started) return
    started = false
    main.removeCallbacks(again)
    main.removeCallbacks(look)
    looking = false
    if (Build.VERSION.SDK_INT >= 29) {
      power.removeThermalStatusListener(thermalListener as PowerManager.OnThermalStatusChangedListener)
    }
    try {
      activity.unregisterReceiver(saverReceiver)
    } catch (e: IllegalArgumentException) {
      // Never registered.
    }
  }

  /** The game's surface came or changed: the rate is asked for it again. */
  fun surface(next: Surface?) {
    surface = next
    apply()
  }

  /** Whether this screen has more than 60 Hz to offer: Controls shows its row only then. */
  fun offersMore(): Boolean = plan.on(PaceRules.RATE) && PaceRules.offersMore(modes().map { it.refreshRate }, plan.maxHz)

  /** The rate "Maximum" would give, when this phone's "auto" keeps the screen at 60 Hz. */
  fun leftHz(): Int? {
    if (plan.strong || choice != PaceRules.AUTO || !plan.on(PaceRules.RATE)) return null
    // Read once: a screen that folds or goes away in between leaves no modes the second time.
    val rates = modes().map { it.refreshRate }
    if (!PaceRules.offersMore(rates, plan.maxHz)) return null
    return PaceRules.usable(rates, plan.maxHz).last().roundToInt()
  }

  private fun display(): Display? =
    if (Build.VERSION.SDK_INT >= 30) activity.display else @Suppress("DEPRECATION") activity.windowManager.defaultDisplay

  // The screen's modes at its present size: another size would change the game's frame.
  private fun modes(): List<Display.Mode> {
    val display = display() ?: return listOf()
    val current = display.mode
    return display.supportedModes.filter { it.physicalWidth == current.physicalWidth && it.physicalHeight == current.physicalHeight }
  }

  private fun apply() {
    if (!started) return
    val hot = thermal >= plan.hotStatus
    val clock = SystemClock.uptimeMillis()
    if (hot) coolUntil = clock + plan.coolSeconds * 1000L
    val cooling = !hot && clock < coolUntil
    val held =
      when {
        hot || cooling -> PaceRules.HOT
        saver -> PaceRules.SAVER
        else -> null
      }
    if (hot) wasHot = true
    if (saver) wasSaver = true
    main.removeCallbacks(again)
    if (cooling) main.postAtTime(again, coolUntil + 50)
    val modes = modes()
    val display = display()
    var hz = display?.refreshRate?.roundToInt() ?: 60
    var askedNow: Float? = null
    if (plan.on(PaceRules.RATE)) {
      val rate = PaceRules.pick(modes.map { it.refreshRate }, choice, plan.strong, plan.maxHz, held != null)
      val mode = rate?.let { r -> modes.firstOrNull { it.refreshRate == r } }
      if (rate != null && mode != null) {
        hz = rate.roundToInt()
        if (rate > 61.5f) askedNow = rate
        val attributes = activity.window.attributes
        if (attributes.preferredDisplayModeId != mode.modeId) {
          attributes.preferredDisplayModeId = mode.modeId
          activity.window.attributes = attributes
        }
        val target = surface
        if (Build.VERSION.SDK_INT >= 30 && target != null && target.isValid) {
          try {
            target.setFrameRate(rate, Surface.FRAME_RATE_COMPATIBILITY_FIXED_SOURCE)
          } catch (e: IllegalArgumentException) {
            Log.w(TAG, "pace: the rate was refused")
          } catch (e: IllegalStateException) {
            // The surface went away; the next one asks again.
          }
        }
      }
    }
    // A high rate asked for is looked at in a moment; the phone's keeping it lower shows
    // as the reason, and the game's frames are paced to what the screen really runs at.
    if (askedNow != asked) {
      asked = askedNow
      phoneKept = false
    }
    if (askedNow != null && !looking) {
      looking = true
      main.postDelayed(look, LOOK_FIRST_MS)
    }
    val askedHz = askedNow?.roundToInt() ?: hz
    var reason = held
    if (held == null && askedNow != null && phoneKept) {
      reason = PaceRules.PHONE
      wasPhone = true
      hz = display?.refreshRate?.roundToInt()?.coerceIn(30, askedHz) ?: hz
    }
    // The frame hint always; the big cores only until the phone is very hot, so the load
    // is not held on the same hot cores.
    val veryHot = thermal >= maxOf(plan.hotStatus + 1, SEVERE)
    var allowed = 0
    if (plan.on(PaceRules.HINT)) allowed = allowed or ALLOW_HINT
    if (plan.on(PaceRules.CORES) && !veryHot) allowed = allowed or ALLOW_CORES
    // The game's background threads out of the drawing thread's way: measured on
    // weak phones only, so a strong one stays as it is.
    if (plan.on(PaceRules.THREADS) && !plan.strong && !labThreadsOff) allowed = allowed or ALLOW_THREADS
    GameHost.pace(hz, allowed)
    if (hz > topHz) topHz = hz
    // Numbers and fixed words only, for the phone lab.
    val line = "pace: screen $hz Hz of ${modes.joinToString(" ") { it.refreshRate.roundToInt().toString() }}, ${reason ?: "free"}, $choice"
    if (line != said) {
      said = line
      Log.i(TAG, line)
    }
    val next = PaceNow(hz, reason, askedHz)
    if (next != now || reason != heldBefore) {
      now = next
      heldBefore = reason
      onNow?.invoke(next)
      written()
    }
  }

  // The run's `pace` for the launcher's anonymous counts: the choice, the highest rate the
  // game had and whether heat or the battery saver held it, as known words only.
  private fun written() {
    val folder = run ?: return
    val words = listOfNotNull(
      when (choice) {
        PaceRules.SIXTY -> "sixty"
        PaceRules.MOST -> "max"
        else -> "auto"
      },
      PaceRules.rateWord(topHz),
      if (wasHot) "hot" else null,
      if (wasSaver) "saver" else null,
      if (wasPhone) "phone" else null,
    ).joinToString(" ")
    RunFile.later(File(folder, FILE), "$words\n") { Log.w(TAG, "pace: the run's folder cannot be written") }
  }

  companion object {
    private const val TAG = "game"
    const val FILE = "pace"
    // Where the player's choice is kept: the phone's own, not an installation's.
    const val PREFS = "pace"
    const val CHOICE = "screenRate"
    // GameHost.pace's bits (gamehost.c).
    private const val ALLOW_HINT = 1
    private const val ALLOW_CORES = 2
    private const val ALLOW_THREADS = 4
    // PowerManager.THERMAL_STATUS_SEVERE.
    private const val SEVERE = 3
    // When the screen's real rate is looked at after a high one was asked for, and again.
    private const val LOOK_FIRST_MS = 1500L
    private const val LOOK_AGAIN_MS = 10_000L
  }
}
