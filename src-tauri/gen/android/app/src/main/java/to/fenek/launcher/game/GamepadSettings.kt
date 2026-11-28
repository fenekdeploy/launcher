package to.fenek.launcher.game

import android.util.Base64
import java.io.File
import org.json.JSONObject

// The player's gamepad in the game, as the player set it (stage 5): how fast the
// right stick looks around and the left one moves the menus' pointer, where a stick
// starts to count, the sticks swapped for the left hand, Nintendo's A/B and X/Y, and
// which button does what in the world. The phone's (preferences "gamepad", as the
// gyroscope's are), or one installation's own (a file in its folder, stage 9), and
// shared by code; a controller mod that reads the pad keeps its own.
class GamepadSettings(
  // Screen widths a second at full lean.
  val look: Float = USUAL_LOOK,
  val pointer: Float = USUAL_POINTER,
  // How far a stick leans before it counts, 0 to 1.
  val dead: Float = USUAL_DEAD,
  val invertY: Boolean = false,
  // The left stick looks and the right one walks.
  val leftHanded: Boolean = false,
  // A with B and X with Y, as a Nintendo pad prints them.
  val nintendo: Boolean = false,
  // The button of each action of ACTIONS, as a bit of GLFW's gamepad buttons; each
  // button does one action at most.
  val buttons: Map<String, Int> = DEFAULT_BUTTONS,
) {
  fun with(
    look: Float = this.look,
    pointer: Float = this.pointer,
    dead: Float = this.dead,
    invertY: Boolean = this.invertY,
    leftHanded: Boolean = this.leftHanded,
    nintendo: Boolean = this.nintendo,
    buttons: Map<String, Int> = this.buttons,
  ) = GamepadSettings(look, pointer, dead, invertY, leftHanded, nintendo, buttons)

  // `action` on `button`; the action that had the button takes this one's old button, so
  // every action keeps a button of its own.
  fun bind(action: String, button: Int): GamepadSettings {
    if (action !in ACTIONS || button !in BINDABLE) return this
    val was = buttons[action] ?: return this
    if (was == button) return this
    val next = buttons.toMutableMap()
    for ((other, its) in buttons) {
      if (its == button) next[other] = was
    }
    next[action] = button
    return with(buttons = next)
  }

  // The bits of the pad's buttons as the actions see them: Nintendo's face buttons
  // swapped when the player asked.
  fun logical(bits: Int): Int {
    if (!nintendo) return bits
    fun swap(value: Int, a: Int, b: Int): Int {
      val first = value shr a and 1
      val second = value shr b and 1
      if (first == second) return value
      return value xor (1 shl a) xor (1 shl b)
    }
    return swap(swap(bits, A, B), X, Y)
  }

  // The settings as preferences keep them.
  fun values(): Map<String, Any> {
    val out = mutableMapOf<String, Any>(
      "gamepadLook" to look,
      "gamepadPointer" to pointer,
      "gamepadDead" to dead,
      "gamepadInvertY" to invertY,
      "gamepadLeftHanded" to leftHanded,
      "gamepadNintendo" to nintendo,
    )
    for ((action, button) in buttons) out["gamepadButton.$action"] = button
    return out
  }

  // The settings as an installation's file and a code keep them: the preferences' names
  // and values as one JSON object.
  fun json(): String = JSONObject(values()).toString()

  // The settings as a code a player sends a friend (stage 9): `GP1.`, then the
  // JSON in URL-safe Base64. No server: the code is the settings.
  fun code(): String =
    CODE + Base64.encodeToString(json().toByteArray(Charsets.UTF_8), Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING)

  companion object {
    const val PREFS = "gamepad"
    // An installation's own settings, in its game folder next to the touch layout.
    const val FILE = "launcher-gamepad.json"
    private const val CODE = "GP1."
    const val MAX_CODE = 2048
    private const val MAX_BYTES = 4096L

    // GLFW's gamepad buttons, by bit (android/game/host/gamehost.h).
    const val A = 0
    const val B = 1
    const val X = 2
    const val Y = 3
    const val LEFT_BUMPER = 4
    const val RIGHT_BUMPER = 5
    const val BACK = 6
    const val START = 7
    const val GUIDE = 8
    const val LEFT_THUMB = 9
    const val RIGHT_THUMB = 10
    const val UP = 11
    const val RIGHT = 12
    const val DOWN = 13
    const val LEFT = 14

    // What a button does in the world, in the order of the settings' list (and of the
    // words' `gamepadActions`).
    val ACTIONS = listOf("jump", "sneak", "drop", "inventory", "sprint", "perspective", "players", "pause", "hotbarLeft", "hotbarRight")
    val DEFAULT_BUTTONS: Map<String, Int> =
      mapOf(
        "jump" to A,
        "sneak" to B,
        "drop" to X,
        "inventory" to Y,
        "sprint" to LEFT_THUMB,
        "perspective" to RIGHT_THUMB,
        "players" to BACK,
        "pause" to START,
        "hotbarLeft" to LEFT_BUMPER,
        "hotbarRight" to RIGHT_BUMPER,
      )
    // The buttons an action may take: all but the system's own (Guide).
    val BINDABLE = setOf(A, B, X, Y, LEFT_BUMPER, RIGHT_BUMPER, BACK, START, LEFT_THUMB, RIGHT_THUMB, UP, RIGHT, DOWN, LEFT)

    // How a button is printed on the pad (Xbox's names; the d-pad as arrows).
    fun buttonName(button: Int): String =
      when (button) {
        A -> "A"
        B -> "B"
        X -> "X"
        Y -> "Y"
        LEFT_BUMPER -> "LB"
        RIGHT_BUMPER -> "RB"
        BACK -> "⧉"
        START -> "☰"
        LEFT_THUMB -> "L3"
        RIGHT_THUMB -> "R3"
        UP -> "↑"
        RIGHT -> "→"
        DOWN -> "↓"
        LEFT -> "←"
        else -> "?"
      }

    const val MIN_LOOK = 0.1f
    const val MAX_LOOK = 1.5f
    const val USUAL_LOOK = 0.5f
    const val MIN_POINTER = 0.2f
    const val MAX_POINTER = 2f
    const val USUAL_POINTER = 0.8f
    const val MIN_DEAD = 0.05f
    const val MAX_DEAD = 0.4f
    const val USUAL_DEAD = 0.15f

    // Reads preferences as anyone could have written them: a value of the wrong kind,
    // out of bounds or not a number is the usual one, and buttons that are not one each
    // for every action are the usual ones.
    fun from(values: Map<String, *>): GamepadSettings {
      fun flag(key: String) = values[key] as? Boolean ?: false
      fun number(key: String, min: Float, max: Float, usual: Float): Float =
        (values[key] as? Number)?.toFloat()?.takeIf { !it.isNaN() && !it.isInfinite() }?.coerceIn(min, max) ?: usual
      val read = ACTIONS.associateWith { action -> (values["gamepadButton.$action"] as? Number)?.toInt() }
      val whole = read.values.all { it != null && it in BINDABLE } && read.values.toSet().size == ACTIONS.size
      @Suppress("UNCHECKED_CAST")
      val buttons = if (whole) read as Map<String, Int> else DEFAULT_BUTTONS
      return GamepadSettings(
        look = number("gamepadLook", MIN_LOOK, MAX_LOOK, USUAL_LOOK),
        pointer = number("gamepadPointer", MIN_POINTER, MAX_POINTER, USUAL_POINTER),
        dead = number("gamepadDead", MIN_DEAD, MAX_DEAD, USUAL_DEAD),
        invertY = flag("gamepadInvertY"),
        leftHanded = flag("gamepadLeftHanded"),
        nintendo = flag("gamepadNintendo"),
        buttons = buttons,
      )
    }

    // Settings from a JSON object as anyone could have written it (from): anything but
    // an object of names and numbers or switches is null.
    fun parse(text: String): GamepadSettings? {
      if (text.length > MAX_BYTES) return null
      return try {
        val json = JSONObject(text)
        val values = mutableMapOf<String, Any>()
        for (key in json.keys()) {
          when (val value = json.get(key)) {
            is Boolean, is Number -> values[key] = value
          }
        }
        from(values)
      } catch (e: Exception) {
        null
      }
    }

    // A code's settings, or null when the text is not a gamepad code. The code may sit in
    // a longer message: the first `GP1.` word is taken.
    fun fromCode(text: String): GamepadSettings? {
      val at = text.indexOf(CODE)
      if (at < 0) return null
      val body = text.substring(at + CODE.length).takeWhile { it.isLetterOrDigit() || it == '-' || it == '_' }
      if (body.isEmpty() || body.length > MAX_CODE) return null
      return try {
        parse(Base64.decode(body, Base64.URL_SAFE or Base64.NO_WRAP or Base64.NO_PADDING).toString(Charsets.UTF_8))
      } catch (e: IllegalArgumentException) {
        null
      }
    }

    // An installation's own settings, or null when it has none or its file is not right.
    fun load(dir: File?): GamepadSettings? {
      val file = dir?.let { File(it, FILE) } ?: return null
      return try {
        if (!file.isFile || file.length() > MAX_BYTES) null else parse(file.readText())
      } catch (e: Exception) {
        null
      }
    }

    // Keeps settings as an installation's own, whole or not at all.
    fun save(dir: File, settings: GamepadSettings) {
      val file = File(dir, FILE)
      val part = File(dir, "$FILE.part")
      part.writeText(settings.json())
      if (!part.renameTo(file)) {
        part.delete()
        error("the gamepad settings were not written")
      }
    }
  }
}
