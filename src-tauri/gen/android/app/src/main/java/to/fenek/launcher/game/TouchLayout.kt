package to.fenek.launcher.game

import android.content.Context
import android.util.Base64
import android.util.Log
import android.view.KeyEvent
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.zip.Deflater
import java.util.zip.Inflater
import kotlin.math.roundToInt
import org.json.JSONArray
import org.json.JSONObject

// Where the player put the touch controls in one installation (stage 12):
// `launcher-touch.json` in the game's folder, written by
// the editor on the game screen. A control the file does not name stays where the
// controls put it. A mod in the same folder could write the file too, so every number is
// bounded, keys come only from KEYS, and a file that is not right is left unread.
class TouchLayout {
  // One control moved, resized, hidden or made fainter: its middle as a share of the
  // screen's safe area, its size against the usual one, and its own opacity (format 2).
  class Place(var x: Float, var y: Float, var size: Float, var hidden: Boolean, var opacity: Float = 1f)

  // A button of the player's own: the keys and mouse buttons it presses together, in this
  // order (one to MAX_TOGETHER), held while pressed, switched on and off, or pressed once
  // (MODES), the short word it shows in place of their names, when the player gave one, and
  // where it is on the screen (WHERES).
  class Key(
    var codes: List<Int>,
    var x: Float,
    var y: Float,
    var size: Float,
    var opacity: Float = 1f,
    var mode: Int = HOLD,
    var label: String? = null,
    var where: Int = IN_GAME,
  ) {
    // The wheel turns a step at a time, so a button with it works once a tap.
    val turns get() = codes.any { it in WHEELS }
  }

  // How see-through the controls are: 1 is the usual, lower is fainter.
  var opacity = 1f
  val places = HashMap<String, Place>()
  val keys = ArrayList<Key>()

  // How the player plays (stage 2): the scheme (SCHEMES), how far the view turns for
  // a finger's way, whether looking up and down is turned over, how long a finger holds
  // still to hit, a buzz when it does, sneaking while held rather than switched, and the
  // controls mirrored for the left hand.
  var scheme = JOYSTICK
  var sensitivity = 1f
  var invertY = false
  var holdMs = USUAL_HOLD_MS
  var vibrate = true
  var sneakHold = false
  var leftHanded = false

  // Which ready layout this is (stage 5), its place in TouchWords.presets, while it
  // is that layout untouched: the usual one when there is no file, none (-1) once the
  // player changed it. The launcher's card shows it and the anonymous counts take it.
  var preset = 0

  // Whether a mod this layout does not name goes where the controls put it: a layout that
  // came from elsewhere (a friend, a file, the one for every installation) does not know
  // this game's mods. Once the player changes it by hand every mod is named (keepMods).
  var autoMods = false

  fun copy(): TouchLayout =
    TouchLayout().also { other ->
      other.preset = preset
      other.autoMods = autoMods
      other.opacity = opacity
      other.scheme = scheme
      other.sensitivity = sensitivity
      other.invertY = invertY
      other.holdMs = holdMs
      other.vibrate = vibrate
      other.sneakHold = sneakHold
      other.leftHanded = leftHanded
      for ((id, p) in places) other.places[id] = Place(p.x, p.y, p.size, p.hidden, p.opacity)
      for (k in keys) other.keys.add(Key(k.codes, k.x, k.y, k.size, k.opacity, k.mode, k.label, k.where))
    }

  // The scheme and the ready layout's name, `own` once changed: what the launcher counts
  // from the run's `touch-used`, two known words only.
  fun word(): String = "$scheme ${PRESET_NAMES.getOrNull(preset) ?: "own"}"

  fun json(): String {
    val controls = JSONObject()
    for ((id, p) in places) {
      // JSON has no NaN: a control left where the controls put it has no x and y.
      val one = JSONObject().put("size", short(p.size)).put("hidden", p.hidden)
      if (p.opacity != 1f) one.put("opacity", short(p.opacity))
      if (!p.x.isNaN() && !p.y.isNaN()) one.put("x", short(p.x)).put("y", short(p.y))
      controls.put(id, one)
    }
    val list = JSONArray()
    for (k in keys) {
      val one = JSONObject().put("key", k.codes.first()).put("x", short(k.x)).put("y", short(k.y)).put("size", short(k.size))
      if (k.opacity != 1f) one.put("opacity", short(k.opacity))
      if (k.mode != HOLD) one.put("mode", MODES[k.mode])
      k.label?.let { one.put("label", it) }
      // A launcher from before these reads the first key alone, in the world.
      if (k.codes.size > 1) one.put("with", JSONArray(k.codes.drop(1)))
      if (k.where != IN_GAME) one.put("where", WHERES[k.where])
      list.put(one)
    }
    val json = JSONObject().put("version", FORMAT)
    if (preset in 0 until PRESETS) json.put("preset", preset)
    if (autoMods) json.put("autoMods", true)
    return json
      .put("opacity", short(opacity))
      .put("scheme", scheme)
      .put("sensitivity", short(sensitivity))
      .put("invertY", invertY)
      .put("holdMs", holdMs)
      .put("vibrate", vibrate)
      .put("sneakHold", sneakHold)
      .put("leftHanded", leftHanded)
      .put("controls", controls)
      .put("keys", list)
      .toString()
  }

  companion object {
    private const val TAG = "LauncherGame"
    const val FILE = "launcher-touch.json"

    // The layout for every installation without its own, in the app's own files.
    fun forAll(context: Context) = File(context.filesDir, "launcher-touch-default.json")

    // Format 2 (stage 3) adds each control's opacity and the buttons of "More" on the
    // screen; format 1 is read as well.
    private const val FORMAT = 2
    private const val MAX_BYTES = 16 * 1024L
    // Layouts of other launchers bring about twenty.
    const val MAX_KEYS = 24
    const val MIN_SIZE = 0.6f
    const val MAX_SIZE = 1.8f
    const val MIN_OPACITY = 0.3f

    // The controls a file may name.
    val IDS = setOf("pad", "jump", "sprint", "sneak", "attack", "use", "inventory", "chat", "view", "pause", "more", "mods")

    // The buttons of "More", which a layout may also put on the screen by themselves, and the
    // gyroscope's (from the library only): they are there while their place says so
    // and is not hidden.
    val EXTRAS = setOf("drop", "swap", "players", "pick", "screenshot", "hideHud", "gyro")

    // The button of a mod's key, by the mod's ID: on the screen by itself while its
    // place is not hidden (where the controls put it when the place has no x and y), in the
    // row of "Mods" when it is. A mod the file does not name goes where the controls put it.
    const val MOD = "mod:"
    private val MOD_ID = Regex("^mod:[a-z0-9_-]{1,64}$")
    private const val MAX_MODS = 64

    // The schemes: the cross with taps on the world, a joystick with taps, and a joystick
    // with a crosshair and buttons to attack and to use.
    const val PAD = "pad"
    const val JOYSTICK = "joystick"
    const val CROSSHAIR = "crosshair"
    val SCHEMES = listOf(PAD, JOYSTICK, CROSSHAIR)
    const val MIN_SENSITIVITY = 0.25f
    const val MAX_SENSITIVITY = 3f
    const val USUAL_HOLD_MS = 300
    const val MIN_HOLD_MS = 150
    const val MAX_HOLD_MS = 600

    // How a key of the player's own works: held while the finger is on it, switched on and
    // off by taps, or pressed once by a tap. The mouse wheel only goes once.
    const val HOLD = 0
    const val TOGGLE = 1
    const val ONCE = 2
    val MODES = listOf("hold", "toggle", "once")
    const val MAX_LABEL = 10

    // Where a button of the player's own is: in the world, in the game's menus, or both.
    const val IN_GAME = 0
    const val IN_MENUS = 1
    const val BOTH = 2
    val WHERES = listOf("game", "menus", "both")
    const val MAX_TOGETHER = 3

    // The mouse's buttons and wheel as keys of the player's own: numbers no key of Android
    // takes. Their names come from the player's language (TouchWords).
    const val MOUSE_LEFT = 10_000
    const val MOUSE_RIGHT = 10_001
    const val MOUSE_MIDDLE = 10_002
    const val WHEEL_UP = 10_003
    const val WHEEL_DOWN = 10_004
    val MOUSE = listOf(MOUSE_LEFT, MOUSE_RIGHT, MOUSE_MIDDLE, WHEEL_UP, WHEEL_DOWN)
    val WHEELS = setOf(WHEEL_UP, WHEEL_DOWN)

    // The keys a button of the player's own may send, with the name it shows, in the order
    // the editor offers them: the keys games most often take, the letters, the digits, F1
    // to F12 and the rest. Space's name comes from the player's language.
    val KEYS: List<Pair<Int, String>> =
      listOf(
        KeyEvent.KEYCODE_SPACE to "Space",
        KeyEvent.KEYCODE_ENTER to "Enter",
        KeyEvent.KEYCODE_ESCAPE to "Esc",
        KeyEvent.KEYCODE_DEL to "Backspace",
        KeyEvent.KEYCODE_TAB to "Tab",
        KeyEvent.KEYCODE_SHIFT_LEFT to "Shift",
        KeyEvent.KEYCODE_CTRL_LEFT to "Ctrl",
        KeyEvent.KEYCODE_ALT_LEFT to "Alt",
        KeyEvent.KEYCODE_DPAD_UP to "↑",
        KeyEvent.KEYCODE_DPAD_DOWN to "↓",
        KeyEvent.KEYCODE_DPAD_LEFT to "←",
        KeyEvent.KEYCODE_DPAD_RIGHT to "→",
      ) +
        ('A'..'Z').map { KeyEvent.KEYCODE_A + (it - 'A') to it.toString() } +
        ('0'..'9').map { KeyEvent.KEYCODE_0 + (it - '0') to it.toString() } +
        (1..12).map { KeyEvent.KEYCODE_F1 + (it - 1) to "F$it" } +
        listOf(
          KeyEvent.KEYCODE_GRAVE to "`",
          KeyEvent.KEYCODE_MINUS to "-",
          KeyEvent.KEYCODE_EQUALS to "=",
          KeyEvent.KEYCODE_LEFT_BRACKET to "[",
          KeyEvent.KEYCODE_RIGHT_BRACKET to "]",
          KeyEvent.KEYCODE_SEMICOLON to ";",
          KeyEvent.KEYCODE_APOSTROPHE to "'",
          KeyEvent.KEYCODE_COMMA to ",",
          KeyEvent.KEYCODE_PERIOD to ".",
          KeyEvent.KEYCODE_SLASH to "/",
          KeyEvent.KEYCODE_BACKSLASH to "\\",
        )
    private val NAMES = KEYS.toMap() + MOUSE.associateWith { "?" }

    fun name(code: Int): String = NAMES[code] ?: "?"

    // A player's word for a key: trimmed, without control characters, at most MAX_LABEL
    // letters; none when nothing is left.
    fun label(text: String): String? {
      val points = text.trim().codePoints().filter { !Character.isISOControl(it) && Character.getType(it) != Character.FORMAT.toInt() }.limit(MAX_LABEL.toLong()).toArray()
      return String(points, 0, points.size).trim().takeIf { it.isNotEmpty() }
    }

    // The layouts the editor offers (stage 3), in the order of TouchWords.presets:
    // the usual one, as in Bedrock, for fights, for building, large buttons, the fewest
    // buttons, and for the left hand. Each keeps how the player looks around (`from`'s
    // sensitivity, inverted looking and buzz) and which mods' buttons are out.
    const val PRESETS = 7
    val PRESET_NAMES = listOf("usual", "bedrock", "fight", "build", "large", "minimal", "left")

    fun preset(index: Int, from: TouchLayout = TouchLayout()): TouchLayout =
      TouchLayout().also { layout ->
        layout.preset = index.coerceIn(0, PRESETS - 1)
        layout.sensitivity = from.sensitivity
        layout.invertY = from.invertY
        layout.vibrate = from.vibrate
        layout.autoMods = from.autoMods
        // Which mods' buttons are out of the row of "Mods" is the player's, not the layout's.
        for ((id, p) in from.places) if (id.startsWith(MOD)) layout.places[id] = Place(Float.NaN, Float.NaN, 1f, p.hidden)
        fun sized(id: String, size: Float) {
          layout.places[id] = Place(Float.NaN, Float.NaN, size, false)
        }
        fun hidden(id: String) {
          layout.places[id] = Place(Float.NaN, Float.NaN, 1f, true)
        }
        when (index) {
          // As in Bedrock: the joystick sprints at its edge, so no sprint button, and a
          // larger jump.
          1 -> {
            hidden("sprint")
            sized("jump", 1.2f)
          }
          // Fights: the crosshair with a larger attack.
          2 -> {
            layout.scheme = CROSSHAIR
            sized("attack", 1.25f)
            sized("use", 1.1f)
          }
          // Building: a longer hold before a block breaks, and pick block and swap hands
          // above jump.
          3 -> {
            layout.holdMs = 450
            layout.places["pick"] = Place(0.94f, 0.38f, 1f, false)
            layout.places["swap"] = Place(0.86f, 0.38f, 1f, false)
          }
          4 -> for (id in IDS) sized(id, 1.3f)
          5 -> {
            for (id in listOf("chat", "view", "more", "sprint")) hidden(id)
            layout.opacity = 0.7f
          }
          6 -> layout.leftHanded = true
          else -> {}
        }
      }

    // The installation's layout; when it has none, the player's layout for every
    // installation without its own (`fallback`, in the app's own files); else, or when a
    // file is not right, the usual one.
    fun load(dir: File?, fallback: File? = null): TouchLayout {
      val own = dir?.let { File(it, FILE) }
      val file = if (own != null && own.exists()) own else fallback
      if (file == null) return TouchLayout()
      return try {
        if (!file.isFile || file.length() > MAX_BYTES) return TouchLayout()
        // The one for every installation knows nothing of this one's mods.
        parse(file.readText()).also { if (file === fallback) it.autoMods = true }
      } catch (e: Exception) {
        Log.w(TAG, "touch controls: the layout file is not right, the usual one is used")
        TouchLayout()
      }
    }

    // Keeps a layout as the one for every installation without its own, whole or not at all.
    fun saveFallback(file: File, layout: TouchLayout) {
      val part = File(file.parentFile, "${file.name}.part")
      part.writeText(layout.json())
      if (!part.renameTo(file)) {
        part.delete()
        error("the layout was not written")
      }
    }

    // A whole number only, as the launcher's card reads it: not "1", not 1.5 (optInt takes
    // both), so the card and the game screen never name different layouts.
    private fun whole(json: JSONObject, key: String): Int? {
      val n = json.opt(key) as? Number ?: return null
      val d = n.toDouble()
      return if (d % 1.0 == 0.0 && d >= Int.MIN_VALUE && d <= Int.MAX_VALUE) d.toInt() else null
    }

    fun parse(text: String): TouchLayout {
      val json = JSONObject(text)
      check(whole(json, "version")?.let { it in 1..FORMAT } == true) { "another layout format" }
      val named = whole(json, "preset")?.takeIf { it in 0 until PRESETS }
      // The launcher's card writes a ready layout by its place alone (stage 5), with
      // how the player looks around: it is built here as the editor builds it.
      if (named != null && !json.has("controls") && !json.has("keys")) {
        val look = TouchLayout()
        look.sensitivity = bounded(json.optDouble("sensitivity", 1.0), MIN_SENSITIVITY, MAX_SENSITIVITY)
        look.invertY = json.optBoolean("invertY", false)
        look.vibrate = json.optBoolean("vibrate", true)
        return preset(named, look).also { it.autoMods = json.optBoolean("autoMods", false) }
      }
      val layout = TouchLayout()
      layout.preset = named ?: -1
      layout.autoMods = json.optBoolean("autoMods", false)
      layout.opacity = bounded(json.optDouble("opacity", 1.0), MIN_OPACITY, 1f)
      layout.scheme = json.optString("scheme", JOYSTICK).takeIf { it in SCHEMES } ?: JOYSTICK
      layout.sensitivity = bounded(json.optDouble("sensitivity", 1.0), MIN_SENSITIVITY, MAX_SENSITIVITY)
      layout.invertY = json.optBoolean("invertY", false)
      layout.holdMs = json.optInt("holdMs", USUAL_HOLD_MS).coerceIn(MIN_HOLD_MS, MAX_HOLD_MS)
      layout.vibrate = json.optBoolean("vibrate", true)
      layout.sneakHold = json.optBoolean("sneakHold", false)
      layout.leftHanded = json.optBoolean("leftHanded", false)
      val controls = json.optJSONObject("controls") ?: JSONObject()
      for (id in IDS + EXTRAS) {
        val one = controls.optJSONObject(id) ?: continue
        val x = share(one.optDouble("x", Double.NaN))
        val y = share(one.optDouble("y", Double.NaN))
        // A button of "More" on the screen needs a place of its own.
        if (id in EXTRAS && (x.isNaN() || y.isNaN())) continue
        layout.places[id] = Place(x, y, size(one), one.optBoolean("hidden", false), fade(one))
      }
      for (id in controls.keys().asSequence().filter { MOD_ID.matches(it) }.take(MAX_MODS)) {
        val one = controls.optJSONObject(id) ?: continue
        val x = share(one.optDouble("x", Double.NaN))
        val y = share(one.optDouble("y", Double.NaN))
        layout.places[id] = Place(x, y, size(one), one.optBoolean("hidden", false), fade(one))
      }
      val list = json.optJSONArray("keys") ?: JSONArray()
      for (i in 0 until minOf(list.length(), MAX_KEYS)) {
        val one = list.optJSONObject(i) ?: continue
        val code = one.optInt("key", -1)
        if (code !in NAMES) continue
        val x = share(one.optDouble("x", Double.NaN))
        val y = share(one.optDouble("y", Double.NaN))
        if (x.isNaN() || y.isNaN()) continue
        val codes = arrayListOf(code)
        val more = one.optJSONArray("with") ?: JSONArray()
        for (j in 0 until minOf(more.length(), MAX_TOGETHER - 1)) {
          val next = more.optInt(j, -1)
          if (next in NAMES && next !in codes) codes.add(next)
        }
        val mode = MODES.indexOf(one.optString("mode", MODES[HOLD])).takeIf { it >= 0 } ?: HOLD
        val where = WHERES.indexOf(one.optString("where", WHERES[IN_GAME])).takeIf { it >= 0 } ?: IN_GAME
        val key = Key(codes, x, y, size(one), fade(one), mode, label(one.optString("label", "")), where)
        if (key.turns) key.mode = ONCE
        layout.keys.add(key)
      }
      return layout
    }

    // Writes the layout whole, or not at all.
    fun save(dir: File, layout: TouchLayout) {
      val file = File(dir, FILE)
      val part = File(dir, "$FILE.part")
      part.writeText(layout.json())
      if (!part.renameTo(file)) {
        part.delete()
        error("the layout was not written")
      }
    }

    // A layout as a code a player sends a friend (stage 12, «shared by code»): `LT2.`, then
    // the layout's file deflated, in URL-safe Base64. No server: the code is the layout.
    // A friend's `LT1.` code (format 1) is read the same way.
    private const val CODE = "LT2."
    private val CODES = listOf("LT2.", "LT1.")
    const val MAX_CODE = 4096

    fun code(layout: TouchLayout): String {
      val deflater = Deflater(Deflater.BEST_COMPRESSION)
      try {
        deflater.setInput(layout.json().toByteArray(Charsets.UTF_8))
        deflater.finish()
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(1024)
        while (!deflater.finished()) out.write(buffer, 0, deflater.deflate(buffer))
        return CODE + Base64.encodeToString(out.toByteArray(), Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)
      } finally {
        deflater.end()
      }
    }

    // A code's layout, read as a file from anyone would be (parse), or null when the text
    // is not a layout code. The code may sit in a longer message: the first `LT2.` or
    // `LT1.` word is taken. The inflated text is held to the file's own limit.
    fun fromCode(text: String): TouchLayout? {
      val at = CODES.map { text.indexOf(it) }.filter { it >= 0 }.minOrNull() ?: return null
      val body = text.substring(at + CODE.length).takeWhile { it.isLetterOrDigit() || it == '-' || it == '_' }
      if (body.isEmpty() || body.length > MAX_CODE) return null
      val inflater = Inflater()
      return try {
        inflater.setInput(Base64.decode(body, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING))
        val out = ByteArrayOutputStream()
        val buffer = ByteArray(1024)
        while (!inflater.finished()) {
          val n = inflater.inflate(buffer)
          if (n == 0 && (inflater.needsInput() || inflater.needsDictionary())) break
          out.write(buffer, 0, n)
          if (out.size() > MAX_BYTES) return null
        }
        if (!inflater.finished()) return null
        parse(out.toString("UTF-8"))
      } catch (e: Exception) {
        null
      } finally {
        inflater.end()
      }
    }

    // Four digits are a tenth of a pixel, and a code of a full layout still fits a message.
    private fun short(value: Float): Double = (value * 10_000).roundToInt() / 10_000.0

    private fun size(one: JSONObject) = bounded(one.optDouble("size", 1.0), MIN_SIZE, MAX_SIZE)

    private fun fade(one: JSONObject) = bounded(one.optDouble("opacity", 1.0), MIN_OPACITY, 1f)

    // A share of the safe area, or NaN (where the controls put it) when there is none.
    private fun share(value: Double): Float =
      if (value.isNaN() || value.isInfinite()) Float.NaN else value.toFloat().coerceIn(0f, 1f)

    private fun bounded(value: Double, low: Float, high: Float): Float =
      if (value.isNaN() || value.isInfinite()) 1f.coerceIn(low, high) else value.toFloat().coerceIn(low, high)
  }
}

// The editor's words, in the launcher's language (the core's game launch, `touch`).
class TouchWords(
  val done: String = "Done",
  val show: String = "Show",
  // The chosen control's card: off the
  // screen, its size and how well it is seen; the key to the library, what is said while a
  // control would cover something, and the library's line.
  val remove: String = "Remove from screen",
  val size: String = "Size",
  val seen: String = "Visible",
  val add: String = "Add",
  // Back with changes: the question, its two answers, and what is said when the layout could
  // not be written.
  val leave: String = "Save the layout?",
  val leaveDrop: String = "Don’t save",
  val leaveKeep: String = "Save",
  val notKept: String = "Couldn’t save the layout. Tap Done again",
  val blocked: String = "You can’t put the button here. It’ll go back to its place",
  val libraryHint: String = "Tap a button to put it on the screen. Green ones are there already",
  val addKey: String = "Add a key",
  // «Add a key»: its two groups, the mouse's buttons and wheel (in the order of
  // TouchLayout.MOUSE) and Space; a key's card: how it works (TouchLayout.MODES) and its own
  // word.
  val keysMouse: String = "Mouse",
  val keysKeys: String = "Keys",
  val mouseKeys: List<String> = listOf("Left click", "Right click", "Middle click", "Wheel up", "Wheel down"),
  val keySpace: String = "Space",
  val keyMode: String = "How it works",
  val keyModes: List<String> = listOf("Hold", "On and off", "Once"),
  val keyLabel: String = "Label",
  // Where a button of the player's own is (TouchLayout.WHERES), and the keys it presses.
  val keyWhere: String = "Where to show",
  val keyWheres: List<String> = listOf("In game", "In menus", "Both"),
  val keyTogether: String = "Keys it presses",
  val layouts: String = "Layouts",
  val reset: String = "Reset",
  val hint: String = "Drag a button to move it. Tap it to edit it",
  val presets: List<String> =
    listOf("Standard", "Bedrock style", "Combat", "Building", "Large buttons", "Fewest buttons", "Left hand"),
  // «Layouts» also keeps the layout for every installation without its own.
  val forAll: String = "Use for installations without a custom layout",
  val keptForAll: String = "Installations without their own layout start with this one",
  val copyCode: String = "Copy the layout's code",
  val pasteCode: String = "Paste a layout's code",
  val copied: String = "Code copied! Send it to a friend",
  val notCode: String = "The clipboard has no layout code",
  // What each control does, shown beside it the first few times and in the editor.
  val names: Map<String, String> = NAMES,
  // The settings (stage 2): the schemes, in the order of TouchLayout.SCHEMES, and the rest.
  val settings: String = "Settings",
  val schemes: List<String> = listOf("D-pad and tap", "Joystick and tap", "Joystick and crosshair"),
  val sensitivity: String = "Look sensitivity, %",
  val holdTime: String = "Hold to hit, ms",
  val opacity: String = "Button opacity, %",
  val invertLook: String = "Invert looking up and down",
  val vibration: String = "Vibrate on a hit",
  val sneakHold: String = "Sneak while the button is held",
  val leftHanded: String = "Left-handed",
  // The game's frame, percent of the screen on each side (stage 6).
  val resolution: String = "Game resolution, %",
  // The screen's refresh rate: its caption, the choices in the order of
  // PaceRules.CHOICES, and the line under them: "Now", the unit, and why it is held.
  val screenRate: String = "Screen refresh rate",
  val screenRates: List<String> = listOf("Auto", "60 Hz", "Maximum"),
  val rateNow: String = "Now",
  val hertz: String = "Hz",
  val rateHot: String = "Now 60 Hz: the phone is hot",
  val rateSaver: String = "Now 60 Hz: battery saver",
  // The phone kept the screen lower: the reason after the rate, the button and
  // window title before it, the lead with {asked} and {now}, the steps with {setting} and
  // {choice}, the names the phone's settings use, and the button to them.
  val ratePhone: String = "Now {hz} Hz: set by the phone",
  val rateHow: String = "How to turn on",
  val rateHowLead: String = "The launcher asks the phone for {asked} Hz, but the phone keeps the game at {now}. You can change this in the phone's settings:",
  val rateHowSteps: List<String> =
    listOf("Open the screen settings with the button below.", "Find “{setting}”.", "Choose “{choice}” and come back to the game."),
  val rateSettings: List<String> = listOf("Screen refresh rate", "Motion smoothness"),
  val rateChoices: List<String> = listOf("High", "Adaptive"),
  val rateOpen: String = "Open screen settings",
  // The editor's undo and the library of buttons.
  val undo: String = "Undo",
  val library: String = "Buttons",
  // The gyroscope (stage 2): its block in the settings, the calibration and what its
  // button does; the modes in the order of GyroSettings.MODES, the ways of STEERS.
  val gyroWhen: String = "When",
  val gyroModes: List<String> = listOf("Always", "While a finger is on the screen", "While aiming"),
  val gyroSensitivity: String = "Sensitivity",
  val gyroSteer: String = "Left and right",
  val gyroSteers: List<String> = listOf("By turning", "By tilting"),
  val gyroInvert: String = "Invert up and down",
  val gyroSteady: String = "Remove shaking",
  val gyroHelp: String = "Tap: on and off. Hold: pause",
  // The gamepad's settings (stage 5); the actions in the order of
  // GamepadSettings.ACTIONS.
  val gamepadTitle: String = "Gamepad",
  val gamepadLook: String = "Looking around, %",
  val gamepadPointer: String = "Pointer in menus, %",
  val gamepadDead: String = "Dead zone, %",
  val gamepadInvert: String = "Invert looking up and down",
  val gamepadLeftHanded: String = "Swap the sticks",
  val gamepadNintendo: String = "Nintendo buttons (A with B, X with Y)",
  val gamepadButtons: String = "Buttons",
  val gamepadPress: String = "Press a button",
  // Stage 9: the installation's own settings, and the settings' code.
  val gamepadOwn: String = "Only for this installation",
  val gamepadCopy: String = "Copy the gamepad's code",
  val gamepadPaste: String = "Paste a gamepad code",
  val gamepadNotCode: String = "The clipboard has no gamepad code",
  val gamepadNotKept: String = "The settings were not kept",
  val gamepadActions: List<String> =
    listOf("Jump", "Sneak", "Drop", "Inventory", "Sprint", "View", "Players", "Pause", "Previous slot", "Next slot"),
  val calibrate: String = "Calibrate",
  val calibration: String = "Calibration",
  val calibrateHint: String = "Put the phone on a table",
  val calibrated: String = "Done",
  val calibrateMoved: String = "The phone moved, try again",
  val calibrateFew: String = "The sensor gave too few readings, try again",
  val calibrateAgain: String = "Retry",
  // The first-run questions: what to walk with (the schemes),
  // for which hand, how large the buttons, in the order of TouchControls.WIZARD_SIZES.
  val wizardMove: String = "How do you want to move?",
  val wizardHand: String = "Which hand do you use?",
  val rightHanded: String = "For the right hand",
  val wizardSize: String = "How large should the buttons be?",
  val sizes: List<String> = listOf("Small", "Medium", "Large"),
  val skip: String = "Skip",
  val next: String = "Next",
  val back: String = "Back",
  val play: String = "Play",
  // The FPS counter over the game: its switch in the settings, the memory's unit
  // and decimal mark, why the game lags and the key that lowers the game's resolution.
  val showFps: String = "Show FPS",
  // The switch that keeps every control's name under it in the world.
  val captions: String = "Button labels",
  val gigabytes: String = "GB",
  val decimal: String = ".",
  val fpsHot: String = "The phone is hot",
  val fpsMemory: String = "Low memory: close other apps",
  val fpsHeavy: String = "Too heavy for the phone",
  val lowerResolution: String = "Lower resolution",
  // The arrow in the menus: its block in the settings, its sizes in the order of
  // PointerSettings.SIZES, and what is said as it is turned on.
  val inMenus: String = "In menus",
  val pointerFinger: String = "Finger",
  val pointerArrow: String = "Pointer",
  val pointerSize: String = "Pointer size",
  val pointerSizes: List<String> = listOf("Small", "Normal", "Large"),
  val pointerSpeed: String = "Pointer speed, %",
  val pointerSnap: String = "Snap to slots",
  val pointerHint: String = "Slide a finger and the pointer follows. Tap to click, hold to pick up",
  // The game screen while the game starts (GameStart): what it waits for, and its button.
  val starting: String = "Starting the game…",
  val stuck: String = "The game is not responding",
  val stop: String = "Stop",
  val filesDamaged: String = "The game's files in the app are damaged or missing. Reinstall the app.",
  val javaStartFailed: String = "The game couldn’t start Java.",
) {
  companion object {
    private const val MAX = 128

    val NAMES =
      mapOf(
        "pause" to "Pause",
        "chat" to "Chat",
        "view" to "View",
        "more" to "More",
        "pad" to "Move",
        "sneak" to "Sneak",
        "attack" to "Attack",
        "use" to "Use",
        "jump" to "Jump",
        "sprint" to "Sprint",
        "inventory" to "Inventory",
        "drop" to "Drop",
        "swap" to "Swap hands",
        "players" to "Players",
        "pick" to "Pick block",
        "screenshot" to "Screenshot",
        "hideHud" to "Hide interface",
        "keyboard" to "Keyboard",
        "edit" to "Layout",
        // The menus' key to the controls' settings.
        "controls" to "Controls",
        "rightClick" to "Right click",
        "shiftClick" to "Shift click",
        "invite" to "Invite friends",
        "gyro" to "Gyroscope",
        // The menus' key that turns the arrow on and off.
        "pointer" to "Pointer",
        // The buttons by the player's state (stage 4).
        "swimDown" to "Dive",
        "flyDown" to "Down",
        "dismount" to "Get off",
        // The button that opens the row of mods' keys.
        "mods" to "Mods",
      )

    fun from(json: JSONObject?): TouchWords {
      if (json == null) return TouchWords()
      val usual = TouchWords()
      fun wordIn(from: JSONObject, name: String, otherwise: String): String =
        from.optString(name, otherwise).takeIf { it.isNotBlank() && it.length <= MAX && it.none { c -> c < ' ' } } ?: otherwise
      fun word(name: String, otherwise: String): String = wordIn(json, name, otherwise)
      fun long(name: String, otherwise: String): String =
        json.optString(name, otherwise).takeIf { it.isNotBlank() && it.length <= 2 * MAX && it.none { c -> c < ' ' } } ?: otherwise
      val presets = json.optJSONArray("presets")
      val names = json.optJSONObject("names")
      val schemes = json.optJSONArray("schemes")
      fun list(name: String, otherwise: List<String>): List<String> {
        val from = json.optJSONArray(name) ?: return otherwise
        if (from.length() != otherwise.size) return otherwise
        return otherwise.indices.map { i -> from.optString(i, otherwise[i]).takeIf { it.isNotBlank() && it.length <= MAX && it.none { c -> c < ' ' } } ?: otherwise[i] }
      }
      return TouchWords(
        done = word("done", usual.done),
        show = word("show", usual.show),
        remove = word("remove", usual.remove),
        size = word("size", usual.size),
        seen = word("seen", usual.seen),
        add = word("add", usual.add),
        blocked = long("blocked", usual.blocked),
        leave = word("leave", usual.leave),
        leaveDrop = word("leaveDrop", usual.leaveDrop),
        leaveKeep = word("leaveKeep", usual.leaveKeep),
        notKept = long("notKept", usual.notKept),
        libraryHint = long("libraryHint", usual.libraryHint),
        addKey = word("addKey", usual.addKey),
        keysMouse = word("keysMouse", usual.keysMouse),
        keysKeys = word("keysKeys", usual.keysKeys),
        mouseKeys = list("mouseKeys", usual.mouseKeys),
        keySpace = word("keySpace", usual.keySpace),
        keyMode = word("keyMode", usual.keyMode),
        keyModes = list("keyModes", usual.keyModes),
        keyLabel = word("keyLabel", usual.keyLabel),
        keyWhere = word("keyWhere", usual.keyWhere),
        keyWheres = list("keyWheres", usual.keyWheres),
        keyTogether = word("keyTogether", usual.keyTogether),
        layouts = word("layouts", usual.layouts),
        reset = word("reset", usual.reset),
        copyCode = word("copyCode", usual.copyCode),
        pasteCode = word("pasteCode", usual.pasteCode),
        copied = long("copied", usual.copied),
        notCode = long("notCode", usual.notCode),
        hint = long("hint", usual.hint),
        forAll = word("forAll", usual.forAll),
        keptForAll = long("keptForAll", usual.keptForAll),
        presets =
          if (presets != null && presets.length() == usual.presets.size) {
            usual.presets.indices.map { i -> presets.optString(i, usual.presets[i]).takeIf { it.isNotBlank() && it.length <= MAX && it.none { c -> c < ' ' } } ?: usual.presets[i] }
          } else {
            usual.presets
          },
        names = NAMES.mapValues { (id, otherwise) -> names?.let { wordIn(it, id, otherwise) } ?: otherwise },
        settings = word("settings", usual.settings),
        schemes =
          if (schemes != null && schemes.length() == usual.schemes.size) {
            usual.schemes.indices.map { i -> schemes.optString(i, usual.schemes[i]).takeIf { it.isNotBlank() && it.length <= MAX && it.none { c -> c < ' ' } } ?: usual.schemes[i] }
          } else {
            usual.schemes
          },
        sensitivity = word("sensitivity", usual.sensitivity),
        holdTime = word("holdTime", usual.holdTime),
        opacity = word("opacity", usual.opacity),
        resolution = word("resolution", usual.resolution),
        screenRate = word("screenRate", usual.screenRate),
        screenRates = list("screenRates", usual.screenRates),
        rateNow = word("rateNow", usual.rateNow),
        hertz = word("hertz", usual.hertz),
        rateHot = long("rateHot", usual.rateHot),
        rateSaver = long("rateSaver", usual.rateSaver),
        ratePhone = long("ratePhone", usual.ratePhone).takeIf { "{hz}" in it } ?: usual.ratePhone,
        rateHow = word("rateHow", usual.rateHow),
        rateHowLead = long("rateHowLead", usual.rateHowLead).takeIf { "{asked}" in it && "{now}" in it } ?: usual.rateHowLead,
        rateHowSteps =
          list("rateHowSteps", usual.rateHowSteps).let { steps ->
            if ("{setting}" in steps[1] && "{choice}" in steps[2]) steps else usual.rateHowSteps
          },
        rateSettings = list("rateSettings", usual.rateSettings),
        rateChoices = list("rateChoices", usual.rateChoices),
        rateOpen = word("rateOpen", usual.rateOpen),
        invertLook = word("invertLook", usual.invertLook),
        vibration = word("vibration", usual.vibration),
        sneakHold = word("sneakHold", usual.sneakHold),
        undo = word("undo", usual.undo),
        library = word("library", usual.library),
        leftHanded = word("leftHanded", usual.leftHanded),
        gyroWhen = word("gyroWhen", usual.gyroWhen),
        gyroModes = list("gyroModes", usual.gyroModes),
        gyroSensitivity = word("gyroSensitivity", usual.gyroSensitivity),
        gyroSteer = word("gyroSteer", usual.gyroSteer),
        gyroSteers = list("gyroSteers", usual.gyroSteers),
        gyroInvert = word("gyroInvert", usual.gyroInvert),
        gyroSteady = word("gyroSteady", usual.gyroSteady),
        gyroHelp = word("gyroHelp", usual.gyroHelp),
        gamepadTitle = word("gamepadTitle", usual.gamepadTitle),
        gamepadLook = word("gamepadLook", usual.gamepadLook),
        gamepadPointer = word("gamepadPointer", usual.gamepadPointer),
        gamepadDead = word("gamepadDead", usual.gamepadDead),
        gamepadInvert = word("gamepadInvert", usual.gamepadInvert),
        gamepadLeftHanded = word("gamepadLeftHanded", usual.gamepadLeftHanded),
        gamepadNintendo = long("gamepadNintendo", usual.gamepadNintendo),
        gamepadButtons = word("gamepadButtons", usual.gamepadButtons),
        gamepadPress = word("gamepadPress", usual.gamepadPress),
        gamepadOwn = long("gamepadOwn", usual.gamepadOwn),
        gamepadCopy = word("gamepadCopy", usual.gamepadCopy),
        gamepadPaste = word("gamepadPaste", usual.gamepadPaste),
        gamepadNotCode = long("gamepadNotCode", usual.gamepadNotCode),
        gamepadNotKept = long("gamepadNotKept", usual.gamepadNotKept),
        gamepadActions = list("gamepadActions", usual.gamepadActions),
        calibrate = word("calibrate", usual.calibrate),
        calibration = word("calibration", usual.calibration),
        calibrateHint = word("calibrateHint", usual.calibrateHint),
        calibrated = word("calibrated", usual.calibrated),
        calibrateMoved = long("calibrateMoved", usual.calibrateMoved),
        calibrateFew = long("calibrateFew", usual.calibrateFew),
        calibrateAgain = word("calibrateAgain", usual.calibrateAgain),
        wizardMove = word("wizardMove", usual.wizardMove),
        wizardHand = word("wizardHand", usual.wizardHand),
        rightHanded = word("rightHanded", usual.rightHanded),
        wizardSize = word("wizardSize", usual.wizardSize),
        sizes = list("sizes", usual.sizes),
        skip = word("skip", usual.skip),
        next = word("next", usual.next),
        back = word("back", usual.back),
        play = word("play", usual.play),
        showFps = word("showFps", usual.showFps),
        captions = word("captions", usual.captions),
        gigabytes = word("gigabytes", usual.gigabytes),
        decimal = word("decimal", usual.decimal).takeIf { it == "." || it == "," || it == "\u066b" } ?: usual.decimal,
        fpsHot = long("fpsHot", usual.fpsHot),
        fpsMemory = long("fpsMemory", usual.fpsMemory),
        fpsHeavy = long("fpsHeavy", usual.fpsHeavy),
        lowerResolution = word("lowerResolution", usual.lowerResolution),
        inMenus = word("inMenus", usual.inMenus),
        pointerFinger = word("pointerFinger", usual.pointerFinger),
        pointerArrow = word("pointerArrow", usual.pointerArrow),
        pointerSize = word("pointerSize", usual.pointerSize),
        pointerSizes = list("pointerSizes", usual.pointerSizes),
        pointerSpeed = word("pointerSpeed", usual.pointerSpeed),
        pointerSnap = word("pointerSnap", usual.pointerSnap),
        pointerHint = long("pointerHint", usual.pointerHint),
        starting = word("starting", usual.starting),
        stuck = word("stuck", usual.stuck),
        stop = word("stop", usual.stop),
        filesDamaged = long("filesDamaged", usual.filesDamaged),
        javaStartFailed = long("javaStartFailed", usual.javaStartFailed),
      )
    }
  }
}
