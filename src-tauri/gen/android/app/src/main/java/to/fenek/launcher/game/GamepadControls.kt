package to.fenek.launcher.game

import android.content.Context
import android.hardware.input.InputManager
import android.os.Handler
import android.os.Looper
import android.view.Choreographer
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import java.io.File
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.sign

// The player's gamepad (stage 4). Its state goes to the
// game host, where the GLFW stand-in gives it to a controller mod as GLFW's joystick 0.
// Without such a mod the game itself reads no gamepad, so these controls play it as keys
// and a mouse, the way the touch controls do; they step aside as soon as the game asks
// for the gamepad itself (GameHost.gamepadRead). How they play it is the player's
// (GamepadSettings, stage 5); a mod gets the pad as it is.
class GamepadControls(
  context: Context,
  private val view: View,
  // Where the gamepad's pointer is in the game's menus, or null while it is not used.
  private val cursor: (Float, Float, Boolean) -> Unit,
) : InputManager.InputDeviceListener {
  private val input = context.getSystemService(InputManager::class.java)
  private val prefs = context.getSharedPreferences(GamepadSettings.PREFS, Context.MODE_PRIVATE)
  @Volatile var settings: GamepadSettings = phones()
    private set
  // The installation's game folder, once the launch is known: settings of its own there
  // (stage 9) win over the phone's.
  var dir: File? = null
    set(value) {
      field = value
      val its = GamepadSettings.load(value)
      own = its != null
      settings = its ?: phones()
    }
  // Whether the installation plays by settings of its own.
  var own = false
    private set
  // A button the settings wait for (to bind an action), or null while they don't.
  var capture: ((Int) -> Unit)? = null
  var connected = false
    private set
  private var buttons = 0
  private var hat = 0
  private val axes = floatArrayOf(0f, 0f, 0f, 0f, -1f, -1f)

  // Triggers that a pad sends as plain buttons (L2/R2 key presses, no axis), held down.
  private var leftPressed = false
  private var rightPressed = false
  private var leftAxis = 0f
  private var rightAxis = 0f

  // What these controls hold in the game, to let go of it all at once.
  private val keys = HashSet<Int>()
  private val mouse = BooleanArray(2)
  private var looking = false
  private var grabbed = false
  private var stepAside = false
  private var before = 0
  // Buttons already down when the game took or gave back the cursor: they count again
  // only once let go, so B that closed a menu does not then sneak.
  private var blocked = 0
  private var x = 0f
  private var y = 0f
  private var cursorShown = false
  private var scroll = 0f
  private var last = 0L

  private val frame = object : Choreographer.FrameCallback {
    override fun doFrame(frameTimeNanos: Long) {
      val seconds = if (last == 0L) 0f else ((frameTimeNanos - last) / 1e9f).coerceIn(0f, 0.1f)
      last = frameTimeNanos
      play(seconds)
      Choreographer.getInstance().postFrameCallback(this)
    }
  }

  fun start() {
    input?.registerInputDeviceListener(this, Handler(Looper.getMainLooper()))
    follow()
    Choreographer.getInstance().postFrameCallback(frame)
  }

  fun stop() {
    Choreographer.getInstance().removeFrameCallback(frame)
    input?.unregisterInputDeviceListener(this)
    letGo()
  }

  override fun onInputDeviceAdded(deviceId: Int) = follow()

  override fun onInputDeviceRemoved(deviceId: Int) = follow()

  override fun onInputDeviceChanged(deviceId: Int) = follow()

  private fun follow() {
    val now = InputDevice.getDeviceIds().any { id ->
      val device = InputDevice.getDevice(id)
      device != null && !device.isVirtual && isGamepad(device.sources)
    }
    if (now == connected) return
    connected = now
    if (!connected) {
      buttons = 0
      hat = 0
      axes.fill(0f)
      axes[4] = -1f
      axes[5] = -1f
      leftPressed = false
      rightPressed = false
      leftAxis = 0f
      rightAxis = 0f
    }
    send()
  }

  private fun phones(): GamepadSettings =
    try {
      GamepadSettings.from(prefs.all)
    } catch (e: RuntimeException) {
      GamepadSettings()
    }

  // Keeps the player's settings, as the installation's own or for this phone (the
  // installation then leaves its own), and plays by them from the next frame.
  fun save(next: GamepadSettings, onlyHere: Boolean) {
    val folder = dir
    if (onlyHere && folder != null) {
      GamepadSettings.save(folder, next)
      own = true
      settings = next
      return
    }
    if (folder != null) File(folder, GamepadSettings.FILE).delete()
    own = false
    val edit = prefs.edit()
    edit.clear()
    for ((key, value) in next.values()) {
      when (value) {
        is Boolean -> edit.putBoolean(key, value)
        is Float -> edit.putFloat(key, value)
        is Int -> edit.putInt(key, value)
      }
    }
    edit.apply()
    settings = next
  }

  // A gamepad's button: true when it is the gamepad's (taken here), false for any other key.
  fun key(event: KeyEvent): Boolean {
    if (!isGamepad(event.source)) return false
    if (event.keyCode == KeyEvent.KEYCODE_BUTTON_L2 || event.keyCode == KeyEvent.KEYCODE_BUTTON_R2) {
      val down = event.action != KeyEvent.ACTION_UP
      if (event.keyCode == KeyEvent.KEYCODE_BUTTON_L2) leftPressed = down else rightPressed = down
      triggers()
      if (!connected) follow()
      send()
      return true
    }
    val bit = BUTTONS[event.keyCode] ?: return false
    if (event.repeatCount > 0) return true
    // The settings wait for a button: this press is theirs, not the game's.
    val waiting = capture
    if (waiting != null && event.action == KeyEvent.ACTION_DOWN) {
      capture = null
      waiting(bit)
      return true
    }
    when (event.action) {
      KeyEvent.ACTION_DOWN -> buttons = buttons or (1 shl bit)
      KeyEvent.ACTION_UP -> buttons = buttons and (1 shl bit).inv()
    }
    if (!connected) follow()
    send()
    return true
  }

  // The sticks, the triggers and a d-pad that reports as a hat.
  fun motion(event: MotionEvent): Boolean {
    if (!event.isFromSource(InputDevice.SOURCE_JOYSTICK) || event.actionMasked != MotionEvent.ACTION_MOVE) {
      return false
    }
    axes[0] = event.getAxisValue(MotionEvent.AXIS_X)
    axes[1] = event.getAxisValue(MotionEvent.AXIS_Y)
    // The right stick is Z and RZ on most pads; a pad without a Z axis sends it as RX and RY.
    val z = event.device?.getMotionRange(MotionEvent.AXIS_Z, event.source) != null
    axes[2] = event.getAxisValue(if (z) MotionEvent.AXIS_Z else MotionEvent.AXIS_RX)
    axes[3] = event.getAxisValue(if (z) MotionEvent.AXIS_RZ else MotionEvent.AXIS_RY)
    leftAxis = max(event.getAxisValue(MotionEvent.AXIS_LTRIGGER), event.getAxisValue(MotionEvent.AXIS_BRAKE))
    rightAxis = max(event.getAxisValue(MotionEvent.AXIS_RTRIGGER), event.getAxisValue(MotionEvent.AXIS_GAS))
    triggers()
    val hx = event.getAxisValue(MotionEvent.AXIS_HAT_X)
    val hy = event.getAxisValue(MotionEvent.AXIS_HAT_Y)
    hat = (if (hy < -0.5f) 1 shl UP else 0) or (if (hx > 0.5f) 1 shl RIGHT else 0) or
      (if (hy > 0.5f) 1 shl DOWN else 0) or (if (hx < -0.5f) 1 shl LEFT else 0)
    if (!connected) follow()
    send()
    return true
  }

  // The triggers as axes from -1 (let go) to 1 (pressed fully), from the axis or the button.
  private fun triggers() {
    axes[4] = (if (leftPressed) 1f else leftAxis.coerceIn(0f, 1f)) * 2 - 1
    axes[5] = (if (rightPressed) 1f else rightAxis.coerceIn(0f, 1f)) * 2 - 1
  }

  // The pad's buttons as they are (for a mod), and as the player's settings read them.
  private fun raw() = buttons or hat

  private fun all() = settings.logical(raw())

  private fun send() = GameHost.gamepad(connected, raw(), axes)

  // The stick that walks (or moves the pointer) and the one that looks, by the hand.
  private fun moveX() = axes[if (settings.leftHanded) 2 else 0]

  private fun moveY() = axes[if (settings.leftHanded) 3 else 1]

  private fun lookX() = axes[if (settings.leftHanded) 0 else 2]

  private fun lookY() = axes[if (settings.leftHanded) 1 else 3]

  // An action of the world held, or pressed this frame, on the player's button.
  private fun acting(action: String) = settings.buttons[action]?.let { down(it) } ?: false

  private fun acted(action: String) = settings.buttons[action]?.let { pressed(it) } ?: false

  private fun down(bit: Int) = all() and blocked.inv() and (1 shl bit) != 0

  private fun pressed(bit: Int) = down(bit) && before and (1 shl bit) == 0

  // Once a frame: the gamepad played as keys and a mouse, unless a mod reads it.
  private fun play(seconds: Float) {
    val aside = !connected || GameHost.gamepadRead()
    val now = GameHost.grabbed()
    blocked = blocked and all()
    if (aside != stepAside || now != grabbed) {
      letGo()
      stepAside = aside
      grabbed = now
      blocked = all()
      x = view.width / 2f
      y = view.height / 2f
    }
    if (!stepAside) {
      if (grabbed) world(seconds) else menus(seconds)
    }
    before = all()
  }

  private fun world(seconds: Float) {
    // Walking starts past the dead zone too, so a worn stick that leans does not walk.
    val move = max(MOVE, settings.dead)
    hold(KeyEvent.KEYCODE_W, moveY() < -move)
    hold(KeyEvent.KEYCODE_S, moveY() > move)
    hold(KeyEvent.KEYCODE_A, moveX() < -move)
    hold(KeyEvent.KEYCODE_D, moveX() > move)
    hold(KeyEvent.KEYCODE_SPACE, acting("jump"))
    hold(KeyEvent.KEYCODE_SHIFT_LEFT, acting("sneak"))
    hold(KeyEvent.KEYCODE_Q, acting("drop"))
    hold(KeyEvent.KEYCODE_E, acting("inventory"))
    hold(KeyEvent.KEYCODE_CTRL_LEFT, acting("sprint"))
    hold(KeyEvent.KEYCODE_F5, acting("perspective"))
    hold(KeyEvent.KEYCODE_TAB, acting("players"))
    hold(KeyEvent.KEYCODE_ESCAPE, acting("pause"))
    if (acted("hotbarLeft")) GameHost.scroll(0f, 1f)
    if (acted("hotbarRight")) GameHost.scroll(0f, -1f)
    // The right stick looks around: a finger that moves as the stick leans.
    val dx = curve(lookX()) * settings.look * view.width * seconds
    val dy = curve(lookY()) * settings.look * view.width * seconds * (if (settings.invertY) -1 else 1)
    val hitting = axes[5] > 0f
    val using = axes[4] > 0f
    if ((dx != 0f || dy != 0f || hitting || using) && !looking) {
      x = view.width / 2f
      y = view.height / 2f
      GameHost.pointer(0, 0, 0, x, y)
      looking = true
    }
    if (dx != 0f || dy != 0f) {
      x += dx
      y += dy
      GameHost.pointer(2, 0, 0, x, y)
    }
    button(0, hitting)
    button(1, using)
    if (looking && dx == 0f && dy == 0f && !hitting && !using) {
      GameHost.pointer(1, 0, 0, x, y)
      looking = false
    }
  }

  private fun menus(seconds: Float) {
    // The left stick moves a pointer the controls draw; A is its left button, X its right.
    val dx = curve(moveX()) * settings.pointer * view.width * seconds
    val dy = curve(moveY()) * settings.pointer * view.width * seconds
    if (dx != 0f || dy != 0f) {
      x = (x + dx).coerceIn(0f, max(view.width - 1f, 0f))
      y = (y + dy).coerceIn(0f, max(view.height - 1f, 0f))
      GameHost.pointer(2, 1, 0, x, y)
      showCursor(true)
    }
    if (down(A) || down(X)) showCursor(true)
    button(0, down(A))
    button(1, down(X))
    hold(KeyEvent.KEYCODE_SHIFT_LEFT, down(Y))
    hold(KeyEvent.KEYCODE_DPAD_UP, down(UP))
    hold(KeyEvent.KEYCODE_DPAD_RIGHT, down(RIGHT))
    hold(KeyEvent.KEYCODE_DPAD_DOWN, down(DOWN))
    hold(KeyEvent.KEYCODE_DPAD_LEFT, down(LEFT))
    hold(KeyEvent.KEYCODE_ESCAPE, down(B) || down(START))
    if (pressed(LEFT_BUMPER)) GameHost.scroll(0f, 1f)
    if (pressed(RIGHT_BUMPER)) GameHost.scroll(0f, -1f)
    // The right stick scrolls lists, a few steps a second.
    scroll -= curve(lookY()) * SCROLL * seconds
    while (abs(scroll) >= 1f) {
      GameHost.scroll(0f, sign(scroll))
      scroll -= sign(scroll)
    }
  }

  private fun showCursor(shown: Boolean) {
    if (shown == cursorShown && !shown) return
    cursorShown = shown
    cursor(x, y, shown)
  }

  // A stick past its dead zone, softer near the middle.
  private fun curve(value: Float): Float {
    val dead = settings.dead
    val past = (abs(value) - dead) / (1 - dead)
    return if (past <= 0f) 0f else sign(value) * past * past
  }

  private fun hold(code: Int, wanted: Boolean) {
    if (wanted == keys.contains(code)) return
    if (wanted) keys.add(code) else keys.remove(code)
    GameHost.key(code, if (wanted) 0 else 1, 0)
  }

  private fun button(which: Int, wanted: Boolean) {
    if (mouse[which] == wanted) return
    mouse[which] = wanted
    GameHost.pointer(if (wanted) 0 else 1, 1, which, x, y)
  }

  // Lets go of everything these controls hold: when the game takes or gives back the
  // cursor, when a mod starts reading the gamepad, and when the gamepad goes.
  private fun letGo() {
    for (code in keys) GameHost.key(code, 1, 0)
    keys.clear()
    button(0, false)
    button(1, false)
    if (looking) GameHost.pointer(1, 0, 0, x, y)
    looking = false
    scroll = 0f
    showCursor(false)
  }

  private companion object {
    // GLFW's gamepad buttons, by bit (android/game/host/gamehost.h).
    const val A = GamepadSettings.A
    const val B = GamepadSettings.B
    const val X = GamepadSettings.X
    const val Y = GamepadSettings.Y
    const val LEFT_BUMPER = GamepadSettings.LEFT_BUMPER
    const val RIGHT_BUMPER = GamepadSettings.RIGHT_BUMPER
    const val BACK = GamepadSettings.BACK
    const val START = GamepadSettings.START
    const val GUIDE = GamepadSettings.GUIDE
    const val LEFT_THUMB = GamepadSettings.LEFT_THUMB
    const val RIGHT_THUMB = GamepadSettings.RIGHT_THUMB
    const val UP = GamepadSettings.UP
    const val RIGHT = GamepadSettings.RIGHT
    const val DOWN = GamepadSettings.DOWN
    const val LEFT = GamepadSettings.LEFT
    val BUTTONS = mapOf(
      KeyEvent.KEYCODE_BUTTON_A to A,
      KeyEvent.KEYCODE_BUTTON_B to B,
      KeyEvent.KEYCODE_BUTTON_X to X,
      KeyEvent.KEYCODE_BUTTON_Y to Y,
      KeyEvent.KEYCODE_BUTTON_L1 to LEFT_BUMPER,
      KeyEvent.KEYCODE_BUTTON_R1 to RIGHT_BUMPER,
      KeyEvent.KEYCODE_BUTTON_SELECT to BACK,
      KeyEvent.KEYCODE_BUTTON_START to START,
      KeyEvent.KEYCODE_BUTTON_MODE to GUIDE,
      KeyEvent.KEYCODE_BUTTON_THUMBL to LEFT_THUMB,
      KeyEvent.KEYCODE_BUTTON_THUMBR to RIGHT_THUMB,
      KeyEvent.KEYCODE_DPAD_UP to UP,
      KeyEvent.KEYCODE_DPAD_RIGHT to RIGHT,
      KeyEvent.KEYCODE_DPAD_DOWN to DOWN,
      KeyEvent.KEYCODE_DPAD_LEFT to LEFT,
    )

    const val MOVE = 0.35f
    // Eight list steps a second at full lean; the look and the pointer are the player's.
    const val SCROLL = 8f

    fun isGamepad(sources: Int) =
      sources and InputDevice.SOURCE_GAMEPAD == InputDevice.SOURCE_GAMEPAD ||
        sources and InputDevice.SOURCE_JOYSTICK == InputDevice.SOURCE_JOYSTICK
  }
}
