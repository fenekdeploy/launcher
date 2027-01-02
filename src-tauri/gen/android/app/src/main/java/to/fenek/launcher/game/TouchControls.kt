package to.fenek.launcher.game

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PointF
import android.graphics.Rect
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import android.text.InputFilter
import android.text.InputType
import android.util.Log
import android.util.TypedValue
import android.view.Choreographer
import android.view.DisplayCutout
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.WindowInsets
import android.view.WindowManager
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.io.File
import java.util.Locale
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.atan2
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

// The game screen's touch controls (stage 4),
// drawn over the game's surface. While the game holds the cursor (the player is in the
// world) they are the play buttons: the pad walks, a finger elsewhere looks around, a tap
// uses and a held finger hits; the hotbar's slots take taps. In the game's menus a finger
// is the pointer and one button opens the keyboard. Every touch becomes the keys and the
// mouse a computer would send, through GameHost, so any version and any mod sees plain
// input.
@SuppressLint("ViewConstructor")
class TouchControls(
  context: Context,
  // What takes the input: the game, or nothing in the launcher's editor (TouchEditor).
  private val game: ControlsGame = RunningGame,
  // A mouse's own events go to the game as a mouse.
  private val mouse: (MotionEvent) -> Boolean,
) : View(context) {
  // The editor by itself, opened in the launcher with no game behind it: it opens as soon
  // as the view has its size, and says when it is closed.
  private val alone = game === NoGame
  var onEditorClosed: ((Boolean) -> Unit)? = null

  private val dp = resources.displayMetrics.density

  // The game's options.txt, once the launch is known: its GUI scale says where the hotbar is,
  // and its folder keeps where the player put the controls (TouchLayout).
  var options: File? = null
    set(value) {
      field = value
      layout = TouchLayout.load(value?.parentFile, TouchLayout.forAll(context))
      gamepad?.dir = value?.parentFile
      onLayout?.invoke(usedWord())
      gyro.reload()
      ownKeys = keysOf(layout)
      guiScale = readGuiScale()
      readModKeys()
      place()
      invalidate()
    }

  // Looking around by turning the phone: off unless the player turned it on.
  private val gyro = GyroLook(context)
  // The game's mouse sensitivity (options.txt), which says how far a pixel turns the view.
  private var mouseSensitivity = 0.5f

  /** The mods of this game whose keys get a button, set before [options]. */
  var modKeys: List<ModKey> = listOf()
    set(value) {
      field = value
      modButtons = value.map { Button(0, null, HOLD, TouchLayout.MOD + it.id, it.name).apply { picture = it.picture } }
    }

  // The editor's words, in the launcher's language.
  var words = TouchWords()
  private var grabbed = false
  private var sneaking = false

  /** Called when the game takes or gives back the cursor (the mouse capture follows it). */
  var onGrab: ((Boolean) -> Unit)? = null

  /**
   * "Invite friends" in the game's menus (stage 15): shown while the game plays its
   * own world on a phone that may host it, and pressed it takes the player to the
   * launcher's Worlds tab.
   */
  var onInvite: (() -> Unit)? = null

  /**
   * The game's frame, percent of the screen on each side (stage 6), and what sets a
   * new one while the game runs: "Controls" shows it as a row while it is set.
   */
  var framePercent = GameFrame.WHOLE
  // The screen's refresh rate, set by the game screen once the launch is read.
  var pace: GamePace? = null
  var onFramePercent: ((Int) -> Unit)? = null
  // The player's gamepad: its settings open from these controls' while one is connected.
  var gamepad: GamepadControls? = null
  var invitable = false
    set(value) {
      if (field == value) return
      field = value
      if (value && !grabbed) saidInvite()
      foldMenuKeys()
      invalidate()
    }

  /**
   * A mouse or a keyboard of its own is in use (a Chromebook, a tablet with a keyboard):
   * the play buttons are not drawn until a finger touches the screen again.
   */
  var desk = false
    set(value) {
      if (field == value) return
      field = value
      invalidate()
    }

  private class Button(val key: Int, var icon: Path?, var kind: Int, var id: String = "", val label: String = "") {
    // Where it is drawn, and where a finger takes it: at least 44 dp, even for a small one.
    val rect = RectF()
    val hit = RectF()
    var pressed = false
    // A toggle that is on (sprint).
    var on = false
    var visible = true
    // Its own opacity, as the layout says (format 2).
    var alpha = 1f
    // A button of the player's own: the keys and mouse buttons it presses together, and
    // where it is on the screen. Empty for a control of ours, which has its one key.
    var codes: List<Int> = listOf()
    var where = TouchLayout.IN_GAME
    // A mod's own picture, on the button of its key.
    var picture: Bitmap? = null
  }

  private val jump = Button(KeyEvent.KEYCODE_SPACE, TouchIcons.path("jump"), HOLD)
  private val sprint = Button(KeyEvent.KEYCODE_CTRL_LEFT, TouchIcons.path("sprint"), TOGGLE)
  private val inventory = Button(KeyEvent.KEYCODE_E, TouchIcons.path("inventory"), TAP)
  private val chat = Button(KeyEvent.KEYCODE_T, TouchIcons.path("chat"), TAP)
  private val view = Button(KeyEvent.KEYCODE_F5, TouchIcons.path("view"), TAP)
  private val pause = Button(KeyEvent.KEYCODE_ESCAPE, TouchIcons.path("pause"), TAP)
  // "More" opens a row of the keys a player wants now and then.
  private val more = Button(0, TouchIcons.path("more"), TAP)
  private val drop = Button(KeyEvent.KEYCODE_Q, TouchIcons.path("drop"), TAP)
  private val swap = Button(KeyEvent.KEYCODE_F, TouchIcons.path("swap"), TAP)
  private val players = Button(KeyEvent.KEYCODE_TAB, TouchIcons.path("players"), HOLD)
  // The middle button, held where the crosshair is: the block looked at goes into the hand.
  private val pick = Button(2, TouchIcons.path("pick"), MOUSE)
  private val screenshot = Button(KeyEvent.KEYCODE_F2, TouchIcons.path("screenshot"), TAP)
  private val hideHud = Button(KeyEvent.KEYCODE_F1, TouchIcons.path("hide-hud"), TAP)
  private val tray = listOf(drop, swap, players, pick, screenshot, hideHud)
  // The gyroscope's (stage 2), put on the screen from the library: a tap turns the
  // gyroscope on or off, holding it pauses the gyroscope while the phone goes back to where
  // it is comfortable. Faint while the gyroscope is off.
  private val gyroButton = Button(0, TouchIcons.path("gyro"), GYRO, "gyro")
  private var gyroDownAt = 0L
  private var trayOpen = false
  // The keys of mods: one or two of them, and every held one, are buttons of their
  // own beside "More"; the others are in the row "Mods" opens. The player moves any of them
  // out of the row and back in the editor.
  private val mods = Button(0, TouchIcons.path("catalog"), TAP)
  private var modButtons: List<Button> = listOf()
  private var modsOut: List<Button> = listOf()
  private var modsIn: List<Button> = listOf()
  private var modsOpen = false
  private val keyboard = Button(0, TouchIcons.path("keyboard"), TAP)
  private val invite = Button(0, TouchIcons.path("invite"), TAP)
  // In the game's menus: while on, a finger is the right button (half a stack, a villager's
  // trade), or holds Shift (a whole stack at once).
  private val rightClick = Button(1, TouchIcons.path("right-click"), TOGGLE)
  private val shiftClick = Button(KeyEvent.KEYCODE_SHIFT_LEFT, TouchIcons.path("shift-click"), TOGGLE)
  // The arrow in the menus: on, a finger moves an arrow like a touchpad and clicks
  // at its tip; off (the usual), the finger itself is the mouse. Kept on the phone.
  private val pointerKey = Button(0, TouchIcons.path("pointer"), TOGGLE)
  private val pointerPrefs = context.getSharedPreferences(PointerSettings.PREFS, Context.MODE_PRIVATE)
  private var pointer: PointerSettings =
    try {
      PointerSettings.from(pointerPrefs.all)
    } catch (e: RuntimeException) {
      PointerSettings()
    }
  private var arrowX = 0f
  private var arrowY = 0f
  private var arrowShape = PointerArt.ARROW
  // What the menus say for a few seconds at the top (the arrow was turned on).
  private var menuSaid: String? = null
  private var menuSaidUntil = 0L
  // The schemes' own buttons (stage 2): sneaking beside a joystick, and with the crosshair
  // the left and the right button.
  private val sneakButton = Button(KeyEvent.KEYCODE_SHIFT_LEFT, TouchIcons.path("sneak"), TOGGLE)
  private val attack = Button(0, TouchIcons.path("attack"), MOUSE)
  private val use = Button(1, TouchIcons.path("use"), MOUSE)
  private val allButtons = listOf(jump, sprint, sneakButton, attack, use, inventory, chat, view, pause, more, mods)
  // The buttons of the scheme in use (place() keeps it).
  private var fixedButtons = allButtons
  private val ids =
    mapOf(
      jump to "jump",
      sprint to "sprint",
      sneakButton to "sneak",
      attack to "attack",
      use to "use",
      inventory to "inventory",
      chat to "chat",
      view to "view",
      pause to "pause",
      more to "more",
      mods to "mods",
    )
  private val trayIds =
    mapOf(
      drop to "drop",
      swap to "swap",
      players to "players",
      pick to "pick",
      screenshot to "screenshot",
      hideHud to "hideHud",
    )
  // The buttons of "More" a layout put on the screen by themselves (stage 3): the same keys
  // as the row's, at the main size, shown while the layout gives them a place.
  private val extras = trayIds.map { (button, id) -> Button(button.key, button.icon, button.kind, id) } + gyroButton
  private var placedExtras: List<Button> = listOf()

  // Where the player put the controls, and the buttons of their own keys.
  private var layout = TouchLayout()
  private var ownKeys: List<Button> = listOf()
  private val menuKeys get() = ownKeys.filter { it.where != TouchLayout.IN_GAME }
  private val playButtons: List<Button>
    get() {
      // The editor shows those of the menus too: they are moved and changed there.
      val own = ownKeys.filter { editing || it.where != TouchLayout.IN_MENUS }
      val shown = fixedButtons + placedExtras + modsOut + (if (trayOpen) tray else listOf()) + (if (modsOpen) modsIn else listOf()) + own
      if (!down.visible) return shown
      // The state's button takes the sneak button's place while it is there.
      return (if (downTookSneak) shown - sneakButton else shown) + down
    }

  // The buttons by the player's state (stage 4), from what the skins mod says
  // (GameActivity reads its file): in water and flying the jump button swims or goes up
  // and this one goes down, riding it gets off. Sneak held, in each case.
  private val down = Button(KeyEvent.KEYCODE_SHIFT_LEFT, TouchIcons.path("swim-down"), HOLD, "swimDown").apply { visible = false }
  private var downTookSneak = false
  private var downSince = 0L

  // Where an open container's slots are, from the skins mod; null when none is open
  // or the mod is not there. The arrow stops in a slot's middle as the finger lets go.
  var slots: GameSlots? = null
    set(value) {
      field = value
      foldMenuKeys()
    }

  // ----- the menus' keys step aside -----

  // Where the open menu has something to press, from the skins mod; null in the world, or
  // when the mod is not there. When the menu reaches any of our keys they all go behind a
  // small tab at the screen's edge, and come back when it does not. A tap on the tab brings
  // them out over the menu until one is used or the tab is tapped again.
  var cover: MenuCover? = null
    set(value) {
      field = value
      foldMenuKeys()
    }
  private var folded = false
  private var unfolded = false
  private val tab = RectF()
  private val menuKeysShown get() = !folded || unfolded

  private fun menuRects(): List<RectF> {
    val fixed = arrayListOf(keyboard, rightClick, shiftClick, pointerKey)
    if (options != null) fixed += listOf(edit, controlsButton)
    if (invitable) fixed += invite
    return (fixed + menuKeys).map { it.rect }
  }

  private fun foldMenuKeys() {
    val menu = cover
    val now =
      menu != null &&
        (menu.unknown ||
          menuRects().any { r ->
            menu.hits(r.left, r.top, r.right, r.bottom, width.toFloat(), height.toFloat()) ||
              slots?.hits(r.left, r.top, r.right, r.bottom, width.toFloat(), height.toFloat()) == true
          })
    if (now == folded) return
    folded = now
    unfolded = false
    saidTab()
    invalidate()
  }

  // Whether a finger that came down at a place takes the tab. The tab is thinner than a
  // finger, so it is taken from beside it too, but only where the menu has nothing.
  private fun onTab(x: Float, y: Float): Boolean {
    if (x < tab.right && y > tab.top && y < tab.bottom) return true
    val menu = cover ?: return false
    val beside = (if (menu.unknown) TAB_REACH_BLIND else TAB_REACH) * dp
    if (x > tab.right + beside || y < tab.top || y > tab.bottom) return false
    val r = 2 * dp
    val w = width.toFloat()
    val h = height.toFloat()
    return !menu.hits(x - r, y - r, x + r, y + r, w, h) && slots?.hits(x - r, y - r, x + r, y + r, w, h) != true
  }

  // A key of the menus was used, or the tab was tapped: the keys go back behind it.
  private fun tuck(open: Boolean = false) {
    if (!folded || unfolded == open) return
    unfolded = open
    saidTab()
    invalidate()
  }

  private fun saidTab() =
    Log.i(TAG, "touch menu: tab ${tab.centerX().roundToInt()} ${tab.centerY().roundToInt()} ${if (!folded) "gone" else if (unfolded) "open" else "closed"}")

  /** The words the skins mod says hold now (`water fly ride mob`), only those known. */
  var state: Set<String> = emptySet()
    set(value) {
      val known = value.intersect(STATES)
      if (field == known) return
      field = known
      place()
      invalidate()
    }
  private var padHidden = false
  private var padAlpha = 1f

  // A control's id in the layout.
  private fun idOf(button: Button) = ids[button] ?: button.id

  private fun keysOf(from: TouchLayout) =
    from.keys.mapIndexed { i, k ->
      val kind = when (k.mode) { TouchLayout.TOGGLE -> TOGGLE; TouchLayout.ONCE -> TAP; else -> HOLD }
      Button(0, null, kind, "key:$i", k.label ?: keyNames(k)).apply {
        codes = k.codes
        where = k.where
      }
    }

  // The names of all a button of the player's own presses.
  private fun keyNames(own: TouchLayout.Key) = own.codes.joinToString(" + ") { keyName(it) }

  // A key's name on its button and in «Add a key»: the mouse's and Space's in the player's
  // language, the others as on a keyboard.
  private fun keyName(code: Int): String =
    when (code) {
      in TouchLayout.MOUSE -> words.mouseKeys.getOrElse(TouchLayout.MOUSE.indexOf(code)) { "?" }
      KeyEvent.KEYCODE_SPACE -> words.keySpace
      else -> TouchLayout.name(code)
    }

  // A button's key down or up; of the player's own, all it presses: down in their order
  // (Shift before the click), up the other way round.
  private fun send(button: Button, down: Boolean) {
    if (button.codes.isEmpty()) {
      if (down || !heldBesides(button, button.key)) key(button.key, down)
      return
    }
    for (code in if (down) button.codes else button.codes.reversed()) {
      if (!down && heldBesides(button, code)) continue
      when (code) {
        TouchLayout.WHEEL_UP -> if (down) game.scroll(0f, 1f)
        TouchLayout.WHEEL_DOWN -> if (down) game.scroll(0f, -1f)
        in TouchLayout.MOUSE -> if (grabbed) click(TouchLayout.MOUSE.indexOf(code), down) else menuClick(TouchLayout.MOUSE.indexOf(code), down)
        else -> key(code, down)
      }
    }
  }

  // Whether another control holds this key too: a button that lets go then leaves it down.
  // A finger that hits by holding still on the world holds the left mouse button.
  private fun heldBesides(button: Button?, code: Int): Boolean =
    (allButtons + tray + extras + modButtons + ownKeys + down).any {
      it !== button && (it.on || (it.pressed && (it.kind == HOLD || it.kind == MOUSE))) && code in pressedBy(it)
    } ||
      (code == KeyEvent.KEYCODE_SHIFT_LEFT && ((shiftClick !== button && shiftClick.on) || sneaking)) ||
      (code == KeyEvent.KEYCODE_CTRL_LEFT && edgeSprint) ||
      (code == TouchLayout.MOUSE_LEFT && owners.values.any { it is Owner.Look && it.hitting }) ||
      PAD_KEYS.any { (bit, key) -> key == code && padKeys and bit != 0 }

  // What a button presses, a mouse's button by the layout's code for it.
  private fun pressedBy(button: Button): List<Int> =
    button.codes.ifEmpty { listOf(if (button.kind == MOUSE) TouchLayout.MOUSE.elementAt(button.key) else button.key) }

  // A mouse button in the menus: where the arrow points, or where a finger last was.
  private fun menuClick(button: Int, down: Boolean) {
    val arrow = arrowOn()
    game.pointer(if (down) 0 else 1, 1, button, if (arrow) arrowX else pointerX, if (arrow) arrowY else pointerY)
  }

  // A finger on a button of the player's own, in the world and in the menus.
  private fun pressOwn(button: Button): Owner {
    if (button.kind == TOGGLE) {
      button.on = !button.on
      send(button, button.on)
      invalidate()
      return Owner.None
    }
    button.pressed = true
    send(button, true)
    if (button.kind == TAP) send(button, false)
    invalidate()
    return Owner.Press(button)
  }

  // The editor, opened from the game's menus: the controls are moved over a paused game,
  // and nothing goes to the game meanwhile ("drag and press": a finger drags
  // a control, a tap opens its card, and four keys along the top).
  private val edit = Button(0, TouchIcons.path("edit"), TAP)
  // The menus' key to the controls' settings, the layouts and the gyroscope.
  private val controlsButton = Button(0, TouchIcons.path("settings"), TAP)
  private var editing = false
  private var draft = TouchLayout()
  // The control whose card is open, and the one a finger holds.
  private var chosen: String? = null
  private var held: String? = null
  private var dragId = -1
  private var dragDx = 0f
  private var dragDy = 0f
  // Where the dragging finger came down: a control moves once the finger has gone past
  // the slop, so a tap opens its card.
  private var dragFromX = 0f
  private var dragFromY = 0f
  private var dragging = false
  // While a control is dragged: where it was, the lines it lines up on, and what it would
  // cover; let go there, it slides back.
  private val from = RectF()
  private var guideX = Float.NaN
  private var guideY = Float.NaN
  private var blocking: List<RectF> = listOf()
  private var sliding: ValueAnimator? = null
  // The editor's keys along the top: undo, reset, add and «Done».
  private class BarKey(val word: String?, val icon: String, val ok: Boolean, val on: Boolean, val action: () -> Unit) {
    val rect = RectF()
  }
  private var barKeys: List<BarKey> = listOf()
  private val bar = RectF()
  // The chosen control's card: its name, its size, how well it is seen, and taking it off.
  private class Hit(val rect: RectF, val action: () -> Unit)
  private var cardHits: List<Hit> = listOf()
  private val card = RectF()
  private val cardMinus = RectF()
  private val cardPlus = RectF()
  private val cardTiles = List(3) { RectF() }
  private val cardRemove = RectF()
  private var cardSizeY = 0f
  private var cardSeenY = 0f
  // A key of the player's own has a second column: how it works and its own word.
  private val cardModes = List(3) { RectF() }
  private val cardLabel = RectF()
  // Where it is on the screen, the keys it presses together and one more of them.
  private val cardWheres = List(3) { RectF() }
  private val cardKeys = List(TouchLayout.MAX_TOGETHER) { RectF() }
  private val cardAdd = RectF()
  private var cardWhereY = Float.NaN
  private var cardKeysY = Float.NaN
  private var cardModeY = Float.NaN
  private var cardLabelY = Float.NaN
  // The drafts before each change, for undo.
  private val undos = ArrayDeque<TouchLayout>()
  private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { textAlign = Paint.Align.CENTER }
  private val keyText = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create("sans-serif-medium", Typeface.BOLD) }
  private val dashed = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    style = Paint.Style.STROKE
    strokeWidth = 2 * dp
    pathEffect = DashPathEffect(floatArrayOf(6 * dp, 4 * dp), 0f)
  }
  private val block = BlockDrawable(dp, BlockDrawable.KEY)
  private var safe = RectF()

  // The pad: three cells by three with gaps between, the middle one is sneaking. The
  // corners show only while forward or back is held, as the ways to go aslant.
  private val pad = RectF()
  private val sneak = RectF()
  private var padKeys = 0

  private val hotbar = RectF()
  private var guiScale = 0

  // Who each finger belongs to, by pointer id.
  private sealed class Owner {
    object None : Owner()
    object Pad : Owner()
    // The cross's middle held, when sneaking is held rather than switched.
    object SneakHeld : Owner()
    object Hotbar : Owner()
    class Pointer(val right: Boolean) : Owner()
    // A finger moving the arrow: a tap clicks at its tip, a hold drags with `button`.
    class Arrow(val x: Float, val y: Float, val time: Long) : Owner() {
      var lastX = x
      var lastY = y
      var lastTime = time
      var holding = false
      var button = 0
    }
    // A second finger in the menus: the two scroll lists, a step for each 24 dp.
    class Scroll(var y: Float) : Owner()
    class Press(val button: Button) : Owner()
    class Look(val x: Float, val y: Float, val time: Long) : Owner() {
      // Where the finger was last, so the view turns by its way times the sensitivity.
      var lastX = x
      var lastY = y
      var moved = false
      var hitting = false
    }
  }

  private val owners = HashMap<Int, Owner>()
  private var lookX = 0f
  private var lookY = 0f
  private var slot = -1

  private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
  private val edge = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    style = Paint.Style.STROKE
    strokeWidth = dp
  }
  private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    style = Paint.Style.STROKE
    strokeCap = Paint.Cap.ROUND
    strokeJoin = Paint.Join.ROUND
    color = TEXT
  }
  // The icons' cells, square and unsmoothed, like the game's own pixels.
  private val cells = Paint().apply { style = Paint.Style.FILL }
  private val shape = Path()

  init {
    isFocusable = true
    isFocusableInTouchMode = true
    setOnGenericMotionListener { _, event -> mouse(event) }
  }

  // Follows the game: the play buttons come and go with the cursor it holds.
  private val frame = object : Choreographer.FrameCallback {
    override fun doFrame(frameTimeNanos: Long) {
      val now = game.grabbed()
      if (now != grabbed) {
        if (editing) stopEditing(false)
        letGo()
        grabbed = now
        if (grabbed) {
          hideKeyboard()
          guiScale = readGuiScale()
          readModKeys()
          place()
          saidMods()
        } else {
          // The game puts its cursor in the middle as a menu opens.
          arrowX = width / 2f
          arrowY = height / 2f
          pointerX = arrowX
          pointerY = arrowY
        }
        startTour(grabbed)
        said()
        invalidate()
        onGrab?.invoke(grabbed)
        if (grabbed) maybeWizard()
      }
      holdCheck()
      gyroFrame()
      if (!grabbed && (pointer.arrow || padCursor != null)) {
        val shape = game.cursorShape()
        if (shape != arrowShape) {
          arrowShape = shape
          invalidate()
        }
      }
      // The player closed the keyboard (back, a swipe): the keys go to the game again.
      if (typing) {
        if (keyboardShown()) keyboardSeen = true else if (keyboardSeen) stopTyping()
      }
      Choreographer.getInstance().postFrameCallback(this)
    }
  }

  private fun saidInvite() =
    Log.i(TAG, "touch controls: invite ${invite.rect.centerX().roundToInt()} ${invite.rect.centerY().roundToInt()}")

  private fun saidMenuKeys() {
    for (r in menuKeys.map { it.rect }) Log.i(TAG, "touch menu: own ${r.centerX().roundToInt()} ${r.centerY().roundToInt()}")
  }

  // Where the controls are, in numbers only, each time the game takes or gives back the
  // cursor: the phone lab's play test presses them by these (.github/android-lab/play.mjs).
  private fun said() {
    if (!grabbed) {
      Log.i(TAG, "touch menu: controls ${controlsButton.rect.centerX().roundToInt()} ${controlsButton.rect.centerY().roundToInt()}")
      Log.i(TAG, "touch controls: menu, edit ${edit.rect.centerX().roundToInt()} ${edit.rect.centerY().roundToInt()}")
      Log.i(TAG, "touch menu: pointer ${pointerKey.rect.centerX().roundToInt()} ${pointerKey.rect.centerY().roundToInt()} ${if (pointer.arrow) "on" else "off"}")
      Log.i(TAG, "touch menu: keyboard ${keyboard.rect.centerX().roundToInt()} ${keyboard.rect.centerY().roundToInt()}")
      if (invitable) saidInvite()
      saidMenuKeys()
      if (folded) saidTab()
      return
    }
    val unit = (pad.width() / 3).roundToInt()
    Log.i(
      TAG,
      "touch controls: world, pad ${pad.centerX().roundToInt()} ${pad.centerY().roundToInt()} $unit, " +
        "jump ${jump.rect.centerX().roundToInt()} ${jump.rect.centerY().roundToInt()}, " +
        "pause ${pause.rect.centerX().roundToInt()} ${pause.rect.centerY().roundToInt()}, " +
        "hotbar ${hotbar.left.roundToInt()} ${hotbar.centerY().roundToInt()} ${hotbar.width().roundToInt()}, scale $guiScale, " +
        "more ${more.rect.centerX().roundToInt()} ${more.rect.centerY().roundToInt()}",
    )
  }

  override fun onAttachedToWindow() {
    super.onAttachedToWindow()
    if (alone) return
    Choreographer.getInstance().postFrameCallback(frame)
    if (fpsOn) startFps()
  }

  override fun onDetachedFromWindow() {
    Choreographer.getInstance().removeFrameCallback(frame)
    removeCallbacks(fpsTick)
    gyro.stop()
    gyro.cancelCalibration()
    letGo()
    super.onDetachedFromWindow()
  }

  // The game lets go of every key and button as its window loses the focus: the controls do
  // too, so a switch does not stay lit over a key that is up.
  override fun onWindowFocusChanged(hasWindowFocus: Boolean) {
    super.onWindowFocusChanged(hasWindowFocus)
    if (!hasWindowFocus) letGo()
  }

  override fun onSizeChanged(w: Int, h: Int, oldw: Int, oldh: Int) {
    super.onSizeChanged(w, h, oldw, oldh)
    guiScale = readGuiScale()
    place()
    if (alone && isAttachedToWindow && options != null && w > 0 && h > 0) startEditing()
  }

  // The cut-out moves to the other side when the phone turns over (landscape to the
  // other landscape keeps the size, so no onSizeChanged), and the first insets can come
  // after the first size: the places follow the insets too.
  override fun onApplyWindowInsets(insets: WindowInsets): WindowInsets {
    val answer = super.onApplyWindowInsets(insets)
    post {
      place()
      invalidate()
    }
    return answer
  }

  // Where everything goes, from the screen's size, its cut-outs and the game's GUI scale.
  private fun place() {
    val w = width.toFloat()
    val h = height.toFloat()
    if (w <= 0 || h <= 0) return
    val cutout = if (Build.VERSION.SDK_INT >= 28) rootWindowInsets?.displayCutout else null
    // The screen past its cut-outs, and the safe area 14 dp in from it.
    val past = pictureCut ?: Rect(cutout?.safeInsetLeft ?: 0, cutout?.safeInsetTop ?: 0, cutout?.safeInsetRight ?: 0, cutout?.safeInsetBottom ?: 0)
    val left = past.left.toFloat()
    val right = w - past.right
    val top = past.top.toFloat()
    val bottom = h - past.bottom
    safe = RectF(left + EDGE * dp, top + EDGE * dp, right - EDGE * dp, bottom - EDGE * dp)
    // The sizes and places of the design, drawn for a phone of 888 by 400 dp: each
    // control keeps its distance from the nearer edges.
    val main = MAIN * dp
    val small = SMALL * dp
    val finger = TOUCH * dp
    val gap = 10 * dp

    val now = current()
    val scheme = now.scheme
    fixedButtons =
      allButtons.filter {
        when (it) {
          sneakButton -> scheme != TouchLayout.PAD
          // Beside the taps of the other schemes, only where the player put them (the library).
          attack, use -> scheme == TouchLayout.CROSSHAIR || now.places[idOf(it)]?.hidden == false
          else -> true
        }
      }
    sneakButton.kind = if (now.sneakHold) HOLD else TOGGLE

    at(pad, left + 102 * dp, bottom - 130 * dp, (if (cross()) PAD else STICK) * dp)
    val cell = (pad.width() - 2 * gap) / 3
    sneak.set(pad.left + cell + gap, pad.top + cell + gap, pad.left + 2 * cell + gap, pad.top + 2 * cell + gap)
    at(jump.rect, right - 64 * dp, bottom - 148 * dp, main)
    at(sprint.rect, right - 124 * dp, bottom - 118 * dp, main)
    at(sneakButton.rect, right - 64 * dp, bottom - 89 * dp, main)
    at(attack.rect, right - 64 * dp, bottom - 224 * dp, ATTACK * dp)
    at(use.rect, right - 136 * dp, bottom - 195 * dp, main)

    // The small buttons along the top left, 44 dp to a finger each and 10 dp apart: the
    // game shows its own tips and advancements at the top right. For the left hand they
    // go to the top right, 66 dp lower, under those tips.
    val row = safe.top + finger / 2 + if (now.leftHanded) 66 * dp else 0f
    at(pause.rect, safe.left + finger / 2, row, small)
    at(chat.rect, safe.left + finger * 1.5f + gap, row, small)
    at(view.rect, safe.left + finger * 2.5f + 2 * gap, row, small)
    at(more.rect, safe.left + finger * 3.5f + 3 * gap, row, small)

    // The hotbar, as the game draws it: 182 by 22 of its pixels, at the bottom middle.
    val s = guiScale.toFloat()
    val guiWidth = ceil(w / s)
    val guiHeight = ceil(h / s)
    val x = floor(guiWidth / 2 - 91) * s
    val y = (guiHeight - 22) * s
    hotbar.set(x, y, x + 182 * s, y + 22 * s)
    at(inventory.rect, hotbar.right + gap + finger / 2, bottom - 36 * dp, small)
    if (inventory.rect.right + gap > sprint.rect.left || inventory.rect.right > safe.right) {
      at(inventory.rect, sprint.rect.centerX(), sprint.rect.top - gap - finger / 2, small)
    }
    // For the left hand, the world's controls change sides (the cross keeps its ways).
    if (now.leftHanded) {
      val axis = left + right
      for (r in listOf(pad, sneak) + allButtons.map { it.rect }) r.set(axis - r.right, r.top, axis - r.left, r.bottom)
    }

    // In the game's menus: a column along the left edge, from above the line where the
    // chat is typed (12 of the game's pixels) up: the keyboard, the editor, the controls'
    // settings and the two switches. The game's own buttons (a new world's «Create», a list's «Done») sit at
    // the bottom middle, and on a narrow phone a row would reach them. "Invite friends"
    // at the bottom right.
    val menuRow = min(safe.bottom - finger / 2, h - 14 * s - gap - finger / 2)
    val column = safe.left + finger / 2
    at(keyboard.rect, column, menuRow, finger)
    at(edit.rect, column, menuRow - (finger + gap), finger)
    at(controlsButton.rect, column, menuRow - 2 * (finger + gap), finger)
    at(rightClick.rect, column, menuRow - 3 * (finger + gap), finger)
    at(shiftClick.rect, column, menuRow - 4 * (finger + gap), finger)
    at(pointerKey.rect, column, menuRow - 5 * (finger + gap), finger)
    pointerKey.on = pointer.arrow
    at(invite.rect, safe.right - finger / 2, menuRow, finger)
    placeTab(cutout, menuRow - 2.5f * (finger + gap), gap)
    arrange(now, main)
    placeMods(now, small, finger, gap, row, if (now.leftHanded) left + right else null)
    placeRow(tray, tray.size, more, 0, small, finger, gap)
    placeRow(modsIn, MODS_ACROSS, mods, 2, small, finger, gap)
    if (trying == null) foldMenuKeys()
    if (trying == null) placeDown(right, bottom, main, if (now.leftHanded) left + right else null)
  }

  // The state's button: where the sneak button is when the scheme has it, else where it
  // would be. In the editor there is none, and the jump button is the jump.
  private fun placeDown(right: Float, bottom: Float, main: Float, mirror: Float?) {
    val word =
      when {
        editing -> null
        "ride" in state -> "ride"
        "fly" in state -> "fly"
        "water" in state -> "water"
        else -> null
      }
    jump.icon = TouchIcons.path(when (word) { "fly" -> "fly-up"; "water" -> "swim-up"; else -> "jump" })
    val wasShown = down.visible
    down.visible = word != null
    if (word == null) {
      downTookSneak = false
      if (wasShown) Log.i(TAG, "touch state: buttons gone")
      return
    }
    down.icon = TouchIcons.path(when (word) { "ride" -> "dismount"; "fly" -> "fly-down"; else -> "swim-down" })
    down.id = when (word) { "ride" -> "dismount"; "fly" -> "flyDown"; else -> "swimDown" }
    downTookSneak = sneakButton in fixedButtons && sneakButton.visible
    if (downTookSneak) {
      down.rect.set(sneakButton.rect)
      down.alpha = sneakButton.alpha
    } else {
      at(down.rect, right - 64 * dp, bottom - 89 * dp, main)
      if (mirror != null) down.rect.set(mirror - down.rect.right, down.rect.top, mirror - down.rect.left, down.rect.bottom)
      down.alpha = 1f
    }
    if (!wasShown) {
      downSince = SystemClock.uptimeMillis()
      postInvalidateDelayed(DOWN_NAMED_MS + 100)
      Log.i(TAG, "touch state: button ${down.id}")
    }
  }

  // The row a button opens, `most` across: from `before` columns to its left on to the
  // right (to the left past the safe area), below it when it sits in the screen's upper
  // half and above it otherwise.
  private fun placeRow(row: List<Button>, most: Int, from: Button, before: Int, small: Float, finger: Float, gap: Float) {
    val step = finger + gap
    val across = step * min(row.size, most) - gap
    val down = if (from.rect.centerY() < height / 2f) step else -step
    var left = from.rect.centerX() - finger / 2 - before * step
    if (left + across > safe.right) left = safe.right - across
    left = max(left, safe.left)
    for ((i, button) in row.withIndex()) {
      button.visible = true
      button.alpha = 1f
      at(button.rect, left + finger / 2 + (i % most) * step, from.rect.centerY() + down * (1 + i / most), small)
    }
  }

  // Whether a mod's button is on the screen by itself: as the layout says, and where it says
  // nothing of any mod, one or two of them and those that are held.
  private fun modOut(button: Button, with: TouchLayout, usable: List<Button>): Boolean {
    with.places[button.id]?.let { return !it.hidden }
    if (!with.autoMods && with.places.keys.any { it.startsWith(TouchLayout.MOD) }) return false
    if (usable.size <= MODS_ALONE) return true
    val held = modKeys.filter { it.hold }.map { TouchLayout.MOD + it.id }
    return button.id in held && usable.filter { it.id in held }.indexOf(button) < MODS_ALONE
  }

  // Mods' buttons, those with a key now: the ones by themselves beside "More", then "Mods",
  // each in the next place along the top that nothing else of the player's takes.
  private fun placeMods(with: TouchLayout, small: Float, finger: Float, gap: Float, row: Float, mirror: Float?) {
    val usable = modButtons.filter { it.codes.isNotEmpty() }
    val out = usable.filter { modOut(it, with, usable) }
    val taken = ArrayList<RectF>()
    if (!padHidden) taken.add(pad)
    for (button in fixedButtons + placedExtras + ownKeys) if (button !== mods && button.visible) taken.add(button.rect)
    var column = 4
    fun next(rect: RectF): Boolean {
      while (true) {
        val x = safe.left + finger * (column + 0.5f) + gap * column
        if (x + finger / 2 > safe.right) return false
        column++
        at(rect, if (mirror == null) x else mirror - x, row, finger)
        if (taken.none { RectF.intersects(it, rect) }) break
      }
      at(rect, rect.centerX(), rect.centerY(), small)
      return true
    }
    val shown = ArrayList<Button>()
    for (button in out) {
      val p = with.places[button.id]
      val placed = p != null && !p.x.isNaN() && !p.y.isNaN()
      if (placed) {
        at(button.rect, 0f, 0f, small)
      } else if (!next(button.rect)) {
        // No room along the top: one the player asked for goes to the middle, to be dragged.
        if (p == null) continue
        at(button.rect, safe.left + (0.38f + 0.07f * shown.size).coerceAtMost(0.8f) * safe.width(), safe.top + 0.45f * safe.height(), small)
      }
      p?.let { fit(button.rect, it) }
      button.visible = true
      button.alpha = p?.opacity ?: 1f
      taken.add(button.rect)
      shown.add(button)
    }
    modsOut = shown
    modsIn = usable - shown.toSet()
    if (modsIn.isEmpty()) {
      modsOpen = false
      mods.on = false
      fixedButtons = fixedButtons - mods
      return
    }
    val p = with.places["mods"]
    if (p == null || p.x.isNaN() || p.y.isNaN()) {
      if (!next(mods.rect)) at(mods.rect, more.rect.centerX(), more.rect.centerY() + finger + gap, small)
      p?.let { fit(mods.rect, it) }
    }
  }

  // The keys mods' buttons press now, from the game's settings.
  private fun readModKeys() {
    if (modButtons.isEmpty()) return
    val lines =
      try {
        options?.takeIf { it.isFile && it.length() <= 256 * 1024 }?.readLines() ?: listOf()
      } catch (e: Exception) {
        listOf()
      }
    for ((button, key) in modButtons.zip(modKeys)) button.codes = ModKey.codes(lines, key.key, key.usual)
  }

  // A layout the player changes by hand keeps every mod's button as it is now, so a mod or a
  // list that comes later moves none of them.
  private fun keepMods(of: TouchLayout) {
    if (!of.autoMods && of.places.keys.any { it.startsWith(TouchLayout.MOD) }) return
    val usable = modButtons.filter { it.codes.isNotEmpty() }
    val out = usable.filter { modOut(it, of, usable) }
    for (button in usable) if (button.id !in of.places) of.places[button.id] = TouchLayout.Place(Float.NaN, Float.NaN, 1f, button !in out)
    of.autoMods = false
  }

  /**
   * Someone else's layout made fit for this game and this player: how the view turns and the
   * buzz stay the player's; the buttons of mods this game does not have go; a key alone that
   * a mod here is pressed with becomes that mod's button; and the mods the layout does not
   * name go where the controls put them, a hidden one staying hidden.
   */
  fun received(of: TouchLayout): TouchLayout {
    readModKeys()
    val next = of.copy()
    next.sensitivity = layout.sensitivity
    next.invertY = layout.invertY
    next.vibrate = layout.vibrate
    val here = modButtons.map { it.id }
    next.places.keys.removeAll { it.startsWith(TouchLayout.MOD) && it !in here }
    for (button in modButtons) {
      if (button.id in next.places) continue
      val key = next.keys.firstOrNull { it.codes == button.codes && it.where != TouchLayout.IN_MENUS && it.mode != TouchLayout.TOGGLE }
      if (key != null) {
        next.keys.remove(key)
        val size = (key.size * MAIN / SMALL).coerceIn(TouchLayout.MIN_SIZE, TouchLayout.MAX_SIZE)
        next.places[button.id] = TouchLayout.Place(key.x, key.y, size, false, key.opacity)
      } else if (layout.places[button.id]?.hidden == true) {
        next.places[button.id] = TouchLayout.Place(Float.NaN, Float.NaN, 1f, true)
      }
    }
    next.autoMods = true
    return next
  }

  // The layout in use: the editor's draft while it is open, or one placed for its picture
  // in a window (picture()).
  private var trying: TouchLayout? = null

  private fun current() = trying ?: if (editing) draft else layout

  private fun cross() = current().scheme == TouchLayout.PAD

  // A square of `size` around (x, y).
  private fun at(rect: RectF, x: Float, y: Float, size: Float) = rect.set(x - size / 2, y - size / 2, x + size / 2, y + size / 2)

  // Where a finger takes a button: its rect, grown to 44 dp when it is smaller.
  private fun reach(button: Button): RectF {
    val r = button.rect
    val half = TOUCH * dp / 2
    button.hit.set(min(r.left, r.centerX() - half), min(r.top, r.centerY() - half), max(r.right, r.centerX() + half), max(r.bottom, r.centerY() + half))
    return button.hit
  }

  // Moves, resizes and hides the controls as the layout says; a control it does not
  // name stays where place() put it. The player's own keys go where they were put.
  private fun arrange(with: TouchLayout, unit: Float) {
    for (button in fixedButtons) {
      button.visible = true
      button.alpha = 1f
      val p = with.places[ids.getValue(button)] ?: continue
      fit(button.rect, p)
      // Pause is never hidden, whatever a file or a code says: it is the way to the menu.
      button.visible = !p.hidden || button === pause
      button.alpha = p.opacity
    }
    padHidden = false
    padAlpha = 1f
    with.places["pad"]?.let { p ->
      fit(pad, p)
      val gap = 10 * dp * p.size
      val cell = (pad.width() - 2 * gap) / 3
      sneak.set(pad.left + cell + gap, pad.top + cell + gap, pad.left + 2 * cell + gap, pad.top + 2 * cell + gap)
      padHidden = p.hidden
      padAlpha = p.opacity
    }
    // The buttons of "More" the layout put on the screen: always at a place of their own.
    val placed = ArrayList<Button>()
    for (button in extras) {
      val p = with.places[button.id]
      // A layout from a phone with a gyroscope keeps its button here unshown.
      if (p == null || p.x.isNaN() || p.y.isNaN() || (button === gyroButton && !gyro.present)) {
        button.pressed = false
        continue
      }
      at(button.rect, 0f, 0f, unit)
      fit(button.rect, p)
      button.visible = !p.hidden
      button.alpha = p.opacity
      placed.add(button)
    }
    placedExtras = placed
    if (ownKeys.size != with.keys.size) ownKeys = keysOf(with)
    for ((button, k) in ownKeys.zip(with.keys)) {
      val half = 0.5f * unit * k.size
      val x = safe.left + k.x * safe.width()
      val y = safe.top + k.y * safe.height()
      button.rect.set(x - half, y - half, x + half, y + half)
      keepSafe(button.rect)
      button.alpha = k.opacity
    }
  }

  // A control's rect at its place: its middle where the layout says (or where it was),
  // its size against the usual one, kept inside the safe area.
  private fun fit(rect: RectF, p: TouchLayout.Place) {
    val cx = if (p.x.isNaN()) rect.centerX() else safe.left + p.x * safe.width()
    val cy = if (p.y.isNaN()) rect.centerY() else safe.top + p.y * safe.height()
    val hw = rect.width() / 2 * p.size
    val hh = rect.height() / 2 * p.size
    rect.set(cx - hw, cy - hh, cx + hw, cy + hh)
    keepSafe(rect)
  }

  // Moves a control back inside the safe area: past it, it would lie on the menus' tab.
  private fun keepSafe(rect: RectF) {
    val dx = max(0f, safe.left - rect.left) - max(0f, rect.right - safe.right)
    val dy = max(0f, safe.top - rect.top) - max(0f, rect.bottom - safe.bottom)
    rect.offset(dx, dy)
  }

  // The game's GUI scale (Minecraft's Window.calculateScale), from its options.txt.
  private fun readGuiScale(): Int {
    var wanted = 0
    var unicode = false
    try {
      val file = options
      if (file != null && file.isFile && file.length() <= 256 * 1024) {
        for (line in file.readLines()) {
          if (line.startsWith("guiScale:")) wanted = line.substring(9).trim().toIntOrNull()?.coerceIn(0, 64) ?: 0
          if (line.startsWith("forceUnicodeFont:")) unicode = line.substring(17).trim() == "true"
          if (line.startsWith("mouseSensitivity:")) {
            mouseSensitivity = line.substring(17).trim().toFloatOrNull()?.takeIf { !it.isNaN() }?.coerceIn(0f, 1f) ?: 0.5f
          }
        }
      }
    } catch (e: Exception) {
      // Unreadable: the scale the game picks by itself.
    }
    val w = max(width, 1)
    val h = max(height, 1)
    var scale = 1
    while (scale != wanted && scale < w && scale < h && w / (scale + 1) >= 320 && h / (scale + 1) >= 240) scale++
    if (unicode && scale % 2 != 0) scale++
    return scale
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun onTouchEvent(event: MotionEvent): Boolean {
    if (editing) return editTouch(event)
    if (event.isFromSource(InputDevice.SOURCE_MOUSE)) return mouse(event)
    desk = false
    val index = event.actionIndex
    val id = event.getPointerId(index)
    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN ->
        owners[id] = down(event.getX(index), event.getY(index))
      MotionEvent.ACTION_MOVE ->
        for (i in 0 until event.pointerCount) {
          moved(event.getPointerId(i), event.getX(i), event.getY(i))
        }
      MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> {
        up(id, event.getX(index), event.getY(index))
        owners.remove(id)
      }
      MotionEvent.ACTION_CANCEL -> letGo()
    }
    return true
  }

  // One of the menus' keys under a finger that came down, or null when none is there.
  private fun menuKey(x: Float, y: Float): Owner? {
    if (!menuKeysShown) return null
    val owner = pressMenuKey(x, y)
    if (owner != null) tuck()
    return owner
  }

  private fun pressMenuKey(x: Float, y: Float): Owner? {
    if (reach(keyboard).contains(x, y)) {
      toggleKeyboard()
      return Owner.None
    }
    if (reach(edit).contains(x, y) && options != null) {
      post { startEditing() }
      return Owner.None
    }
    if (reach(controlsButton).contains(x, y) && options != null) {
      post { openSettings() }
      return Owner.None
    }
    if (invitable && reach(invite).contains(x, y)) {
      post { onInvite?.invoke() }
      return Owner.None
    }
    if (reach(rightClick).contains(x, y)) {
      rightClick.on = !rightClick.on
      invalidate()
      return Owner.None
    }
    if (reach(shiftClick).contains(x, y)) {
      shiftClick.on = !shiftClick.on
      send(shiftClick, shiftClick.on)
      invalidate()
      return Owner.None
    }
    if (reach(pointerKey).contains(x, y)) {
      keepPointer(pointer.with(arrow = !pointer.arrow))
      if (pointer.arrow) sayInMenus(words.pointerHint)
      return Owner.None
    }
    menuKeys.lastOrNull { reach(it).contains(x, y) }?.let { return pressOwn(it) }
    return null
  }

  private fun down(x: Float, y: Float): Owner {
    if (fpsOn && (grabbed || !folded) && fpsTouched(x, y)) return Owner.None
    if (!grabbed) {
      // On the tab itself it goes first: a small key at the edge takes a finger past its side.
      if (!folded || !tab.contains(x, y)) menuKey(x, y)?.let { return it }
      if (folded && onTab(x, y)) {
        tuck(open = !unfolded)
        return Owner.None
      }
      // A second finger: the first one lets go where it is, and the two scroll.
      if (owners.values.any { it is Owner.Pointer || it is Owner.Scroll || it is Owner.Arrow }) {
        for (entry in owners.entries) {
          val owner = entry.value
          if (owner is Owner.Pointer) {
            pointerUp(owner)
            entry.setValue(Owner.None)
          }
          if (owner is Owner.Arrow) {
            arrowUp(owner)
            entry.setValue(Owner.None)
          }
        }
        return if (owners.values.any { it is Owner.Scroll }) Owner.None else Owner.Scroll(y)
      }
      if (arrowOn()) return Owner.Arrow(x, y, SystemClock.uptimeMillis())
      pointerX = x
      pointerY = y
      val right = rightClick.on
      if (right) game.pointer(0, 1, 1, x, y) else game.pointer(0, 0, 0, x, y)
      return Owner.Pointer(right)
    }
    if (reach(more).contains(x, y) && more.visible) {
      openRow(tray = !trayOpen)
      return Owner.None
    }
    if (mods in fixedButtons && mods.visible && reach(mods).contains(x, y)) {
      openRow(ofMods = !modsOpen)
      return Owner.None
    }
    for (button in playButtons) {
      if (!button.visible || !reach(button).contains(x, y)) continue
      if (button.codes.isNotEmpty()) return pressOwn(button)
      if (button.kind == GYRO) {
        button.pressed = true
        gyroDownAt = SystemClock.uptimeMillis()
        invalidate()
        return Owner.Press(button)
      }
      if (button.kind == TOGGLE) {
        button.on = !button.on
        send(button, button.on)
        invalidate()
        return Owner.None
      }
      button.pressed = true
      if (button.kind == MOUSE) {
        click(button.key, true)
        if (button === attack) buzz()
        invalidate()
        return Owner.Press(button)
      }
      send(button, true)
      if (button.kind == TAP) send(button, false)
      if (button === chat) post { showKeyboard() }
      invalidate()
      return Owner.Press(button)
    }
    if (!padHidden && cross() && sneak.contains(x, y)) {
      if (current().sneakHold) {
        sneakTo(true)
        return Owner.SneakHeld
      }
      sneakTo(!sneaking)
      return Owner.None
    }
    if (!padHidden && pad.contains(x, y)) {
      if (cross()) steer(x, y) else stickTo(x, y)
      return Owner.Pad
    }
    if (hotbar.contains(x, y)) {
      select(x)
      return Owner.Hotbar
    }
    if (owners.values.any { it is Owner.Look }) return Owner.None
    lookX = x
    lookY = y
    game.pointer(0, 0, 0, lookX, lookY)
    return Owner.Look(x, y, SystemClock.uptimeMillis())
  }

  private fun moved(id: Int, x: Float, y: Float) {
    when (val owner = owners[id]) {
      is Owner.Pointer -> {
        pointerX = x
        pointerY = y
        game.pointer(2, if (owner.right) 1 else 0, if (owner.right) 1 else 0, x, y)
      }
      is Owner.Arrow -> {
        val now = SystemClock.uptimeMillis()
        val dx = x - owner.lastX
        val dy = y - owner.lastY
        val gain = PointerMath.gain(dx / dp, dy / dp, now - owner.lastTime, pointer.speed)
        val (nx, ny) = PointerMath.moved(arrowX, arrowY, dx, dy, gain, width.toFloat(), height.toFloat())
        owner.lastX = x
        owner.lastY = y
        owner.lastTime = now
        if (nx != arrowX || ny != arrowY) {
          arrowX = nx
          arrowY = ny
          game.pointer(2, 1, owner.button, arrowX, arrowY)
          invalidate()
        }
      }
      is Owner.Scroll -> {
        val step = 24 * dp
        while (y - owner.y >= step) {
          game.scroll(0f, 1f)
          owner.y += step
        }
        while (owner.y - y >= step) {
          game.scroll(0f, -1f)
          owner.y -= step
        }
      }
      Owner.Pad -> if (cross()) steer(x, y) else stickTo(x, y)
      Owner.Hotbar -> select(x)
      is Owner.Look -> {
        if (!owner.moved && hypot(x - owner.x, y - owner.y) > SLOP * dp) owner.moved = true
        // The game turns by the way the cursor goes, so the cursor goes the finger's way
        // times the sensitivity, up and down turned over when the player asked.
        val now = current()
        lookX += (x - owner.lastX) * now.sensitivity
        lookY += (y - owner.lastY) * now.sensitivity * (if (now.invertY) -1f else 1f)
        owner.lastX = x
        owner.lastY = y
        game.pointer(2, 0, 0, lookX, lookY)
      }
      else -> {}
    }
  }

  private fun up(id: Int, x: Float, y: Float) {
    when (val owner = owners[id]) {
      is Owner.Arrow -> {
        snapArrow(if (owner.holding) owner.button else 0, owner.holding)
        if (owner.holding) {
          arrowUp(owner)
        } else if (PointerMath.tap(SystemClock.uptimeMillis() - owner.time, (x - owner.x) / dp, (y - owner.y) / dp)) {
          // A tap clicks where the arrow points, with the right button while that is on.
          val button = if (rightClick.on) 1 else 0
          game.pointer(0, 1, button, arrowX, arrowY)
          game.pointer(1, 1, button, arrowX, arrowY)
        }
      }
      is Owner.Pointer -> {
        pointerX = x
        pointerY = y
        pointerUp(owner)
      }
      Owner.Pad -> if (cross()) steer(pad.centerX(), pad.centerY()) else stickBack()
      Owner.SneakHeld -> sneakTo(false)
      Owner.Hotbar -> slot = -1
      is Owner.Press -> {
        // Another finger on the same button keeps it down.
        if (owners.any { (other, o) -> other != id && o is Owner.Press && o.button === owner.button }) return
        if (owner.button.kind == HOLD) send(owner.button, false)
        if (owner.button.kind == MOUSE && !heldBesides(owner.button, pressedBy(owner.button).first())) click(owner.button.key, false)
        // A tap turns the gyroscope on or off; a longer hold was only a pause.
        if (owner.button.kind == GYRO && SystemClock.uptimeMillis() - gyroDownAt < GYRO_TAP_MS) toggleGyro()
        owner.button.pressed = false
        invalidate()
      }
      is Owner.Look -> {
        game.pointer(1, 0, 0, lookX, lookY)
        if (owner.hitting) {
          // The attack button may be held by another finger.
          owner.hitting = false
          if (!heldBesides(null, TouchLayout.MOUSE_LEFT)) click(0, false)
        } else if (!owner.moved && current().scheme != TouchLayout.CROSSHAIR) {
          // A tap uses: places a block, opens a door, eats. With a living thing under the
          // crosshair (the skins mod says so, stage 4) it hits at once.
          val button = if ("mob" in state) 0 else 1
          click(button, true)
          if (!heldBesides(null, TouchLayout.MOUSE.elementAt(button))) click(button, false)
          if (button == 0) buzz()
        }
      }
      else -> {}
    }
  }

  // A finger held still on the world hits: breaks a block, attacks; it may then look
  // around while it keeps hitting.
  // With the crosshair the world only looks: the buttons attack and use.
  private fun holdCheck() {
    if (!grabbed) {
      val now = SystemClock.uptimeMillis()
      for (owner in owners.values) {
        if (owner is Owner.Arrow && !owner.holding &&
          PointerMath.hold(now - owner.time, (owner.lastX - owner.x) / dp, (owner.lastY - owner.y) / dp)
        ) {
          // Held still: the button goes down where the arrow is, and the arrow drags.
          owner.holding = true
          owner.button = if (rightClick.on) 1 else 0
          game.pointer(0, 1, owner.button, arrowX, arrowY)
          performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        }
      }
      return
    }
    val layout = current()
    if (layout.scheme == TouchLayout.CROSSHAIR) return
    val now = SystemClock.uptimeMillis()
    for (owner in owners.values) {
      if (owner is Owner.Look && !owner.moved && !owner.hitting && now - owner.time >= layout.holdMs) {
        owner.hitting = true
        click(0, true)
        buzz()
      }
    }
  }

  // The gyroscope's turn since the last frame, while the player is in the world and
  // the mode's condition holds: always, while a finger is on the screen, or while aiming
  // (attack or use held with the crosshair, a finger on the world with the tap schemes).
  private fun gyroFrame() {
    val now = gyro.current()
    val aiming =
      if (current().scheme == TouchLayout.CROSSHAIR) attack.pressed || use.pressed else owners.values.any { it is Owner.Look }
    val active =
      now.on && grabbed && !editing && !desk && hasWindowFocus() && !gyroButton.pressed &&
        when (now.mode) {
          GyroSettings.TOUCHING -> owners.isNotEmpty()
          GyroSettings.AIMING -> aiming
          else -> true
        }
    val idle =
      when {
        active -> ""
        !now.on -> "off"
        !grabbed -> "menu"
        editing -> "editing"
        desk -> "desk"
        !hasWindowFocus() -> "unfocused"
        gyroButton.pressed -> "held"
        else -> "mode"
      }
    gyro.follow(active, display?.rotation ?: 1, idle)
    if (!active) return
    val way = gyro.take(GyroMath.degreesPerPixel(mouseSensitivity))
    if (way[0] == 0f && way[1] == 0f) return
    if (owners.values.any { it is Owner.Look }) {
      // A finger looks: the gyroscope adds to its way, through the same cursor.
      lookX += way[0]
      lookY += way[1]
      game.pointer(2, 0, 0, lookX, lookY)
    } else {
      // No finger looks: a finger's move with no finger down only sets where the next way
      // is counted from (the GLFW and SDL stand-ins), then the mouse moves by the way.
      val x = width / 2f
      val y = height / 2f
      game.pointer(2, 0, 0, x, y)
      game.pointer(2, 1, 0, x + way[0], y + way[1])
    }
  }

  private fun toggleGyro() {
    if (!gyro.present) return
    val on = !gyro.settings.on
    gyro.save(gyro.settings.with(on = on))
    Log.i(TAG, "touch controls: gyroscope ${if (on) "on" else "off"}")
  }

  // A short buzz as a hit starts, when the player keeps it on.
  private fun buzz() {
    if (current().vibrate) performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
  }

  private fun sneakTo(on: Boolean) {
    if (on == sneaking) return
    sneaking = on
    if (on || !heldBesides(null, KeyEvent.KEYCODE_SHIFT_LEFT)) key(KeyEvent.KEYCODE_SHIFT_LEFT, on)
    invalidate()
  }

  // The pad's keys from where the finger is: eight ways, nothing near the middle.
  private fun steer(x: Float, y: Float) {
    val unit = pad.width() / 3
    val dx = (x - pad.centerX()) / unit
    val dy = (y - pad.centerY()) / unit
    var keys = 0
    if (hypot(dx, dy) >= 0.5f) {
      val sector = ((atan2(dy, dx) / (PI / 4)).roundToInt() + 8) % 8
      keys = SECTORS[sector]
    }
    padTo(keys)
  }

  // The joystick: its knob follows the finger as far as the base lets it; the way it
  // leans gives the keys (the game has no slow walk, so eight ways as with the cross),
  // and a finger past the base's top edge sprints ("easy sprint") while it stays there.
  private val knob = PointF()
  private var edgeSprint = false

  private fun stickReach() = (pad.width() - KNOB * dp * (pad.width() / (STICK * dp))) / 2

  private fun stickTo(x: Float, y: Float) {
    val reach = stickReach()
    var dx = x - pad.centerX()
    var dy = y - pad.centerY()
    val length = hypot(dx, dy)
    var keys = 0
    if (length >= STICK_DEAD * reach) {
      val sector = ((atan2(dy, dx) / (PI / 4)).roundToInt() + 8) % 8
      keys = SECTORS[sector]
    }
    if (length > reach) {
      dx *= reach / length
      dy *= reach / length
    }
    knob.set(dx, dy)
    padTo(keys)
    sprintAtEdge(keys and PAD_UP != 0 && y <= pad.top)
    invalidate()
  }

  private fun stickBack() {
    knob.set(0f, 0f)
    padTo(0)
    sprintAtEdge(false)
    invalidate()
  }

  private fun sprintAtEdge(on: Boolean) {
    if (on == edgeSprint) return
    edgeSprint = on
    // The sprint switch, or a button of the player's own, holds Ctrl already: the edge
    // leaves it be.
    if (!sprint.on && (on || !heldBesides(null, sprint.key))) key(sprint.key, on)
  }

  private fun padTo(keys: Int) {
    if (keys == padKeys) return
    val before = padKeys
    padKeys = keys
    for ((bit, code) in PAD_KEYS) {
      val was = before and bit != 0
      val now = keys and bit != 0
      if (was != now && (now || !heldBesides(null, code))) key(code, now)
    }
    invalidate()
  }

  private fun select(x: Float) {
    val width = hotbar.width() / 182
    if (width <= 0) return
    val chosen = floor((x - hotbar.left - width) / (20 * width)).toInt().coerceIn(0, 8)
    if (chosen == slot) return
    slot = chosen
    key(KeyEvent.KEYCODE_1 + chosen, true)
    key(KeyEvent.KEYCODE_1 + chosen, false)
  }

  private fun key(code: Int, down: Boolean) = game.key(code, if (down) 0 else 1, 0)

  // Where the menus' finger is, so it lets go of its button there.
  private var pointerX = 0f
  private var pointerY = 0f

  private fun pointerUp(owner: Owner.Pointer) =
    if (owner.right) game.pointer(1, 1, 1, pointerX, pointerY) else game.pointer(1, 0, 0, pointerX, pointerY)

  // The arrow is drawn and moved by the fingers in the menus: not while a mouse of
  // its own is in use, nor in the editor.
  private fun arrowOn() = pointer.arrow && !grabbed && !desk && !editing

  // A finger that dragged with the arrow lets go there.
  // Moves the arrow to the middle of the slot it is in, with the button `button` down or not.
  private fun snapArrow(button: Int, down: Boolean) {
    if (!pointer.snap) return
    val (x, y) = PointerSnap.snapped(slots, arrowX, arrowY, width.toFloat(), height.toFloat()) ?: return
    if (x == arrowX && y == arrowY) return
    arrowX = x
    arrowY = y
    game.pointer(2, if (down) 1 else 0, button, arrowX, arrowY)
    invalidate()
  }

  private fun arrowUp(owner: Owner.Arrow) {
    if (!owner.holding) return
    owner.holding = false
    game.pointer(1, 1, owner.button, arrowX, arrowY)
  }

  private fun keepPointer(next: PointerSettings) {
    val edit = pointerPrefs.edit()
    edit.putBoolean("pointerArrow", next.arrow)
    edit.putInt("pointerSize", next.size)
    edit.putInt("pointerSpeed", next.speed)
    edit.putBoolean("pointerSnap", next.snap)
    edit.apply()
    pointer = next
    pointerKey.on = next.arrow
    // The arrow starts where the game's cursor was put last: the middle of the screen.
    if (next.arrow && arrowX == 0f && arrowY == 0f) {
      arrowX = width / 2f
      arrowY = height / 2f
    }
    Log.i(TAG, "touch menu: pointer ${if (next.arrow) "on" else "off"}, size ${next.size}, speed ${next.speed}")
    invalidate()
  }

  private fun sayInMenus(word: String) {
    menuSaid = word
    menuSaidUntil = SystemClock.uptimeMillis() + 4000
    postInvalidateDelayed(4100)
  }

  // What the menus say at the top middle, in the editor's hint look.
  private fun drawMenuSaid(canvas: Canvas) {
    val line = menuSaid ?: return
    if (SystemClock.uptimeMillis() >= menuSaidUntil) return
    keyText.textSize = 13 * dp
    keyText.textAlign = Paint.Align.CENTER
    val w = min(keyText.measureText(line) + 24 * dp, safe.width())
    val box = RectF(width / 2f - w / 2, safe.top, width / 2f + w / 2, safe.top + 30 * dp)
    fill.color = LABEL
    canvas.drawRect(box, fill)
    edge.color = BORDER
    canvas.drawRect(box, edge)
    keyText.color = TEXT
    wordsAt(canvas, line, box.centerX(), box.centerY(), keyText)
  }

  // Opens the row of "More" or of "Mods", one at a time, or closes both.
  private fun openRow(tray: Boolean = false, ofMods: Boolean = false) {
    if (trayOpen && !tray) letGoRow(this.tray)
    if (modsOpen && !ofMods) letGoRow(modsIn)
    trayOpen = tray
    more.on = tray
    modsOpen = ofMods
    mods.on = ofMods
    place()
    saidMods()
    invalidate()
  }

  // Where mods' buttons are, for the phone lab.
  private fun saidMods() {
    if (modsOut.isEmpty() && modsIn.isEmpty()) return
    fun said(what: String, r: RectF) = Log.i(TAG, "touch mods: $what ${r.centerX().roundToInt()} ${r.centerY().roundToInt()}")
    for (button in modsOut) said(button.id.removePrefix(TouchLayout.MOD), button.rect)
    if (modsIn.isNotEmpty()) said(if (modsOpen) "row open" else "row", mods.rect)
    if (modsOpen) for (button in modsIn) said(button.id.removePrefix(TouchLayout.MOD), button.rect)
  }

  // A row closes: whatever of it is held lets go.
  private fun letGoRow(row: List<Button>) {
    for (entry in owners.entries) {
      val owner = entry.value
      if (owner is Owner.Press && owner.button in row) {
        owner.button.pressed = false
        if (owner.button.kind == HOLD) send(owner.button, false)
        if (owner.button.kind == MOUSE && !heldBesides(owner.button, pressedBy(owner.button).first())) click(owner.button.key, false)
        entry.setValue(Owner.None)
      }
    }
    for (button in row) button.pressed = false
  }

  // A mouse button where the looking finger is, so the cursor does not jump.
  private fun click(button: Int, down: Boolean) = game.pointer(if (down) 0 else 1, 1, button, lookX, lookY)

  // Lets go of everything the controls hold, when the game takes or gives back the cursor
  // and when the system takes the touch away.
  private fun letGo() {
    for ((_, owner) in owners) {
      when (owner) {
        is Owner.Pointer -> pointerUp(owner)
        is Owner.Arrow -> arrowUp(owner)
        is Owner.Look -> {
          game.pointer(1, 0, 0, lookX, lookY)
          if (owner.hitting) click(0, false)
          owner.hitting = false
        }
        is Owner.Press -> {
          // Not pressed any more, so another button that holds the same key lets go of it.
          owner.button.pressed = false
          if (owner.button.kind == HOLD) send(owner.button, false)
          if (owner.button.kind == MOUSE) click(owner.button.key, false)
        }
        else -> {}
      }
    }
    owners.clear()
    trayOpen = false
    modsOpen = false
    if (edgeSprint && !sprint.on) key(sprint.key, false)
    edgeSprint = false
    knob.set(0f, 0f)
    for (button in allButtons + tray + extras + modButtons + ownKeys + down) {
      button.pressed = false
      if (button.on && button.kind == TOGGLE) send(button, false)
      button.on = false
    }
    // The menus' switches are off again each time: Shift held into the world would sneak.
    if (shiftClick.on) key(shiftClick.key, false)
    shiftClick.on = false
    rightClick.on = false
    if (padKeys != 0) {
      for ((bit, code) in PAD_KEYS) if (padKeys and bit != 0) key(code, false)
      padKeys = 0
    }
    if (sneaking) {
      key(KeyEvent.KEYCODE_SHIFT_LEFT, false)
      sneaking = false
    }
    slot = -1
    invalidate()
  }

  // ----- the editor -----

  fun editingNow() = editing

  /** Back in the editor: closed at once when nothing changed, else asked about. */
  fun leaveEditing() {
    if (!editing) return
    endSlide()
    if (sameControls(draft, layout)) {
      stopEditing(false)
      return
    }
    val window = GameWindow(context, words.leave)
    window.narrow = true
    val drop = GameButton(context, words.leaveDrop, null)
    drop.setOnClickListener {
      window.dismiss()
      stopEditing(false)
    }
    val keep = GameButton(context, words.leaveKeep, "check", ok = true)
    keep.setOnClickListener {
      window.dismiss()
      stopEditing(true)
    }
    window.footEnd.addView(drop)
    window.footEnd.addView(keep)
    saidWhere(keep, "keepLayout")
    window.show()
  }

  private fun startEditing() {
    if (editing || grabbed) return
    hideKeyboard()
    letGo()
    readModKeys()
    draft = layout.copy()
    ownKeys = keysOf(draft)
    chosen = null
    held = null
    undos.clear()
    editing = true
    place()
    saidEditing()
    invalidate()
  }

  // Told the layout in use as two words, its scheme and which ready one it is (`own` once
  // changed), when the game screen takes it and after it is kept (stage 5).
  var onLayout: ((String) -> Unit)? = null

  // Ends the editor: what was moved is kept (and written) or dropped.
  private fun stopEditing(keep: Boolean) {
    if (!editing) return
    endSlide()
    editing = false
    if (keep && draft.json() != layout.json()) keepMods(draft)
    if (keep && !keepLayout(draft, editingNow = true)) {
      // Not written: the editor stays open with the player's changes and their undos;
      // "Done" can be pressed again.
      editing = true
      invalidate()
      return
    }
    if (!keep) Log.i(TAG, "touch controls: editor closed, nothing kept")
    ownKeys = keysOf(layout)
    chosen = null
    held = null
    dragId = -1
    dragging = false
    blocking = listOf()
    undos.clear()
    place()
    saidMenuKeys()
    invalidate()
    onEditorClosed?.invoke(keep)
  }

  // How many controls a layout moves or changes: a mod's button that only stays where it was
  // (`keepMods`) is none.
  private fun moved(of: TouchLayout) = of.places.count { (id, p) -> !id.startsWith(TouchLayout.MOD) || !p.x.isNaN() }

  // Keeps a layout as this installation's and writes it: the editor's «Done», the
  // settings' and the layouts' windows.
  // False when it could not be written: the layout in use stays as it was, and the
  // player is told.
  private fun keepLayout(next: TouchLayout, editingNow: Boolean = false): Boolean {
    val dir = options?.parentFile
    try {
      if (dir != null) TouchLayout.save(dir, next)
    } catch (e: Exception) {
      Log.w(TAG, "touch controls: the layout was not written")
      if (editingNow) {
        tell(words.notKept, bad = true)
        return false
      }
      android.widget.Toast.makeText(context, words.gamepadNotKept, android.widget.Toast.LENGTH_LONG).show()
      return false
    }
    layout = next
    Log.i(TAG, "touch controls: layout kept, ${moved(layout)} moved, ${layout.keys.size} keys")
    onLayout?.invoke(usedWord())
    if (!editing) {
      ownKeys = keysOf(layout)
      place()
      invalidate()
    }
    return true
  }

  // The control under a finger in the editor: the player's keys first, then the buttons
  // and the pad.
  private fun controlAt(x: Float, y: Float): Pair<String, RectF>? {
    for (button in ownKeys.reversed()) if (button.rect.contains(x, y)) return button.id to button.rect
    for (button in modsOut + placedExtras) if (reach(button).contains(x, y)) return button.id to button.rect
    for (button in fixedButtons) if (reach(button).contains(x, y)) return ids.getValue(button) to button.rect
    if (pad.contains(x, y)) return "pad" to pad
    return null
  }

  private fun rectOf(id: String): RectF? =
    when {
      id == "pad" -> pad
      id.startsWith("key:") -> ownKeys.firstOrNull { it.id == id }?.rect
      id in TouchLayout.EXTRAS -> placedExtras.firstOrNull { it.id == id }?.rect
      id.startsWith(TouchLayout.MOD) -> modsOut.firstOrNull { it.id == id }?.rect
      else -> fixedButtons.firstOrNull { ids[it] == id }?.rect
    }

  // The controls a player sees, but `except`.
  private fun shownRects(except: String?): List<RectF> {
    val list = ArrayList<RectF>()
    if (!padHidden && except != "pad") list.add(pad)
    for (button in fixedButtons + placedExtras + modsOut + ownKeys) {
      if (button.visible && idOf(button) != except) list.add(button.rect)
    }
    return list
  }

  private fun editTouch(event: MotionEvent): Boolean {
    val index = event.actionIndex
    val id = event.getPointerId(index)
    val x = event.getX(index)
    val y = event.getY(index)
    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN -> {
        if (sliding != null) return true
        // A tall card may lie over the bar: then the finger is the card's.
        val onCard = chosen != null && card.contains(x, y)
        barKeys.firstOrNull { !onCard && it.rect.contains(x, y) }?.let { key ->
          if (key.on) key.action()
          place()
          if (editing) saidEditing()
          invalidate()
          return true
        }
        if (onCard) {
          cardHits.firstOrNull { it.rect.contains(x, y) }?.let { hit ->
            // Only a real change goes into undo and makes the layout the player's own: «+»
            // at the largest size or the tile already chosen changes nothing.
            val before = draft.copy()
            hit.action()
            if (draft.json() != before.json()) remember(before)
            place()
          }
          invalidate()
          return true
        }
        val hit = controlAt(x, y)
        held = hit?.first
        dragging = false
        if (hit != null) {
          dragId = id
          dragFromX = x
          dragFromY = y
          dragDx = hit.second.centerX() - x
          dragDy = hit.second.centerY() - y
          from.set(hit.second)
        } else {
          chosen = null
        }
        invalidate()
      }
      MotionEvent.ACTION_MOVE -> {
        val i = event.findPointerIndex(dragId)
        val which = held
        if (i >= 0 && which != null && safe.width() > 0 && safe.height() > 0) {
          val fx = event.getX(i)
          val fy = event.getY(i)
          if (!dragging && hypot(fx - dragFromX, fy - dragFromY) > SLOP * dp) {
            dragging = true
            chosen = null
            remember()
          }
          if (dragging) {
            dragTo(which, fx + dragDx, fy + dragDy)
            invalidate()
          }
        }
      }
      MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP, MotionEvent.ACTION_CANCEL -> {
        if (id == dragId || event.actionMasked == MotionEvent.ACTION_CANCEL) {
          val which = held
          val cancelled = event.actionMasked == MotionEvent.ACTION_CANCEL
          // The finger's last place comes with its lift too: while the game keeps the
          // phone busy (zink), the last moves can be missing, and the control stopped
          // short of where the finger left it (the lab's swipe, 2026-11-18).
          if (!cancelled && which != null && id == dragId && safe.width() > 0 && safe.height() > 0) {
            if (!dragging && hypot(x - dragFromX, y - dragFromY) > SLOP * dp) {
              dragging = true
              chosen = null
              remember()
            }
            if (dragging) dragTo(which, x + dragDx, y + dragDy)
          }
          when {
            which == null -> {}
            dragging && blocking.isNotEmpty() && !cancelled -> slideBack(which)
            dragging && blocking.isNotEmpty() -> undos.removeLastOrNull()?.let { swapDraft(it) }
            !dragging && !cancelled -> chosen = if (chosen == which) null else which
          }
          dragId = -1
          dragging = false
          held = null
          blocking = listOf()
          guideX = Float.NaN
          guideY = Float.NaN
          place()
        }
        if (editing) saidEditing()
        invalidate()
      }
    }
    return true
  }

  // The dragged control's middle at (x, y): it lines up with another control's middle
  // when it comes within SNAP dp of it (a green line shows which), it stays in the safe
  // area, and what it would cover is found.
  private fun dragTo(which: String, x: Float, y: Float) {
    var cx = x
    var cy = y
    var bestX = SNAP * dp
    var bestY = SNAP * dp
    guideX = Float.NaN
    guideY = Float.NaN
    for (r in shownRects(which)) {
      val dx = abs(r.centerX() - x)
      if (dx < bestX) {
        bestX = dx
        cx = r.centerX()
        guideX = cx
      }
      val dy = abs(r.centerY() - y)
      if (dy < bestY) {
        bestY = dy
        cy = r.centerY()
        guideY = cy
      }
    }
    moveTo(which, ((cx - safe.left) / safe.width()).coerceIn(0f, 1f), ((cy - safe.top) / safe.height()).coerceIn(0f, 1f))
    place()
    blocking = coveredBy(which)
  }

  // What a control would cover where it is now: the hotbar, the crosshair (with the
  // crosshair's scheme) and the other controls shown, each a little more than touching.
  private fun coveredBy(which: String): List<RectF> {
    val r = rectOf(which) ?: return listOf()
    val inset = 2 * dp
    fun overlap(a: RectF, b: RectF) =
      a.left + inset < b.right && b.left + inset < a.right && a.top + inset < b.bottom && b.top + inset < a.bottom
    val found = ArrayList<RectF>()
    if (overlap(r, hotbar)) found.add(RectF(hotbar))
    if (current().scheme == TouchLayout.CROSSHAIR) {
      val middle = RectF()
      at(middle, width / 2f, height / 2f, CROSS_CLEAR * dp)
      if (overlap(r, middle)) found.add(middle)
    }
    for (other in shownRects(which)) if (overlap(r, other)) found.add(RectF(other))
    return found
  }

  // Let go where it covers something: it slides back to where the finger took it, and the
  // draft is again exactly as it was.
  private fun slideBack(which: String) {
    val r = rectOf(which) ?: return
    val x0 = r.centerX()
    val y0 = r.centerY()
    val x1 = from.centerX()
    val y1 = from.centerY()
    tell(words.blocked)
    val animator = ValueAnimator.ofFloat(0f, 1f).setDuration(SLIDE_MS)
    sliding = animator
    animator.addUpdateListener { a ->
      if (sliding !== a || safe.width() <= 0 || safe.height() <= 0) return@addUpdateListener
      val t = a.animatedValue as Float
      moveTo(
        which,
        ((x0 + (x1 - x0) * t - safe.left) / safe.width()).coerceIn(0f, 1f),
        ((y0 + (y1 - y0) * t - safe.top) / safe.height()).coerceIn(0f, 1f),
      )
      place()
      invalidate()
    }
    animator.addListener(
      object : AnimatorListenerAdapter() {
        override fun onAnimationEnd(animation: Animator) {
          if (sliding !== animation) return
          sliding = null
          undos.removeLastOrNull()?.let { swapDraft(it) }
          place()
          saidEditing()
          invalidate()
        }
      },
    )
    animator.start()
    Log.i(TAG, "touch controls: editing, slid back")
  }

  // Left while a control slides back: it is back at once, never kept over another one.
  private fun endSlide() {
    val slide = sliding ?: return
    sliding = null
    slide.cancel()
    undos.removeLastOrNull()?.let { swapDraft(it) }
    place()
  }

  // Where «Done» and «Add» are now, numbers only, for the phone lab (play.mjs).
  private fun saidEditing() {
    placeBar()
    barKeys.getOrNull(2)?.rect?.let { Log.i(TAG, "touch chips: add ${it.centerX().roundToInt()} ${it.centerY().roundToInt()}") }
    val done = barKeys.lastOrNull()?.rect ?: return
    Log.i(TAG, "touch controls: editing, done ${done.centerX().roundToInt()} ${done.centerY().roundToInt()}")
  }

  // Where the card's "+" and "In menus" are, once it is drawn, for the phone lab.
  private fun saidCard() {
    postDelayed(
      {
        if (!cardAdd.isEmpty) Log.i(TAG, "touch chips: more ${cardAdd.centerX().roundToInt()} ${cardAdd.centerY().roundToInt()}")
        val menus = cardWheres[TouchLayout.IN_MENUS]
        if (!menus.isEmpty) Log.i(TAG, "touch chips: menus ${menus.centerX().roundToInt()} ${menus.centerY().roundToInt()}")
      },
      300,
    )
  }

  private fun placeOf(id: String): TouchLayout.Place {
    if (id.startsWith(TouchLayout.MOD)) keepMods(draft)
    return draft.places.getOrPut(id) { TouchLayout.Place(Float.NaN, Float.NaN, 1f, false) }
  }

  private fun keyOf(id: String): TouchLayout.Key? =
    id.removePrefix("key:").toIntOrNull()?.let { draft.keys.getOrNull(it) }

  private fun moveTo(id: String, x: Float, y: Float) {
    keyOf(id)?.let {
      it.x = x
      it.y = y
      return
    }
    val p = placeOf(id)
    p.x = x
    p.y = y
  }

  private fun resize(by: Float) {
    val id = chosen ?: return
    val next = (sizeOf(id) + by).coerceIn(TouchLayout.MIN_SIZE, TouchLayout.MAX_SIZE)
    if (abs(next - sizeOf(id)) < 0.001f) return
    keyOf(id)?.let {
      it.size = next
      return
    }
    if (!id.startsWith("key:")) {
      val p = placeOf(id)
      // The size goes against the usual place, so the middle stays where it is.
      if (p.x.isNaN() || p.y.isNaN()) rectOf(id)?.let { r -> keepMiddle(p, r) }
      p.size = next
    }
  }

  private fun keepMiddle(p: TouchLayout.Place, r: RectF) {
    if (safe.width() <= 0 || safe.height() <= 0) return
    p.x = ((r.centerX() - safe.left) / safe.width()).coerceIn(0f, 1f)
    p.y = ((r.centerY() - safe.top) / safe.height()).coerceIn(0f, 1f)
  }

  private fun sizeOf(id: String): Float = keyOf(id)?.size ?: draft.places[id]?.size ?: 1f

  private fun seenOf(id: String): Float = keyOf(id)?.opacity ?: draft.places[id]?.opacity ?: 1f

  // How well the chosen control is seen, by itself (format 2); all of them together are in
  // the settings.
  private fun setSeen(opacity: Float) {
    val id = chosen ?: return
    val o = opacity.coerceIn(TouchLayout.MIN_OPACITY, 1f)
    keyOf(id)?.let {
      it.opacity = o
      return
    }
    if (id.startsWith("key:")) return
    placeOf(id).opacity = o
  }

  // Takes the chosen control off the screen, or puts a hidden one back; a key of the
  // player's own and a button of "More" go away (the library brings them back).
  private fun hideOrShow() {
    val id = chosen ?: return
    keyOf(id)?.let {
      draft.keys.remove(it)
      ownKeys = keysOf(draft)
      chosen = null
      return
    }
    if (id in TouchLayout.EXTRAS) {
      draft.places.remove(id)
      chosen = null
      return
    }
    // Pause stays: it is the way to the game's menu and to this editor.
    if (id == "pause") return
    val p = placeOf(id)
    p.hidden = !p.hidden
    if (p.hidden) chosen = null
  }

  // Whether two layouts put the same controls in the same places, whatever they are named.
  private fun sameControls(a: TouchLayout, b: TouchLayout): Boolean =
    a.copy().also { it.preset = -1 }.json() == b.copy().also { it.preset = -1 }.json()

  // Keeps the draft as it is now (or as it was, `before` a change) for undo.
  private fun remember(before: TouchLayout = draft.copy()) {
    undos.addLast(before)
    while (undos.size > UNDOS) undos.removeFirst()
    // A change makes the layout the player's own; a ready one chosen next names itself.
    draft.preset = -1
  }

  private fun undo() {
    val back = undos.removeLastOrNull() ?: return
    swapDraft(back)
  }

  private fun swapDraft(to: TouchLayout) {
    draft = to
    ownKeys = keysOf(draft)
    chosen = null
  }

  // "Reset": every control back where the controls put it, the player's keys gone; how
  // the player plays (the scheme and the settings) stays.
  private fun resetDraft() {
    val fresh = draft.copy()
    fresh.places.clear()
    fresh.keys.clear()
    fresh.preset = -1
    swapDraft(fresh)
  }

  // Whether a control is on the screen in the draft, and putting it on or taking it off,
  // for the library.
  private fun onScreen(id: String): Boolean =
    if (offTillPut(id)) {
      draft.places[id]?.hidden == false
    } else if (id in TouchLayout.EXTRAS) {
      draft.places[id]?.let { !it.hidden && !it.x.isNaN() && !it.y.isNaN() } ?: false
    } else if (id.startsWith(TouchLayout.MOD)) {
      modsOut.any { it.id == id }
    } else {
      draft.places[id]?.hidden != true
    }

  private fun toggleOnScreen(id: String) {
    if (id in TouchLayout.EXTRAS) {
      if (onScreen(id)) {
        draft.places.remove(id)
        if (chosen == id) chosen = null
      } else {
        // A little apart from the ones already put there, to be dragged.
        val n = TouchLayout.EXTRAS.count { it != id && onScreen(it) }
        draft.places[id] = TouchLayout.Place((0.38f + 0.07f * n).coerceAtMost(0.8f), 0.45f, 1f, false)
      }
      return
    }
    if (id == "pause") return
    val was = onScreen(id)
    placeOf(id).hidden = was
    if (was && chosen == id) chosen = null
  }

  // Attack and use, in a scheme with taps: off the screen until the library puts them there.
  private fun offTillPut(id: String): Boolean = (id == "attack" || id == "use") && draft.scheme != TouchLayout.CROSSHAIR

  private fun faceOf(id: String, size: Float): KeyFace {
    val mod = modButtons.firstOrNull { it.id == id } ?: return KeyFace(context, iconOf(id), size)
    return KeyFace(context, null, size, mod.label.take(2), mod.picture)
  }

  private fun iconOf(id: String): String? =
    when (id) {
      "mods" -> "catalog"
      "pad" -> if (cross()) "dpad-up" else "pad"
      "hideHud" -> "hide-hud"
      else -> id
    }

  // The library of buttons ("Add"): every control of the scheme but pause and every
  // button of "More", green while on the screen; a tap puts it on or takes it off. Then a
  // key of the player's own.
  private fun openLibrary() {
    if (!editing) return
    // A button put on and taken off again changes nothing: then the steps it added to undo
    // go, and a ready layout stays one.
    val opened = draft.copy()
    val steps = undos.size
    val window = GameWindow(context, words.library)
    val note = window.caption(words.libraryHint)
    val tiles = ArrayList<View>()
    // Every control a scheme may have, attack and use too (they go beside the taps).
    val offered = allButtons.filter { it !== pause && (it !== mods || modsIn.isNotEmpty()) && (it !== sneakButton || draft.scheme != TouchLayout.PAD) }
    val list = listOf("pad") + offered.map { ids.getValue(it) } +
      extras.filter { it !== gyroButton || gyro.present }.map { it.id } +
      modButtons.filter { it.codes.isNotEmpty() }.map { it.id }
    // A phone held across has about 360 dp of height: smaller faces keep the rows and the
    // foot in sight. A third row (with the gyroscope's tile) takes them on any phone held
    // across: the lab's 423 dp one cut the last row's names.
    val rows = (list.size + 1 + 7) / 8
    val face = if (resources.displayMetrics.heightPixels / dp < 420f + (rows - 2).coerceAtLeast(0) * 100f) 36f else 48f
    for (id in list) {
      val tile = GameChoice(context, faceOf(id, face), name(id))
      oneLine(tile.label)
      tile.chosen = onScreen(id)
      tile.setOnClickListener {
        if (!editing) return@setOnClickListener
        remember()
        toggleOnScreen(id)
        tile.chosen = onScreen(id)
        if (id == "gyro" && tile.chosen) note.text = words.gyroHelp
        place()
        invalidate()
      }
      tiles.add(tile)
    }
    if (draft.keys.size < TouchLayout.MAX_KEYS) {
      val tile = GameChoice(context, KeyFace(context, "plus", face), words.addKey)
      oneLine(tile.label)
      tile.setOnClickListener {
        window.dismiss()
        post { chooseKey(null) }
      }
      saidWhere(tile, "addKey")
      tiles.add(tile)
    }
    grid(window.body, tiles, 8)
    window.footStart.addView(note, GameUi.weighted())
    val done = GameButton(context, words.done, "check", ok = true)
    done.setOnClickListener { window.dismiss() }
    window.footEnd.addView(done)
    window.dialog.setOnDismissListener {
      if (!editing) return@setOnDismissListener
      if (sameControls(draft, opened)) {
        while (undos.size > steps) undos.removeLast()
        draft.preset = opened.preset
      }
      place()
      saidEditing()
      invalidate()
    }
    window.show()
  }

  // A tile's name on one line, made smaller to fit its tile rather than cut or wrapped; one
  // too long for the smallest letters goes on two.
  private fun oneLine(label: TextView) {
    val letters = Paint(label.paint).apply { textSize = GameUi.dp(context, 7f) }
    // Eight tiles across a window (GameWindow's width and sides), less the gaps and sides.
    val window = min(resources.displayMetrics.widthPixels / dp - 24f, 840f) - 44f
    label.maxLines = if (letters.measureText(label.text.toString()) > ((window - 56f) / 8 - 16f) * dp) 2 else 1
    label.layoutParams = LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT)
    label.setAutoSizeTextTypeUniformWithConfiguration(7, 11, 1, android.util.TypedValue.COMPLEX_UNIT_SP)
  }

  // Views in rows of `across`, each row's share the same, the last row filled with room.
  private fun grid(into: LinearLayout, views: List<View>, across: Int) {
    for (start in views.indices step across) {
      val row = GameUi.row(context, 8f)
      row.gravity = Gravity.TOP
      // By their tops, not by the first line of their words: a name of two lines stood lower.
      row.isBaselineAligned = false
      for (i in start until start + across) {
        val view = views.getOrNull(i) ?: View(context)
        row.addView(view, GameUi.weighted())
      }
      into.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
  }

  // A key of the player's own: the mouse's buttons and wheel, then every key it may send.
  // For a new button, or one more key of the button `into`, whose own ones are green.
  private fun chooseKey(into: String?) {
    val own = into?.let { keyOf(it) ?: return }
    if (!editing || (if (own != null) own.codes.size >= TouchLayout.MAX_TOGETHER else draft.keys.size >= TouchLayout.MAX_KEYS)) return
    val screen = this
    val window = GameWindow(context, words.addKey)
    // As many across as leave a name room, ten on most phones held across.
    val wide = min(resources.displayMetrics.widthPixels / dp - 24f, 840f) - 44f
    val across = ((wide + 8f) / 70f).toInt().coerceIn(4, 10)
    val room = ((wide - (across - 1) * 8f) / across - 8f) * dp
    fun keyFor(code: Int) =
      GameButton(context, keyName(code), null).apply {
        // A long name takes two lines, and smaller letters rather than a word cut in two.
        maxLines = 2
        setPaddingRelative(GameUi.px(context, 4f), 0, GameUi.px(context, 4f), GameUi.px(context, 3f))
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        val longest = twoLines(keyName(code), paint).maxOf { paint.measureText(it) }
        if (longest > room) setTextSize(TypedValue.COMPLEX_UNIT_PX, textSize * room / longest)
        if (own != null && code in own.codes) {
          chosen = true
          isClickable = false
          return@apply
        }
        setOnClickListener {
          window.dismiss()
          if (!editing) return@setOnClickListener
          if (own != null) {
            if (own !in draft.keys || own.codes.size >= TouchLayout.MAX_TOGETHER) return@setOnClickListener
            remember()
            own.codes = own.codes + code
            if (own.turns) own.mode = TouchLayout.ONCE
            ownKeys = keysOf(draft)
            place()
            saidCard()
            screen.invalidate()
            return@setOnClickListener
          }
          if (draft.keys.size >= TouchLayout.MAX_KEYS) return@setOnClickListener
          remember()
          val mode = if (code in TouchLayout.WHEELS) TouchLayout.ONCE else TouchLayout.HOLD
          // Each new key a little apart from the last ones, so two added in a row never
          // lie on each other (one drawn on top, the other taking the touch).
          val n = draft.keys.size
          draft.keys.add(TouchLayout.Key(listOf(code), 0.38f + 0.07f * (n % 6), 0.3f + 0.15f * ((n / 6) % 4), 1f, mode = mode))
          ownKeys = keysOf(draft)
          screen.chosen = "key:${draft.keys.size - 1}"
          place()
          saidCard()
          screen.invalidate()
        }
      }
    window.body.addView(window.caption(words.keysMouse))
    val mouse = TouchLayout.MOUSE.map { keyFor(it) }
    saidWhere(mouse.first(), "leftClick")
    grid(window.body, mouse, across)
    window.body.addView(window.caption(words.keysKeys))
    val keys = TouchLayout.KEYS.map { (code, _) -> keyFor(code) }
    saidWhere(keys[TouchLayout.KEYS.indexOfFirst { it.first == KeyEvent.KEYCODE_SHIFT_LEFT }], "shift")
    grid(window.body, keys, across)
    window.show()
  }

  // The controls of a layout as shares of the screen, for its picture in the windows: the
  // controls are placed for it and then put back.
  private fun picture(of: TouchLayout): List<GamePreview.Item> {
    val w = width.toFloat()
    val h = height.toFloat()
    if (w <= 0 || h <= 0) return listOf()
    val keep = ownKeys
    val items = ArrayList<GamePreview.Item>()
    fun add(r: RectF, kind: Int, icon: String? = null, word: String? = null, seen: Float = 1f) =
      items.add(GamePreview.Item(RectF(r.left / w, r.top / h, r.right / w, r.bottom / h), kind, icon, word, seen * of.opacity))
    trying = of
    // Its own words too: as many buttons as the layout in use has are still others.
    ownKeys = keysOf(of)
    try {
      place()
      if (!padHidden) {
        if (cross()) {
          val gap = 10 * dp * (pad.width() / (PAD * dp))
          val cell = (pad.width() - 2 * gap) / 3
          val step = cell + gap
          for ((at, icon) in listOf((1 to 0) to "dpad-up", (0 to 1) to "dpad-left", (2 to 1) to "dpad-right", (1 to 2) to "dpad-down", (1 to 1) to "sneak")) {
            val (c, r) = at
            add(RectF(pad.left + c * step, pad.top + r * step, pad.left + c * step + cell, pad.top + r * step + cell), GamePreview.KEY, icon, seen = padAlpha)
          }
        } else {
          add(pad, GamePreview.BASE, seen = padAlpha)
          val half = KNOB * dp * (pad.width() / (STICK * dp)) / 2
          add(RectF(pad.centerX() - half, pad.centerY() - half, pad.centerX() + half, pad.centerY() + half), GamePreview.KEY, seen = padAlpha)
        }
      }
      for (button in fixedButtons + placedExtras + modsOut + ownKeys) {
        if (!button.visible) continue
        val worded = button in ownKeys || button in modsOut
        add(button.rect, GamePreview.KEY, if (worded) null else iconOf(idOf(button)), if (worded) button.label else null, button.alpha)
      }
      if (of.scheme == TouchLayout.CROSSHAIR) add(RectF(w / 2, h / 2, w / 2, h / 2), GamePreview.CROSS)
    } finally {
      trying = null
      ownKeys = keep
      place()
    }
    return items
  }

  // The cut-outs a picture is placed by, for a view in no window (pictures()).
  private var pictureCut: Rect? = null

  /** Pictures of layouts as this phone's game screen, `cut` its cut-outs, places them: for
   * the launcher, from a view that is in no window. */
  internal fun pictures(of: List<TouchLayout?>, wide: Int, tall: Int, cut: Rect): List<List<GamePreview.Item>> {
    pictureCut = cut
    layout(0, 0, wide, tall)
    // None: the layout this game would take now.
    return of.map { picture(it ?: layout) }
  }

  // The line under the screen's rate: what the screen runs at now, and why it is
  // held at 60 Hz.
  private fun rateLine(now: PaceNow): String =
    when (now.held) {
      PaceRules.HOT -> words.rateHot
      PaceRules.SAVER -> words.rateSaver
      PaceRules.PHONE -> words.ratePhone.replace("{hz}", now.hz.toString())
      else -> "${words.rateNow} ${now.hz} ${words.hertz}"
    }

  // "How to turn on 120 Hz": the phone keeps the game lower than asked by its
  // maker's own rule, which only its own setting changes. The steps name that setting as
  // the launch's hint says, and the button opens the phone's screen settings.
  private fun openRateHow(now: PaceNow, plan: PacePlan) {
    val window = GameWindow(context, "${words.rateHow} ${now.asked} ${words.hertz}")
    val box = GameUi.column(context, 12f)
    box.addView(
      GameUi.text(context, words.rateHowLead.replace("{asked}", now.asked.toString()).replace("{now}", now.hz.toString()), 13f, GameUi.MUTED),
    )
    val setting = words.rateSettings.getOrElse(plan.hintSetting) { words.rateSettings[0] }
    val choice = words.rateChoices.getOrElse(plan.hintChoice) { words.rateChoices[0] }
    words.rateHowSteps.forEachIndexed { i, step ->
      val row = GameUi.row(context, 12f)
      val number = GameButton(context, "${i + 1}", null)
      number.isClickable = false
      number.isFocusable = false
      number.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO
      number.minWidth = GameUi.px(context, 26f)
      number.minHeight = GameUi.px(context, 26f)
      number.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
      number.setPaddingRelative(0, 0, 0, GameUi.px(context, 3f))
      row.addView(number)
      row.addView(GameUi.text(context, step.replace("{setting}", setting).replace("{choice}", choice), 14f), GameUi.weighted())
      box.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    window.body.addView(box, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val back = GameButton(context, words.back, null)
    back.setOnClickListener { window.dismiss() }
    window.footStart.addView(back)
    val open = GameButton(context, words.rateOpen, null, ok = true)
    open.setOnClickListener {
      // The phone's own screen settings; any phone has its settings, if not those.
      val screen = Intent(Settings.ACTION_DISPLAY_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
      try {
        context.startActivity(screen)
      } catch (e: ActivityNotFoundException) {
        try {
          context.startActivity(Intent(Settings.ACTION_SETTINGS).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        } catch (e: ActivityNotFoundException) {
          Log.w(TAG, "touch controls: no settings to open")
        }
      }
      Log.i(TAG, "touch controls: screen settings opened")
      window.dismiss()
    }
    window.footEnd.addView(open)
    window.show()
  }

  // "Controls", from the game's menus: the scheme as pictures, the sensitivity, the hold
  // to hit and the opacity as blocks, and the switches. Kept with «Done»; the gyroscope's
  // and the layouts' windows open from here.
  private fun openSettings() {
    if (editing || options == null) return
    val now = layout.copy()
    val window = GameWindow(context, name("controls"))
    // Kept only with «Done»: a stray tap beside the window must not lose the changes.
    window.dialog.setCanceledOnTouchOutside(false)
    val schemes = GameUi.row(context, 10f)
    val choices =
      TouchLayout.SCHEMES.mapIndexed { i, scheme ->
        val pic = GamePreview(context, picture(now.copy().also { it.scheme = scheme }), 96f)
        GameChoice(context, pic, words.schemes.getOrElse(i) { scheme }, across = true).also {
          it.chosen = now.scheme == scheme
          schemes.addView(it, GameUi.weighted())
        }
      }
    choices.forEachIndexed { i, choice ->
      choice.setOnClickListener {
        now.scheme = TouchLayout.SCHEMES[i]
        choices.forEachIndexed { j, other -> other.chosen = i == j }
      }
    }
    window.body.addView(schemes, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val columns = GameUi.row(context, 36f)
    columns.gravity = Gravity.TOP
    val left = GameUi.column(context, 10f)
    val right = GameUi.column(context, 0f)
    val sensitivity =
      window.segmentsRow(
        words.sensitivity,
        (TouchLayout.MIN_SENSITIVITY * 100).roundToInt(),
        (TouchLayout.MAX_SENSITIVITY * 100).roundToInt(),
        5,
        (now.sensitivity * 100).roundToInt(),
        left,
      )
    val hold = window.segmentsRow(words.holdTime, TouchLayout.MIN_HOLD_MS, TouchLayout.MAX_HOLD_MS, 10, now.holdMs, left)
    val minOpacity = (TouchLayout.MIN_OPACITY * 100).roundToInt()
    val opacity = window.segmentsRow(words.opacity, minOpacity, 100, 5, (now.opacity * 100).roundToInt(), left)
    // The game's frame: the phone's, not the layout's, set again with «Done».
    val setFrame = onFramePercent
    val resolution = setFrame?.let { window.segmentsRow(words.resolution, GameFrame.LEAST, GameFrame.WHOLE, GameFrame.STEP, framePercent, left) }
    // The screen's refresh rate: the phone's, only where the screen has more than
    // 60 Hz; set with «Done».
    val pacing = pace?.takeIf { it.offersMore() }
    var rateChoice = pacing?.choice ?: PaceRules.AUTO
    if (pacing != null) {
      val group = GameUi.column(context, 4f)
      group.addView(window.caption(words.screenRate))
      val tiles = GameUi.row(context, 6f)
      val rates =
        PaceRules.CHOICES.mapIndexed { i, choice ->
          GameChoice(context, null, words.screenRates.getOrElse(i) { choice }, marked = false).also {
            it.chosen = choice == rateChoice
            tiles.addView(it, GameUi.weighted())
          }
        }
      rates.forEachIndexed { i, tile ->
        tile.setOnClickListener {
          rateChoice = PaceRules.CHOICES[i]
          rates.forEachIndexed { j, other -> other.chosen = i == j }
        }
      }
      group.addView(tiles, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
      val line = GameUi.text(context, "", 12f, GameUi.MUTED)
      // Only when the phone itself keeps the screen lower: the way to its own setting.
      val how = GameButton(context, "", null)
      how.minHeight = GameUi.px(context, 36f)
      how.setTextSize(TypedValue.COMPLEX_UNIT_SP, 13f)
      fun show(now: PaceNow) {
        line.text = rateLine(now)
        line.setTextColor(if (now.held == null) GameUi.MUTED else GameUi.WARN)
        val kept = now.held == PaceRules.PHONE
        how.visibility = if (kept) View.VISIBLE else View.GONE
        if (kept) {
          how.text = "${words.rateHow} ${now.asked} ${words.hertz}"
          how.contentDescription = how.text
        }
      }
      how.setOnClickListener { openRateHow(pacing.now, pacing.plan) }
      show(pacing.now)
      pacing.onNow = { now -> show(now) }
      window.dialog.setOnDismissListener { pacing.onNow = null }
      group.addView(line)
      val howRow = GameUi.row(context, 0f)
      howRow.addView(how)
      group.addView(howRow)
      left.addView(group, LinearLayout.LayoutParams(GameUi.px(context, 261f), ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    val invert = window.switchRow(words.invertLook, now.invertY, right)
    val vibrate = window.switchRow(words.vibration, now.vibrate, right)
    val sneakHold = window.switchRow(words.sneakHold, now.sneakHold, right)
    val leftHanded = window.switchRow(words.leftHanded, now.leftHanded, right)
    // The FPS counter: the phone's, for every installation, not the layout's.
    val showFps = window.switchRow(words.showFps, fpsOn, right)
    // The controls' names in the world: the phone's, kept with «Done».
    val captions = window.switchRow(words.captions, captionsOn, right)
    columns.addView(left)
    columns.addView(right, GameUi.weighted())
    window.body.addView(columns, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    // The arrow in the menus: the finger or the arrow as pictures, the arrow's size
    // as three arrows of their real size, its speed and the snapping to slots. The phone's,
    // kept with «Done».
    var arrow = pointer.arrow
    var arrowSize = pointer.size
    window.body.addView(GameUi.text(context, words.inMenus, 13f, bold = true))
    val ways = GameUi.row(context, 10f)
    val wayChoices =
      listOf(words.pointerFinger to "finger", words.pointerArrow to "pointer").map { (word, icon) ->
        GameChoice(context, KeyFace(context, icon, 44f), word, across = true).also { ways.addView(it, GameUi.weighted()) }
      }
    window.body.addView(ways, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val arrowColumns = GameUi.row(context, 36f)
    arrowColumns.gravity = Gravity.TOP
    val sizeGroup = GameUi.column(context, 4f)
    sizeGroup.addView(window.caption(words.pointerSize))
    val sizeRow = GameUi.row(context, 8f)
    val sizeChoices =
      PointerSettings.SIZES.mapIndexed { i, size ->
        GameChoice(context, ArrowPicture(context, size), words.pointerSizes.getOrElse(i) { size.toString() }).also { sizeRow.addView(it, GameUi.weighted()) }
      }
    sizeGroup.addView(sizeRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val speedGroup = GameUi.column(context, 10f)
    val speed =
      window.segmentsRow(
        words.pointerSpeed,
        PointerSettings.MIN_SPEED,
        PointerSettings.MAX_SPEED,
        PointerSettings.SPEED_STEP,
        pointer.speed,
        speedGroup,
      )
    // The arrow stops in a slot's middle (where the skins mod says the slots are).
    val snap = window.switchRow(words.pointerSnap, pointer.snap, speedGroup)
    arrowColumns.addView(sizeGroup, LinearLayout.LayoutParams(GameUi.px(context, 261f), ViewGroup.LayoutParams.WRAP_CONTENT))
    arrowColumns.addView(speedGroup, GameUi.weighted())
    window.body.addView(arrowColumns, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    // With the finger as the mouse, the arrow's size and speed are faint.
    fun showArrow() {
      wayChoices.forEachIndexed { i, c -> c.chosen = (i == 1) == arrow }
      sizeChoices.forEachIndexed { i, c -> c.chosen = PointerSettings.SIZES[i] == arrowSize }
      arrowColumns.alpha = if (arrow) 1f else 0.45f
    }
    wayChoices.forEachIndexed { i, c ->
      c.setOnClickListener {
        arrow = i == 1
        showArrow()
      }
    }
    sizeChoices.forEachIndexed { i, c ->
      c.setOnClickListener {
        arrowSize = PointerSettings.SIZES[i]
        showArrow()
      }
    }
    showArrow()
    // What the window holds, into the layout: a change to how the controls stand makes it
    // the player's own, as the editor does; the way of looking around a ready one keeps.
    fun kept() {
      val before = layout
      if (pacing != null && rateChoice != pacing.choice) {
        pacing.choice = rateChoice
        context.getSharedPreferences(GamePace.PREFS, Context.MODE_PRIVATE).edit().putString(GamePace.CHOICE, rateChoice).apply()
      }
      now.sensitivity = sensitivity.value / 100f
      now.holdMs = hold.value.coerceIn(TouchLayout.MIN_HOLD_MS, TouchLayout.MAX_HOLD_MS)
      now.opacity = (opacity.value / 100f).coerceIn(TouchLayout.MIN_OPACITY, 1f)
      now.invertY = invert.on
      now.vibrate = vibrate.on
      now.sneakHold = sneakHold.on
      now.leftHanded = leftHanded.on
      if (setFrame != null && resolution != null && resolution.value != framePercent) setFrame(resolution.value)
      if (showFps.on != fpsOn) setFps(showFps.on)
      if (captions.on != captionsOn) setCaptions(captions.on)
      val nextPointer = PointerSettings(arrow, arrowSize, speed.value, snap.on)
      if (nextPointer != pointer) keepPointer(nextPointer)
      if (now.scheme != before.scheme || now.holdMs != before.holdMs || now.opacity != before.opacity ||
        now.sneakHold != before.sneakHold || now.leftHanded != before.leftHanded
      ) {
        now.preset = -1
      }
      keepLayout(now.copy())
    }
    if (gyro.present) {
      val gyroKey = GameButton(context, name("gyro"), "gyro")
      gyroKey.setOnClickListener { openGyro() }
      window.footStart.addView(gyroKey)
      saidWhere(gyroKey, "gyro")
    }
    if (gamepad?.connected == true) {
      val padKey = GameButton(context, words.gamepadTitle, null)
      padKey.setOnClickListener { openGamepad() }
      window.footStart.addView(padKey)
    }
    val layouts = GameButton(context, words.layouts, "more")
    layouts.setOnClickListener {
      kept()
      window.dismiss()
      post { openLayouts() }
    }
    window.footStart.addView(layouts)
    saidWhere(layouts, "layouts")
    val done = GameButton(context, words.done, "check", ok = true)
    done.setOnClickListener {
      kept()
      window.dismiss()
    }
    window.footEnd.addView(done)
    window.show()
  }

  // "Gyroscope", from the settings: its switch in the title, then while it is on
  // when it works and how it steers as pictures, its sensitivity and switches, and the
  // calibration. They are the phone's (GyroLook), not the layout's, kept with «Done».
  private fun openGyro() {
    if (!gyro.present) return
    val now = gyro.settings
    val window = GameWindow(context, name("gyro"))
    window.dialog.setCanceledOnTouchOutside(false)
    val master = GameSwitch(context, now.on)
    master.contentDescription = name("gyro")
    window.head.addView(master)
    saidWhere(master, "gyroSwitch")
    val box = GameUi.column(context, 9f)
    box.addView(window.caption(words.gyroWhen))
    val modeRow = GameUi.row(context, 10f)
    val modeIcons = listOf("gyro", "finger", "crosshair")
    var mode = GyroSettings.MODES.indexOf(now.mode).coerceAtLeast(0)
    val modes =
      words.gyroModes.mapIndexed { i, word ->
        GameChoice(context, KeyFace(context, modeIcons.getOrElse(i) { "gyro" }, 40f), word, across = true).also {
          modeRow.addView(it, GameUi.weighted())
        }
      }
    fun showModes() = modes.forEachIndexed { i, c -> c.chosen = i == mode }
    modes.forEachIndexed { i, c ->
      c.setOnClickListener {
        mode = i
        showModes()
      }
    }
    showModes()
    box.addView(modeRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val lower = GameUi.row(context, 36f)
    lower.gravity = Gravity.TOP
    val left = GameUi.column(context, 9f)
    left.addView(window.caption(words.gyroSteer))
    val steerRow = GameUi.row(context, 10f)
    val steerIcons = listOf("turn", "tilt")
    var steer = GyroSettings.STEERS.indexOf(now.steer).coerceAtLeast(0)
    val steers =
      words.gyroSteers.mapIndexed { i, word ->
        GameChoice(context, KeyFace(context, steerIcons.getOrElse(i) { "turn" }, 40f), word, across = true).also {
          steerRow.addView(it, GameUi.weighted())
        }
      }
    fun showSteers() = steers.forEachIndexed { i, c -> c.chosen = i == steer }
    steers.forEachIndexed { i, c ->
      c.setOnClickListener {
        steer = i
        showSteers()
      }
    }
    showSteers()
    left.addView(steerRow, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val tenths = { n: Int -> String.format(Locale.getDefault(), "%.1f", n / 10f) }
    val sensitivity =
      window.segmentsRow(
        words.gyroSensitivity,
        (GyroSettings.MIN_SENSITIVITY * 10).roundToInt(),
        (GyroSettings.MAX_SENSITIVITY * 10).roundToInt(),
        1,
        (now.sensitivity * 10).roundToInt(),
        left,
        tenths,
      )
    val right = GameUi.column(context, 0f)
    right.setPaddingRelative(0, GameUi.px(context, 20f), 0, 0)
    val invert = window.switchRow(words.gyroInvert, now.invertY, right)
    val steady = window.switchRow(words.gyroSteady, now.steady, right)
    lower.addView(left, LinearLayout.LayoutParams(GameUi.px(context, 340f), ViewGroup.LayoutParams.WRAP_CONTENT))
    lower.addView(right, GameUi.weighted())
    box.addView(lower, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    window.body.addView(box, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val calibrate = GameButton(context, words.calibrate, "gyro")
    calibrate.setOnClickListener { openCalibration() }
    window.footStart.addView(calibrate)
    fun showBox() {
      val shown = if (master.on) View.VISIBLE else View.GONE
      box.visibility = shown
      calibrate.visibility = shown
      // Off, the window holds only its switch and «Done».
      window.narrow = !master.on
    }
    showBox()
    master.onChange = { on ->
      showBox()
      if (on) saidWhere(calibrate, "calibrate")
    }
    if (master.on) saidWhere(calibrate, "calibrate")
    val done = GameButton(context, words.done, "check", ok = true)
    done.setOnClickListener {
      gyro.save(
        gyro.settings.with(
          on = master.on,
          mode = GyroSettings.MODES.getOrNull(mode) ?: now.mode,
          sensitivity = (sensitivity.value / 10f).coerceIn(GyroSettings.MIN_SENSITIVITY, GyroSettings.MAX_SENSITIVITY),
          steer = GyroSettings.STEERS.getOrNull(steer) ?: now.steer,
          invertY = invert.on,
          steady = steady.on,
        ),
      )
      Log.i(TAG, "touch controls: gyroscope settings kept, ${if (master.on) "on" else "off"}")
      window.dismiss()
    }
    window.footEnd.addView(done)
    window.show()
  }

  // "Gamepad" (stage 5): how fast the sticks look and move the pointer, where they
  // start to count, the switches, and which button does what in the world. A row's button
  // waits for the next press on the pad and takes it; the action that had that button
  // takes the row's old one. Kept with «Done», for this phone or, switched so, as this
  // installation's own (stage 9); a code copies them for a friend and pastes a friend's.
  private fun openGamepad() {
    val pad = gamepad ?: return
    var now = pad.settings
    val window = GameWindow(context, words.gamepadTitle)
    window.dialog.setCanceledOnTouchOutside(false)
    // The pad's presses reach this window, not the game: a waiting row takes the next.
    // A keyboard's Escape still closes it, as every window's does (GameWindow).
    window.dialog.setOnKeyListener { _, code, event ->
      when {
        pad.capture != null && pad.key(event) -> true
        code == KeyEvent.KEYCODE_ESCAPE && event.action == KeyEvent.ACTION_UP -> {
          window.dialog.cancel()
          true
        }
        else -> code == KeyEvent.KEYCODE_ESCAPE
      }
    }
    val columns = GameUi.row(context, 36f)
    columns.gravity = Gravity.TOP
    val left = GameUi.column(context, 10f)
    val right = GameUi.column(context, 6f)
    val percent = { lo: Float, hi: Float -> Pair((lo * 100).roundToInt(), (hi * 100).roundToInt()) }
    val (lookLo, lookHi) = percent(GamepadSettings.MIN_LOOK, GamepadSettings.MAX_LOOK)
    val look = window.segmentsRow(words.gamepadLook, lookLo, lookHi, 10, (now.look * 100).roundToInt(), left)
    val (pointerLo, pointerHi) = percent(GamepadSettings.MIN_POINTER, GamepadSettings.MAX_POINTER)
    val pointer = window.segmentsRow(words.gamepadPointer, pointerLo, pointerHi, 10, (now.pointer * 100).roundToInt(), left)
    val (deadLo, deadHi) = percent(GamepadSettings.MIN_DEAD, GamepadSettings.MAX_DEAD)
    val dead = window.segmentsRow(words.gamepadDead, deadLo, deadHi, 5, (now.dead * 100).roundToInt(), left)
    val invert = window.switchRow(words.gamepadInvert, now.invertY, left)
    val leftHanded = window.switchRow(words.gamepadLeftHanded, now.leftHanded, left)
    val nintendo = window.switchRow(words.gamepadNintendo, now.nintendo, left)
    val onlyHere = window.switchRow(words.gamepadOwn, pad.own, left)
    right.addView(window.caption(words.gamepadButtons))
    val rows = mutableListOf<Pair<String, GameButton>>()
    fun showButtons() {
      for ((action, key) in rows) key.text = GamepadSettings.buttonName(now.buttons[action] ?: -1)
    }
    GamepadSettings.ACTIONS.forEachIndexed { i, action ->
      val row = GameUi.row(context, 10f)
      val label = GameUi.text(context, words.gamepadActions.getOrElse(i) { action }, 14f)
      row.addView(label, GameUi.weighted())
      val key = GameButton(context, "", null)
      key.setOnClickListener {
        showButtons()
        key.text = words.gamepadPress
        pad.capture = { button ->
          post {
            now = now.bind(action, button)
            showButtons()
          }
        }
      }
      row.addView(key)
      rows.add(action to key)
      right.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    }
    showButtons()
    columns.addView(left, LinearLayout.LayoutParams(GameUi.px(context, 340f), ViewGroup.LayoutParams.WRAP_CONTENT))
    columns.addView(right, GameUi.weighted())
    window.body.addView(columns, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    fun chosen() =
      now.with(
        look = (look.value / 100f).coerceIn(GamepadSettings.MIN_LOOK, GamepadSettings.MAX_LOOK),
        pointer = (pointer.value / 100f).coerceIn(GamepadSettings.MIN_POINTER, GamepadSettings.MAX_POINTER),
        dead = (dead.value / 100f).coerceIn(GamepadSettings.MIN_DEAD, GamepadSettings.MAX_DEAD),
        invertY = invert.on,
        leftHanded = leftHanded.on,
        nintendo = nintendo.on,
      )
    val status = window.caption("")
    status.visibility = View.GONE
    fun say(word: String) {
      status.text = word
      status.visibility = View.VISIBLE
    }
    fun keep(next: GamepadSettings): Boolean =
      try {
        pad.save(next, onlyHere.on)
        Log.i(TAG, "touch controls: gamepad settings kept, ${if (pad.own) "own" else "phone"}")
        true
      } catch (e: Exception) {
        Log.w(TAG, "touch controls: the gamepad settings were not written")
        say(words.gamepadNotKept)
        false
      }
    val actions = GameUi.row(context, 8f)
    val copy = GameButton(context, words.gamepadCopy, null)
    copy.setOnClickListener { say(copyGamepadCode(chosen())) }
    val paste = GameButton(context, words.gamepadPaste, null)
    paste.setOnClickListener {
      val pasted = pastedGamepad()
      if (pasted == null) {
        say(words.gamepadNotCode)
      } else if (keep(pasted)) {
        // Shown anew with the friend's settings, kept as the switch says.
        window.dismiss()
        openGamepad()
      }
    }
    for (one in listOf(copy, paste)) actions.addView(one, GameUi.weighted())
    window.body.addView(actions, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    window.body.addView(status)
    val reset = GameButton(context, words.reset, "reset")
    reset.setOnClickListener {
      pad.capture = null
      now = now.with(buttons = GamepadSettings.DEFAULT_BUTTONS)
      showButtons()
    }
    window.footStart.addView(reset)
    window.dialog.setOnDismissListener { pad.capture = null }
    val done = GameButton(context, words.done, "check", ok = true)
    done.setOnClickListener {
      pad.capture = null
      if (keep(chosen())) window.dismiss()
    }
    window.footEnd.addView(done)
    window.show()
  }

  // "Calibrate" (stage 2): two seconds with the phone lying on a table; the drift
  // found is kept at once with the phone's gyroscope settings, or the window says why there
  // is none, red, and offers to try again.
  private fun openCalibration() {
    val window = GameWindow(context, words.calibration)
    window.dialog.setCanceledOnTouchOutside(false)
    val picture = PhoneOnTable(context)
    val said = GameUi.text(context, words.calibrateHint, 15f)
    said.gravity = Gravity.CENTER
    val progress = GameSegments(context, 0, 100, 10, 0) { "" }
    progress.fixed = true
    val middle = GameUi.column(context, 12f)
    middle.gravity = Gravity.CENTER_HORIZONTAL
    middle.addView(picture)
    middle.addView(said)
    middle.addView(progress)
    window.body.addView(middle, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val cancel = GameButton(context, context.getString(android.R.string.cancel), "close")
    cancel.setOnClickListener { window.dialog.cancel() }
    window.footStart.addView(cancel)
    val retry = GameButton(context, words.calibrateAgain, "reset")
    val done = GameButton(context, words.done, "check", ok = true)
    window.footEnd.addView(retry)
    window.footEnd.addView(done)
    var filling: ValueAnimator? = null
    fun start() {
      fun again(word: String) {
        filling?.cancel()
        progress.visibility = View.GONE
        said.text = word
        said.setTextColor(GameUi.DANGER)
        picture.moved = true
        retry.visibility = View.VISIBLE
        done.visibility = View.GONE
      }
      said.text = words.calibrateHint
      said.setTextColor(GameUi.TEXT)
      picture.moved = false
      progress.visibility = View.VISIBLE
      progress.set(0)
      retry.visibility = View.GONE
      done.visibility = View.VISIBLE
      done.isEnabled = false
      cancel.visibility = View.VISIBLE
      filling?.cancel()
      filling =
        ValueAnimator.ofInt(0, 100).setDuration(GyroCalibration.MILLIS).also { a ->
          a.addUpdateListener { progress.set(it.animatedValue as Int) }
          a.start()
        }
      val started =
        gyro.calibrate { bias, why ->
          if (!window.dialog.isShowing) return@calibrate
          if (bias == null) {
            again(if (why == GyroCalibration.FEW) words.calibrateFew else words.calibrateMoved)
            return@calibrate
          }
          gyro.save(gyro.settings.with(bias = bias))
          filling?.cancel()
          progress.set(100)
          said.text = words.calibrated
          done.isEnabled = true
          cancel.visibility = View.GONE
        }
      if (!started) again(words.calibrateFew)
    }
    retry.setOnClickListener { start() }
    done.setOnClickListener { window.dismiss() }
    window.dialog.setOnShowListener { start() }
    window.dialog.setOnDismissListener {
      filling?.cancel()
      gyro.cancelCalibration()
    }
    window.show()
  }

  // "Layouts", from the settings: the ready layouts as pictures, the one in use marked; a
  // tap keeps one at once. Under them: keeping this one for every installation without its
  // own, the code to send a friend and the code a friend sent.
  private fun openLayouts() {
    if (editing || options == null) return
    val window = GameWindow(context, words.layouts)
    val cards = ArrayList<GameChoice>()
    for (i in 0 until TouchLayout.PRESETS) {
      val pic = GamePreview(context, picture(TouchLayout.preset(i, layout)), 150f)
      val card = GameChoice(context, pic, words.presets.getOrElse(i) { "" })
      card.chosen = layout.preset == i
      card.setOnClickListener {
        keepLayout(TouchLayout.preset(i, layout))
        cards.forEachIndexed { j, other -> other.chosen = j == i }
      }
      cards.add(card)
    }
    grid(window.body, cards, 4)
    val status = window.caption("")
    status.visibility = View.GONE
    fun say(word: String) {
      status.text = word
      status.visibility = View.VISIBLE
    }
    val actions = GameUi.row(context, 8f)
    val forAll = GameButton(context, words.forAll, null)
    forAll.setOnClickListener { say(keepForAll(layout)) }
    val copy = GameButton(context, words.copyCode, null)
    copy.setOnClickListener { say(copyCode(layout)) }
    val paste = GameButton(context, words.pasteCode, null)
    paste.setOnClickListener {
      val pasted = pastedLayout()
      if (pasted == null) {
        say(words.notCode)
      } else {
        keepLayout(received(pasted))
        cards.forEachIndexed { j, other -> other.chosen = j == pasted.preset }
      }
    }
    for (one in listOf(forAll, copy, paste)) actions.addView(one, GameUi.weighted())
    window.body.addView(actions, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    window.body.addView(status)
    val done = GameButton(context, words.done, "check", ok = true)
    done.setOnClickListener { window.dismiss() }
    window.footEnd.addView(done)
    window.show()
  }

  // Where a view of a window is on the screen once it is laid out, in numbers only: the
  // phone lab taps the gyroscope's keys and "Calibrate" by these. A moment later, so
  // the window has been laid out.
  private fun saidWhere(view: View, what: String) {
    view.postDelayed(
      {
        val at = IntArray(2)
        view.getLocationOnScreen(at)
        Log.i(TAG, "touch dialog: $what ${at[0] + view.width / 2} ${at[1] + view.height / 2}")
      },
      300,
    )
  }

  // What the editor says under its keys instead of the hint, for a few seconds.
  private var told: String? = null
  private var toldUntil = 0L
  private var toldBad = false

  private fun tell(word: String, bad: Boolean = false) {
    told = word
    toldBad = bad
    toldUntil = SystemClock.uptimeMillis() + 4000
    postInvalidateDelayed(4100)
  }

  // A layout as the one of every installation that has none of its own, in the app's own
  // files; what to say after.
  private fun keepForAll(of: TouchLayout): String =
    try {
      TouchLayout.saveFallback(TouchLayout.forAll(context), of)
      Log.i(TAG, "touch controls: layout kept for all, ${moved(of)} moved, ${of.keys.size} keys")
      words.keptForAll
    } catch (e: Exception) {
      Log.w(TAG, "touch controls: the layout for all was not written")
      words.notCode
    }

  private fun copyCode(of: TouchLayout): String {
    val code = TouchLayout.code(of)
    return try {
      context.getSystemService(android.content.ClipboardManager::class.java)
        ?.setPrimaryClip(android.content.ClipData.newPlainText(words.layouts, code))
      Log.i(TAG, "touch controls: layout code copied, ${code.length} characters")
      words.copied
    } catch (e: RuntimeException) {
      words.notCode
    }
  }

  private fun copyGamepadCode(of: GamepadSettings): String {
    val code = of.code()
    return try {
      context.getSystemService(android.content.ClipboardManager::class.java)
        ?.setPrimaryClip(android.content.ClipData.newPlainText(words.gamepadTitle, code))
      Log.i(TAG, "touch controls: gamepad code copied, ${code.length} characters")
      words.copied
    } catch (e: RuntimeException) {
      words.gamepadNotCode
    }
  }

  // The clipboard's gamepad code, read only when the player asks to paste one.
  private fun pastedGamepad(): GamepadSettings? {
    val text =
      try {
        context.getSystemService(android.content.ClipboardManager::class.java)
          ?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
      } catch (e: RuntimeException) {
        null
      }
    val pasted = text?.take(2 * GamepadSettings.MAX_CODE)?.let { GamepadSettings.fromCode(it) }
    Log.i(TAG, if (pasted == null) "touch controls: no gamepad code pasted" else "touch controls: gamepad code pasted")
    return pasted
  }

  // The system's clipboard is read only here, when the player asks to paste a code.
  private fun pastedLayout(): TouchLayout? {
    val text =
      try {
        context.getSystemService(android.content.ClipboardManager::class.java)
          ?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
      } catch (e: RuntimeException) {
        null
      }
    val pasted = text?.take(2 * TouchLayout.MAX_CODE)?.let { TouchLayout.fromCode(it) }
    if (pasted == null) {
      Log.i(TAG, "touch controls: no layout code pasted")
      return null
    }
    Log.i(TAG, "touch controls: layout code pasted, ${pasted.places.size} moved, ${pasted.keys.size} keys")
    return pasted
  }

  // The editor's keys along the top middle: undo (faint with nothing to undo), reset, add
  // and «Done», the last for the phone lab; right to left, the other way round.
  private fun placeBar() {
    val list =
      listOf(
        BarKey(null, "undo", false, undos.isNotEmpty()) { undo() },
        BarKey(words.reset, "reset", false, true) {
          // Already where the controls put them: a ready layout stays one.
          if (draft.places.isNotEmpty() || draft.keys.isNotEmpty()) {
            remember()
            resetDraft()
          }
        },
        BarKey(words.add, "plus", false, true) { post { openLibrary() } },
        BarKey(words.done, "check", true, true) { stopEditing(true) },
      )
    keyText.textSize = 14 * dp
    val inner = 8 * dp
    val gap = 8 * dp
    val tall = TOUCH * dp
    val widths = list.map { k -> if (k.word == null) tall else 28 * dp + 24 * dp + keyText.measureText(k.word) }
    val across = 2 * inner + widths.sum() + gap * (list.size - 1)
    val top = safe.top
    // In the middle, or further right where mods' buttons beside "More" would lie under it. It
    // stays put while a control is dragged.
    var left = (safe.left + safe.right) / 2 - across / 2
    if (dragging && !bar.isEmpty) {
      left = bar.left
    } else {
      val low = top + tall + 2 * inner
      val clear = (modsOut + mods).filter { it.visible && (it !== mods || mods in fixedButtons) && it.rect.top < low && it.rect.centerX() < width / 2f }
      clear.maxOfOrNull { it.rect.right + gap }?.let { left = max(left, min(it, safe.right - across)) }
    }
    bar.set(left, top, left + across, top + tall + 2 * inner)
    var x = left + inner
    val rtl = layoutDirection == LAYOUT_DIRECTION_RTL
    for ((k, w) in list.zip(widths)) {
      k.rect.set(x, top + inner, x + w, top + inner + tall)
      if (rtl) k.rect.set(bar.left + bar.right - k.rect.right, k.rect.top, bar.left + bar.right - k.rect.left, k.rect.bottom)
      x += w + gap
    }
    barKeys = list
  }

  // The chosen control's card beside it, on the side of the screen's middle: its name, the
  // size between − and +, three ways to be seen, and taking it off (putting it back for a
  // hidden one; pause has none).
  private fun placeCard(which: RectF, id: String) {
    val own = keyOf(id)
    val w = min((if (own != null) KEY_CARD else CARD) * dp, safe.width())
    val removable = id != "pause"
    val rows = if (own != null) 3 else 2
    var tall = (106f + rows * 72f) * dp
    if (!removable) tall -= 56 * dp
    // A low screen takes a little off each row, so the last one stays on it.
    val key = TOUCH * dp - max(0f, tall - safe.height()).coerceAtMost(40 * dp) / (rows + 1)
    tall = min(tall, max(safe.height(), 0f))
    var left = if (which.centerX() > width / 2f) which.left - 12 * dp - w else which.right + 12 * dp
    left = left.coerceIn(safe.left, max(safe.left, safe.right - w))
    val top = (which.centerY() - tall / 2).coerceIn(safe.top, max(safe.top, safe.bottom - tall))
    card.set(left, top, left + w, top + tall)
    val l = left + 16 * dp
    val r = left + w - 16 * dp
    // A key of the player's own has two columns of the same width.
    val column = if (own != null) (l + r) / 2 - 8 * dp else r
    val start = column + 16 * dp
    val starts = FloatArray(rows) { top + 42 * dp + it * (key + 28 * dp) }
    val under = 20 * dp
    fun three(tiles: List<RectF>, from: Float, to: Float, y: Float) {
      val tile = (to - from - 12 * dp) / 3
      for ((i, t) in tiles.withIndex()) t.set(from + i * (tile + 6 * dp), y, from + i * (tile + 6 * dp) + tile, y + key)
    }
    cardSizeY = starts[0]
    cardMinus.set(l, starts[0] + under, l + key, starts[0] + under + key)
    cardPlus.set(column - key, starts[0] + under, column, starts[0] + under + key)
    cardSeenY = starts[1]
    three(cardTiles, l, column, starts[1] + under)
    val last = starts.last() + under + key + 12 * dp
    cardRemove.set(l, last, r, if (removable) last + key else last)
    for (t in cardModes + cardWheres + cardKeys + cardAdd + cardLabel) t.setEmpty()
    cardModeY = Float.NaN
    cardLabelY = Float.NaN
    if (own != null) {
      cardWhereY = starts[2]
      three(cardWheres, l, column, starts[2] + under)
      // With the wheel it works once a tap, so there is no way to choose.
      if (!own.turns) {
        cardModeY = starts[0]
        three(cardModes, start, r, starts[0] + under)
      }
      cardLabelY = if (own.turns) starts[0] else starts[1]
      cardLabel.set(start, cardLabelY + under, r, cardLabelY + under + key)
      cardKeysY = if (own.turns) starts[1] else starts[2]
      val y = cardKeysY + under
      val full = own.codes.size >= TouchLayout.MAX_TOGETHER
      val one = if (full) (r - start - 12 * dp) / 3 else (r - start - key - 12 * dp) / 2
      for (i in own.codes.indices) cardKeys[i].set(start + i * (one + 6 * dp), y, start + i * (one + 6 * dp) + one, y + key)
      if (!full) {
        val x = start + own.codes.size * (one + 6 * dp)
        cardAdd.set(x, y, x + key, y + key)
      }
    }
    val rtl = layoutDirection == LAYOUT_DIRECTION_RTL
    if (rtl) {
      for (rect in listOf(cardMinus, cardPlus, cardRemove, cardLabel, cardAdd) + cardTiles + cardModes + cardWheres + cardKeys) {
        if (rect.isEmpty) continue
        rect.set(card.left + card.right - rect.right, rect.top, card.left + card.right - rect.left, rect.bottom)
      }
    }
    val hits =
      arrayListOf(
        Hit(cardMinus) { resize(-0.1f) },
        Hit(cardPlus) { resize(0.1f) },
      )
    for ((i, t) in cardTiles.withIndex()) hits.add(Hit(t) { setSeen(SEEN[i]) })
    if (own != null) {
      fun change(what: () -> Unit) = { what(); ownKeys = keysOf(draft) }
      for ((i, m) in cardModes.withIndex()) if (!m.isEmpty) hits.add(Hit(m, change { own.mode = i }))
      for ((i, t) in cardWheres.withIndex()) hits.add(Hit(t, change { own.where = i }))
      // A tap takes the key off the button; its only one stays.
      if (own.codes.size > 1) for ((i, code) in own.codes.withIndex()) hits.add(Hit(cardKeys[i], change { own.codes = own.codes - code }))
      if (!cardAdd.isEmpty) hits.add(Hit(cardAdd) { post { chooseKey(id) } })
    }
    if (!cardLabel.isEmpty) hits.add(Hit(cardLabel) { post { editLabel(id) } })
    if (removable) hits.add(Hit(cardRemove) { hideOrShow() })
    cardHits = hits
  }

  private fun drawBlock(canvas: Canvas, r: RectF, look: Int) {
    block.look = look
    block.setBounds(r.left.roundToInt(), r.top.roundToInt(), r.right.roundToInt(), r.bottom.roundToInt())
    block.draw(canvas)
  }

  // A 16 dp icon with its middle at (x, y).
  private fun iconAt(canvas: Canvas, x: Float, y: Float, icon: String, color: Int) {
    val cell = max(1f, floor(16 * dp / TouchIcons.GRID))
    val size = cell * TouchIcons.GRID
    cells.color = color
    canvas.save()
    canvas.translate((x - size / 2).roundToInt().toFloat(), (y - size / 2).roundToInt().toFloat())
    canvas.scale(cell, cell)
    canvas.drawPath(TouchIcons.path(icon), cells)
    canvas.restore()
  }

  // Words with their middle on the line y, from x on (to x, right to left).
  private fun wordsAt(canvas: Canvas, word: String, x: Float, y: Float, paint: Paint) =
    canvas.drawText(word, x, y - (paint.ascent() + paint.descent()) / 2, paint)

  // A key of the bar or the card: its face, its icon and its word side by side.
  private fun drawWideKey(canvas: Canvas, r: RectF, word: String?, icon: String, ok: Boolean) {
    drawBlock(canvas, r, if (ok) BlockDrawable.OK else BlockDrawable.KEY)
    val color = if (ok) ON_ACCENT else TEXT
    val y = r.centerY() - 1.5f * dp
    if (word == null) {
      iconAt(canvas, r.centerX(), y, icon, color)
      return
    }
    keyText.textSize = 14 * dp
    keyText.color = color
    val room = r.width() - 40 * dp
    val wide = keyText.measureText(word)
    if (wide > room) keyText.textSize *= room / wide
    val total = 24 * dp + keyText.measureText(word)
    val rtl = layoutDirection == LAYOUT_DIRECTION_RTL
    val start = r.centerX() - total / 2
    if (rtl) {
      iconAt(canvas, start + total - 8 * dp, y, icon, color)
      keyText.textAlign = Paint.Align.RIGHT
      wordsAt(canvas, word, start + total - 24 * dp, y, keyText)
    } else {
      iconAt(canvas, start + 8 * dp, y, icon, color)
      keyText.textAlign = Paint.Align.LEFT
      wordsAt(canvas, word, start + 24 * dp, y, keyText)
    }
  }

  private fun drawBar(canvas: Canvas) {
    placeBar()
    // While a control is dragged the bar steps back, so the screen's top is seen.
    val layer = if (dragging) canvas.saveLayerAlpha(bar, 90) else -1
    drawBlock(canvas, bar, BlockDrawable.WINDOW)
    for (k in barKeys) {
      val faint = if (k.on) -1 else canvas.saveLayerAlpha(k.rect, 115)
      drawWideKey(canvas, k.rect, k.word, k.icon, k.ok)
      if (faint >= 0) canvas.restoreToCount(faint)
    }
    if (layer >= 0) canvas.restoreToCount(layer)
  }

  // The line under the bar: the hint, what was just done, or red while a control would
  // cover something.
  private fun drawHint(canvas: Canvas) {
    val said = told?.takeIf { SystemClock.uptimeMillis() < toldUntil }
    val covers = dragging && blocking.isNotEmpty()
    val danger = covers || (said != null && toldBad)
    val line = if (covers) words.blocked else said ?: words.hint
    keyText.textSize = 13 * dp
    keyText.textAlign = Paint.Align.CENTER
    val w = min(keyText.measureText(line) + 24 * dp, safe.width())
    val top = bar.bottom + 8 * dp
    val box = RectF(bar.centerX() - w / 2, top, bar.centerX() + w / 2, top + 30 * dp)
    if (box.left < safe.left) box.offset(safe.left - box.left, 0f)
    if (box.right > safe.right) box.offset(safe.right - box.right, 0f)
    // An open card says enough: the hint would show half under it.
    if (!danger && chosen != null && RectF.intersects(box, card)) return
    fill.color = if (danger) DANGER else LABEL
    canvas.drawRect(box, fill)
    if (!danger) {
      edge.color = BORDER
      canvas.drawRect(box, edge)
    }
    keyText.color = if (danger) ON_ACCENT else TEXT
    wordsAt(canvas, line, box.centerX(), box.centerY(), keyText)
  }

  private fun labelOf(id: String): String =
    if (id.startsWith("key:")) ownKeys.firstOrNull { it.id == id }?.label ?: id else name(id)

  private fun drawCard(canvas: Canvas, id: String) {
    drawBlock(canvas, card, BlockDrawable.WINDOW)
    val rtl = layoutDirection == LAYOUT_DIRECTION_RTL
    val start = if (rtl) card.right - 16 * dp else card.left + 16 * dp
    keyText.textAlign = if (rtl) Paint.Align.RIGHT else Paint.Align.LEFT
    keyText.textSize = 15 * dp
    keyText.color = TEXT
    val own = keyOf(id)
    // A button of the player's own says all it presses, whatever its word is.
    val title = own?.let { keyNames(it) } ?: labelOf(id)
    val wide = keyText.measureText(title)
    if (wide > card.width() - 32 * dp) keyText.textSize *= (card.width() - 32 * dp) / wide
    wordsAt(canvas, title, start, card.top + 24 * dp, keyText)
    keyText.textSize = 12 * dp
    keyText.color = MUTED
    wordsAt(canvas, words.size, start, cardSizeY + 8 * dp, keyText)
    wordsAt(canvas, words.seen, start, cardSeenY + 8 * dp, keyText)
    if (own != null) drawKeyColumn(canvas, own, rtl)
    drawWideKey(canvas, cardMinus, null, "minus", false)
    drawWideKey(canvas, cardPlus, null, "plus", false)
    // Its size against the usual one, between − and +.
    keyText.textAlign = Paint.Align.CENTER
    keyText.textSize = 16 * dp
    keyText.color = TEXT
    wordsAt(canvas, "${(sizeOf(id) * 100).roundToInt()}%", (cardMinus.centerX() + cardPlus.centerX()) / 2, cardMinus.centerY() - 1.5f * dp, keyText)
    // Seen fully, by half or a little: the nearest to its own opacity is chosen.
    val seen = seenOf(id)
    val nearest = SEEN.indices.minByOrNull { abs(SEEN[it] - seen) } ?: 0
    for ((i, t) in cardTiles.withIndex()) {
      drawBlock(canvas, t, if (i == nearest) BlockDrawable.CHOSEN_PLAIN else BlockDrawable.KEY)
      val side = 18 * dp
      val r = RectF(t.centerX() - side / 2, t.centerY() - side / 2 - 2 * dp, t.centerX() + side / 2, t.centerY() + side / 2 - 2 * dp)
      val layer = canvas.saveLayerAlpha(r, (255 * SEEN[i]).roundToInt())
      fill.color = TEXT
      canvas.drawRect(r, fill)
      canvas.restoreToCount(layer)
    }
    if (id != "pause") {
      val hidden = draft.places[id]?.hidden == true
      drawWideKey(canvas, cardRemove, if (hidden) words.show else words.remove, if (hidden) "plus" else "trash", false)
    }
  }

  // What the card of a button of the player's own adds: how it works, its word, where it is
  // and the keys it presses together.
  private fun drawKeyColumn(canvas: Canvas, own: TouchLayout.Key, rtl: Boolean) {
    fun caption(word: String, over: RectF, y: Float) {
      keyText.textAlign = if (rtl) Paint.Align.RIGHT else Paint.Align.LEFT
      keyText.textSize = 12 * dp
      keyText.color = MUTED
      wordsAt(canvas, word, if (rtl) over.right else over.left, y + 8 * dp, keyText)
    }
    fun choice(word: String, names: List<String>, tiles: List<RectF>, chosen: Int, y: Float) {
      caption(word, tiles.first(), y)
      for ((i, t) in tiles.withIndex()) drawBlock(canvas, t, if (i == chosen) BlockDrawable.CHOSEN_PLAIN else BlockDrawable.KEY)
      fitted(canvas, tiles.indices.map { names.getOrElse(it) { "" } }, tiles, 0f)
    }
    if (!cardModeY.isNaN()) choice(words.keyMode, words.keyModes, cardModes, own.mode, cardModeY)
    choice(words.keyWhere, words.keyWheres, cardWheres, own.where, cardWhereY)
    caption(words.keyTogether, cardKeys.first(), cardKeysY)
    val keys = cardKeys.take(own.codes.size)
    for (k in keys) drawBlock(canvas, k, BlockDrawable.KEY)
    // The cross that says a tap takes the key off, when it is not the only one.
    val cross = if (keys.size > 1) 14 * dp else 0f
    fitted(canvas, own.codes.map { keyName(it) }, keys, if (rtl) -cross else cross)
    if (keys.size > 1) for (k in keys) smallCross(canvas, if (rtl) k.left + 11 * dp else k.right - 11 * dp, k.centerY() - 1.5f * dp)
    if (!cardAdd.isEmpty) drawWideKey(canvas, cardAdd, null, "plus", false)
    caption(words.keyLabel, cardLabel, cardLabelY)
    // A field: dark, edged, the player's word or the keys' names in grey.
    fill.color = BLOCK
    canvas.drawRect(cardLabel, fill)
    edge.color = FACE
    edge.strokeWidth = 2 * dp
    canvas.drawRect(cardLabel.left + dp, cardLabel.top + dp, cardLabel.right - dp, cardLabel.bottom - dp, edge)
    edge.strokeWidth = dp
    keyText.textAlign = if (rtl) Paint.Align.RIGHT else Paint.Align.LEFT
    keyText.textSize = 14 * dp
    keyText.color = if (own.label != null) TEXT else MUTED
    val word = own.label ?: keyNames(own)
    val wide = keyText.measureText(word)
    if (wide > cardLabel.width() - 20 * dp) keyText.textSize *= (cardLabel.width() - 20 * dp) / wide
    wordsAt(canvas, word, if (rtl) cardLabel.right - 10 * dp else cardLabel.left + 10 * dp, cardLabel.centerY(), keyText)
  }

  private fun smallCross(canvas: Canvas, x: Float, y: Float) {
    val half = 3.5f * dp
    edge.color = MUTED
    edge.strokeWidth = 1.5f * dp
    canvas.drawLine(x - half, y - half, x + half, y + half, edge)
    canvas.drawLine(x - half, y + half, x + half, y - half, edge)
    edge.strokeWidth = dp
  }

  // A name in one line or two, parted at the space, slash or dash that leaves the shorter
  // of the longest lines.
  private fun twoLines(word: String, paint: Paint): List<String> {
    var best = listOf(word)
    var least = paint.measureText(word)
    for ((i, c) in word.withIndex()) {
      if (c != ' ' && c != '/' && c != '-' && c != '–') continue
      val parts = listOf(word.substring(0, if (c == ' ') i else i + 1).trim(), word.substring(i + 1).trim())
      if (parts.any { it.isEmpty() }) continue
      val wide = parts.maxOf { paint.measureText(it) }
      if (wide < least) {
        least = wide
        best = parts
      }
    }
    return best
  }

  // Words in the middle of keys in a row, all in letters of one size: a long one on two
  // lines, and all smaller when it still would not fit. `side` is room kept at the keys' end
  // (at their start when below 0).
  private fun fitted(canvas: Canvas, names: List<String>, keys: List<RectF>, side: Float) {
    if (keys.isEmpty()) return
    keyText.textAlign = Paint.Align.CENTER
    keyText.textSize = 12 * dp
    keyText.color = TEXT
    val room = keys.first().width() - 8 * dp - abs(side)
    val lines = names.map { if (keyText.measureText(it) > room) twoLines(it, keyText) else listOf(it) }
    val wide = lines.maxOf { parts -> parts.maxOf { keyText.measureText(it) } }
    if (wide > room) keyText.textSize *= room / wide
    val step = keyText.textSize * 1.1f
    for ((k, parts) in keys.zip(lines)) {
      val middle = k.centerY() - 1.5f * dp - step * (parts.size - 1) / 2
      for ((i, part) in parts.withIndex()) wordsAt(canvas, part, k.centerX() - side / 2, middle + i * step, keyText)
    }
  }

  // The player's own word for a key, typed in a small window; empty gives the key's name back.
  private fun editLabel(id: String) {
    val own = keyOf(id) ?: return
    if (!editing) return
    val window = GameWindow(context, words.keyLabel)
    window.narrow = true
    val field = EditText(context)
    field.setText(own.label ?: "")
    field.hint = keyNames(own)
    field.isSingleLine = true
    field.filters = arrayOf(InputFilter.LengthFilter(TouchLayout.MAX_LABEL))
    field.inputType = InputType.TYPE_CLASS_TEXT or InputType.TYPE_TEXT_FLAG_NO_SUGGESTIONS
    field.imeOptions = EditorInfo.IME_ACTION_DONE or EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_FLAG_NO_FULLSCREEN
    field.setTextColor(TEXT)
    field.setHintTextColor(MUTED)
    field.setTextSize(TypedValue.COMPLEX_UNIT_SP, 16f)
    field.setSelectAllOnFocus(true)
    field.background = GradientDrawable().apply {
      setColor(BLOCK)
      setStroke(GameUi.px(context, 2f), FACE)
    }
    val side = GameUi.px(context, 10f)
    field.setPaddingRelative(side, side, side, side)
    fun keep() {
      if (editing) {
        val before = draft.copy()
        keyOf(id)?.label = TouchLayout.label(field.text.toString())
        if (draft.json() != before.json()) remember(before)
        ownKeys = keysOf(draft)
        place()
        invalidate()
      }
      window.dismiss()
    }
    field.setOnEditorActionListener { _, action, _ ->
      if (action == EditorInfo.IME_ACTION_DONE) {
        keep()
        true
      } else {
        false
      }
    }
    window.body.addView(field, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    val done = GameButton(context, words.done, "check", ok = true)
    done.setOnClickListener { keep() }
    window.footEnd.addView(done)
    window.dialog.window?.setSoftInputMode(WindowManager.LayoutParams.SOFT_INPUT_STATE_ALWAYS_VISIBLE)
    window.show()
    field.requestFocus()
  }

  private fun drawEditor(canvas: Canvas) {
    // The game behind, dimmed, so the controls stand out.
    canvas.drawColor(Color.argb(110, 0, 0, 0))
    val which = if (dragging) held else null
    if (which != null) {
      // Where it came from, dashed; the lines it lines up on, green; what it would cover,
      // red.
      dashed.color = Color.argb(150, 0xe6, 0xef, 0xe9)
      canvas.drawRect(from, dashed)
      dashed.color = ACCENT_SOLID
      if (!guideX.isNaN()) canvas.drawLine(guideX, safe.top, guideX, safe.bottom, dashed)
      if (!guideY.isNaN()) canvas.drawLine(safe.left, guideY, safe.right, guideY, dashed)
      for (r in blocking) {
        fill.color = DANGER_ZONE
        canvas.drawRect(r, fill)
        dashed.color = DANGER
        canvas.drawRect(r, dashed)
      }
    }
    drawPlay(canvas, dimHidden = true)
    // Hidden controls are drawn faint and crossed.
    stroke.color = Color.argb(191, 0x9d, 0xb3, 0xa6)
    stroke.strokeWidth = 2 * dp
    stroke.strokeCap = Paint.Cap.SQUARE
    for ((id, p) in draft.places) {
      if (!p.hidden) continue
      val r = rectOf(id) ?: continue
      val inset = 0.15f * min(r.width(), r.height())
      canvas.drawLine(r.left + inset, r.bottom - inset, r.right - inset, r.top + inset, stroke)
    }
    stroke.strokeCap = Paint.Cap.ROUND
    // The control held or chosen: a ring along its cut corners, red while it would cover
    // something.
    (which ?: chosen)?.let { rectOf(it) }?.let { r ->
      val k = min(r.width(), r.height()) / (MAIN * dp)
      outline(r, 4 * dp * k, 1.25f * dp)
      edge.color = if (which != null && blocking.isNotEmpty()) DANGER else ACCENT_SOLID
      edge.strokeWidth = 2.5f * dp
      canvas.drawPath(shape, edge)
      edge.strokeWidth = dp
    }
    if (which != null) rectOf(which)?.let { drawLabels(canvas, listOf(Label(it, labelOf(which)))) }
    drawBar(canvas)
    // The card is placed before the hint, which keeps out from under it.
    val id = chosen.takeIf { !dragging && sliding == null }
    val r = id?.let { rectOf(it) }
    if (id != null && r != null) placeCard(r, id) else card.setEmpty()
    drawHint(canvas)
    if (id != null && r != null) drawCard(canvas, id) else cardHits = listOf()
  }

  // The gamepad's pointer in the game's menus (GamepadControls), drawn here: the game
  // draws none of its own.
  private var padCursor: PointF? = null

  fun gamepadCursor(x: Float, y: Float, shown: Boolean) {
    padCursor = if (shown) PointF(x, y) else null
    invalidate()
  }

  override fun onDraw(canvas: Canvas) {
    if (editing) {
      drawEditor(canvas)
      return
    }
    drawControls(canvas)
    // Over a menu that reaches the keys the counter would cover it as well.
    if (fpsOn && (grabbed || !folded)) drawFps(canvas)
  }

  private fun drawMenuKeys(canvas: Canvas) {
    // The player's own under the launcher's, which take the tap where they overlap.
    for (button in menuKeys) drawButton(canvas, button, button.alpha)
    drawButton(canvas, keyboard, 1f)
    if (options != null) {
      drawButton(canvas, edit, 1f)
      drawButton(canvas, controlsButton, 1f)
    }
    drawButton(canvas, rightClick, 1f)
    drawButton(canvas, shiftClick, 1f)
    drawButton(canvas, pointerKey, 1f)
    if (invitable) drawButton(canvas, invite, 1f)
    if (touring()) {
      val list = arrayListOf(Label(keyboard.rect, name("keyboard"), beside = true))
      if (options != null) {
        list.add(Label(edit.rect, name("edit"), beside = true))
        list.add(Label(controlsButton.rect, name("controls"), beside = true))
      }
      list.add(Label(rightClick.rect, name("rightClick"), beside = true))
      list.add(Label(shiftClick.rect, name("shiftClick"), beside = true))
      list.add(Label(pointerKey.rect, name("pointer"), beside = true))
      if (invitable) list.add(Label(invite.rect, name("invite")))
      drawLabels(canvas, list)
    }
  }

  // The tab that hides the menus' keys: at the screen's very edge, also beside a cut-out,
  // where the margin is wider, at the middle of their column. A camera that sits there moves
  // it below, or above when there is no room.
  private fun placeTab(cutout: DisplayCutout?, middle: Float, gap: Float) {
    val wide = EDGE * dp
    val high = TAB_HIGH * dp
    tab.set(0f, middle - high / 2, wide, middle + high / 2)
    if (cutout == null || Build.VERSION.SDK_INT < 28) return
    val camera = cutout.boundingRects.firstOrNull { it.left < wide && it.top < tab.bottom + gap && it.bottom > tab.top - gap } ?: return
    val below = camera.bottom + gap
    val above = camera.top - gap - high
    if (below + high + gap <= height) tab.offsetTo(0f, below) else if (above >= gap) tab.offsetTo(0f, above)
  }

  // The tab: a key in the margin with an arrow the way the keys go, lit while a switch
  // behind it is on.
  private fun drawTab(canvas: Canvas) {
    val on = !unfolded && (rightClick.on || shiftClick.on || menuKeys.any { it.on })
    drawKey(canvas, tab, null, if (on) ON else IDLE, 1f, TAB_LOOK)
    val cell = max(1f, (1.34f * dp).roundToInt().toFloat())
    val half = cell * TouchIcons.GRID / 2
    cells.color = TEXT
    cells.alpha = (255 * opacity()).roundToInt().coerceIn(0, 255)
    canvas.save()
    canvas.translate((tab.centerX() - half).roundToInt().toFloat(), (tab.centerY() - half).roundToInt().toFloat())
    canvas.scale(cell, cell)
    canvas.drawPath(TouchIcons.path(if (unfolded) "back" else "next"), cells)
    canvas.restore()
    cells.alpha = 255
  }

  private fun drawControls(canvas: Canvas) {
    if (!grabbed) {
      if (folded) drawTab(canvas)
      // Over a menu they are not see-through: its words would show between their strips.
      solid = folded
      if (menuKeysShown) drawMenuKeys(canvas)
      solid = false
      // The gamepad's pointer and the finger's arrow, in the shape the game asks for.
      padCursor?.let { at -> PointerArt.draw(canvas, arrowShape, at.x, at.y, pointer.size, dp) }
      if (padCursor == null && arrowOn()) PointerArt.draw(canvas, arrowShape, arrowX, arrowY, pointer.size, dp)
      drawMenuSaid(canvas)
      return
    }
    if (desk) return
    drawPlay(canvas)
    // The state's button says its name for a few seconds each time it comes.
    val downNamed = down.visible && SystemClock.uptimeMillis() - downSince < DOWN_NAMED_MS
    if (captionsOn) {
      drawCaptions(canvas, playButtons)
    } else if (touring() || downNamed) {
      val list = ArrayList<Label>()
      val touring = touring()
      for (button in playButtons) {
        if (!button.visible || button in tray || button in modsIn || button in ownKeys) continue
        if (touring || button === down) list.add(Label(button.rect, name(idOf(button))))
      }
      if (touring && trayOpen) for (button in tray) list.add(Label(button.rect, name(trayIds.getValue(button))))
      if (touring && !padHidden) list.add(Label(pad, name("pad")))
      drawLabels(canvas, list)
    }
    // The pictures of mods alone do not say what they are: the open row has its words always.
    if (modsOpen && !captionsOn) drawCaptions(canvas, modsIn)
  }

  // ----- the first-run questions -----

  // The first time a phone is in a world with no layout of the installation's own and none
  // for all: three questions as pictures (what to walk with, for which hand, how large the
  // buttons), then the game. Asked once on the phone, however it is closed.
  private var wizard: GameWindow? = null

  private fun maybeWizard() {
    if (wizard != null || editing || options == null || tours.getBoolean(WIZARD, false)) return
    val dir = options?.parentFile
    if (dir != null && File(dir, TouchLayout.FILE).exists()) return
    if (TouchLayout.forAll(context).exists()) return
    post { openWizard() }
  }

  // The layout the answers make: the ready one they are, when they are one.
  private fun answered(scheme: String, left: Boolean, size: Float): TouchLayout {
    val custom = TouchLayout()
    custom.scheme = scheme
    custom.leftHanded = left
    if (size != 1f) for (id in TouchLayout.IDS) custom.places[id] = TouchLayout.Place(Float.NaN, Float.NaN, size, false)
    val usual = scheme == TouchLayout.JOYSTICK
    custom.preset =
      when {
        usual && !left && size == 1f -> 0
        usual && left && size == 1f -> 6
        usual && !left && size == WIZARD_SIZES[2] -> 4
        else -> -1
      }
    return if (custom.preset >= 0) TouchLayout.preset(custom.preset) else custom
  }

  private fun openWizard() {
    if (wizard != null || editing || !grabbed || options == null) return
    tours.edit().putBoolean(WIZARD, true).apply()
    var step = 0
    var scheme = TouchLayout.JOYSTICK
    var left = false
    var size = 1f
    var kept = false
    val window = GameWindow(context, words.wizardMove)
    // Asked once: a stray tap beside it must not skip the questions.
    window.dialog.setCanceledOnTouchOutside(false)
    wizard = window
    val pips = GamePips(context, 3)
    window.head.addView(pips)
    fun build() {
      window.body.removeAllViews()
      window.footStart.removeAllViews()
      window.footEnd.removeAllViews()
      pips.at = step
      window.title.text = when (step) { 0 -> words.wizardMove; 1 -> words.wizardHand; else -> words.wizardSize }
      val row = GameUi.row(context, 14f)
      val answers: List<Pair<TouchLayout, String>> =
        when (step) {
          0 -> TouchLayout.SCHEMES.mapIndexed { i, one -> answered(one, left, size) to words.schemes.getOrElse(i) { one } }
          1 -> listOf(answered(scheme, false, size) to words.rightHanded, answered(scheme, true, size) to words.leftHanded)
          else -> WIZARD_SIZES.mapIndexed { i, one -> answered(scheme, left, one) to words.sizes.getOrElse(i) { "" } }
        }
      val now = when (step) { 0 -> TouchLayout.SCHEMES.indexOf(scheme); 1 -> if (left) 1 else 0; else -> WIZARD_SIZES.indexOfFirst { it == size } }
      val choices = answers.map { (layout, word) -> GameChoice(context, GamePreview(context, picture(layout), 232f), word) }
      choices.forEachIndexed { i, choice ->
        choice.chosen = i == now
        choice.setOnClickListener {
          when (step) {
            0 -> scheme = TouchLayout.SCHEMES[i]
            1 -> left = i == 1
            else -> size = WIZARD_SIZES[i]
          }
          choices.forEachIndexed { j, other -> other.chosen = i == j }
        }
        row.addView(choice, GameUi.weighted())
      }
      window.body.addView(row, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
      val back = if (step == 0) GameButton(context, words.skip, null) else GameButton(context, words.back, "back")
      back.setOnClickListener {
        if (step == 0) {
          window.dialog.cancel()
        } else {
          step--
          build()
        }
      }
      window.footStart.addView(back)
      val next = if (step < 2) GameButton(context, words.next, "next", ok = true) else GameButton(context, words.play, "check", ok = true)
      next.setOnClickListener {
        if (step < 2) {
          step++
          build()
        } else {
          kept = true
          keepLayout(answered(scheme, left, size))
          window.dismiss()
        }
      }
      window.footEnd.addView(next)
      saidWhere(next, "wizardNext")
      Log.i(TAG, "touch controls: wizard ${step + 1}")
    }
    build()
    window.dialog.setOnDismissListener {
      wizard = null
      Log.i(TAG, "touch controls: wizard closed, ${if (kept) "kept" else "skipped"}")
      // The game paused when the window took the focus: back to the world.
      postDelayed(
        {
          if (wizard == null && !editing && !game.grabbed()) {
            key(KeyEvent.KEYCODE_ESCAPE, true)
            key(KeyEvent.KEYCODE_ESCAPE, false)
          }
        },
        400,
      )
    }
    window.show()
  }

  // ----- what each control does -----

  // The first few times in the world and in the menus (TOURS each), every control says
  // what it does beside it for a few seconds.
  private val tours = context.getSharedPreferences(TOUR_PREFS, Context.MODE_PRIVATE)
  private var tourUntil = 0L

  // ----- the controls' names in the world -----

  // In the first TOURS games every control in the world has its name under it, in the
  // game's own look; then they go by themselves. The switch in "Controls" keeps them on or
  // off for good.
  private var captionsOn = false

  init {
    if (tours.contains(CAPTIONS_KEY)) {
      captionsOn = tours.getBoolean(CAPTIONS_KEY, false)
    } else {
      val games = tours.getInt(GAMES_KEY, 0)
      captionsOn = games < TOURS
      // Drawn for the launcher it is no game played.
      if (captionsOn && !alone) tours.edit().putInt(GAMES_KEY, games + 1).apply()
    }
  }

  private fun setCaptions(on: Boolean) {
    captionsOn = on
    tours.edit().putBoolean(CAPTIONS_KEY, on).apply()
    invalidate()
  }

  private val captionText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    textAlign = Paint.Align.CENTER
    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    color = Color.WHITE
  }

  // Each shown control's name under it, or over it where another control or the screen's
  // foot is under it (jump stands right over sneak), in small white letters with a dark
  // shadow; a long name gets smaller letters to stay near its control.
  private fun drawCaptions(canvas: Canvas, named: List<Button>) {
    val list = ArrayList<Pair<RectF, String>>()
    val shown = ArrayList<RectF>()
    for (button in playButtons) {
      if (!button.visible) continue
      shown.add(button.rect)
      if (button in ownKeys || button !in named) continue
      list.add(button.rect to name(trayIds[button] ?: idOf(button)))
    }
    if (!padHidden) {
      if (captionsOn) list.add(pad to name("pad"))
      shown.add(pad)
    }
    val size = 10 * dp
    captionText.setShadowLayer(2 * dp, 0f, dp, Color.argb(220, 0, 0, 0))
    for ((r, word) in list) {
      captionText.textSize = size
      val most = max(r.width() * 1.5f, 56 * dp)
      val wide = captionText.measureText(word)
      if (wide > most) captionText.textSize = max(7 * dp, size * most / wide)
      val half = min(wide, most) / 2
      val x = r.centerX().coerceIn(half, max(half, width - half))
      val under = r.bottom + 2 * dp - captionText.ascent()
      val over = r.top - 2 * dp - captionText.descent()
      val clear = { base: Float ->
        val box =
          RectF(x - half, base + captionText.ascent(), x + half, base + captionText.descent())
        box.top >= 0 && box.bottom <= height && shown.none { it !== r && RectF.intersects(it, box) }
      }
      val y =
        when {
          clear(under) -> under
          clear(over) -> over
          under + captionText.descent() <= height -> under
          else -> over
        }
      canvas.drawText(word, x, y, captionText)
    }
  }

  // ----- the FPS counter -----

  // Off until the player turns it on in "Controls"; kept on the phone for every
  // installation and never in a layout's code.
  private var fpsOn = tours.getBoolean(FPS_KEY, false)
  private val fps = FpsOverlay(context, dp)
  private val fpsTick =
    object : Runnable {
      override fun run() {
        if (!fpsOn) return
        fps.meter.sample()
        invalidate()
        postDelayed(this, 1000)
      }
    }

  private fun startFps() {
    removeCallbacks(fpsTick)
    post(fpsTick)
  }

  private fun setFps(on: Boolean) {
    fpsOn = on
    tours.edit().putBoolean(FPS_KEY, on).apply()
    fps.open = false
    if (on) startFps() else removeCallbacks(fpsTick)
    onLayout?.invoke(usedWord())
    invalidate()
  }

  // The layout's two words for the anonymous counts, and `fps` while the counter is on.
  private fun usedWord(): String = layout.word() + if (fpsOn) " fps" else ""

  // Where the line goes. In the world: beside the pause key on the side of the screen's
  // middle, past any control in the way (the top row's keys, wherever the player put
  // them). In the menus: above their column of keys.
  private fun placeFps() {
    val w = fps.width(words)
    val h = fps.height()
    val gap = 10 * dp
    if (!grabbed) {
      val left = shiftClick.rect.left
      val bottom = shiftClick.rect.top - 8 * dp
      fps.plate.set(left, bottom - h, left + w, bottom)
      return
    }
    val r = pause.rect
    val toRight = r.centerX() < width / 2f
    var x = if (toRight) r.right + gap else r.left - gap - w
    val y = r.centerY() - h / 2
    val shown = playButtons.filter { it.visible }
    for (step in 0 until 16) {
      fps.plate.set(x, y, x + w, y + h)
      val inWay = shown.firstOrNull { RectF.intersects(it.rect, fps.plate) } ?: break
      x = if (toRight) inWay.rect.right + gap else inWay.rect.left - gap - w
    }
    if (fps.plate.right > safe.right) fps.plate.offset(safe.right - fps.plate.right, 0f)
    if (fps.plate.left < safe.left) fps.plate.offset(safe.left - fps.plate.left, 0f)
  }

  private fun drawFps(canvas: Canvas) {
    placeFps()
    val rtl = layoutDirection == LAYOUT_DIRECTION_RTL
    fps.drawLine(canvas, words, opacity(), rtl)
    if (!fps.open) return
    val onRight = fps.plate.centerX() > width / 2f
    val top = max(fps.plate.bottom, if (grabbed) pause.rect.bottom else fps.plate.bottom) + 8 * dp
    val canLower = onFramePercent != null && framePercent > GameFrame.LEAST
    fps.placePanel(words, safe, onRight, top, canLower, rtl)
    fps.drawPanel(canvas, words, rtl)
  }

  // A finger on the counter opens or closes its panel; on «Lower resolution» it takes the
  // game's frame 10 points smaller; anywhere else on the open panel it does nothing.
  private fun fpsTouched(x: Float, y: Float): Boolean {
    if (fps.open && fps.lowerShown && fps.lower.contains(x, y)) {
      val set = onFramePercent ?: return true
      set(max(GameFrame.LEAST, framePercent - 2 * GameFrame.STEP))
      fps.meter.sample()
      invalidate()
      return true
    }
    if (fps.open && fps.panel.contains(x, y)) return true
    // At least a finger's height to take it.
    val reach = RectF(fps.plate)
    val more = max(0f, TOUCH * dp - reach.height()) / 2
    reach.inset(0f, -more)
    if (!reach.contains(x, y)) return false
    fps.open = !fps.open
    if (fps.open) fps.meter.sample()
    invalidate()
    return true
  }

  private fun startTour(world: Boolean) {
    tourUntil = 0L
    if (options == null || editing) return
    val key = if (world) "world" else "menus"
    val seen = tours.getInt(key, 0)
    if (seen >= TOURS) return
    tours.edit().putInt(key, seen + 1).apply()
    tourUntil = SystemClock.uptimeMillis() + TOUR_MS
    postInvalidateDelayed(TOUR_MS + 100)
  }

  private fun touring() = SystemClock.uptimeMillis() < tourUntil

  private fun name(id: String): String =
    modButtons.firstOrNull { it.id == id }?.label ?: words.names[id] ?: TouchWords.NAMES[id] ?: id

  private val labelText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    textAlign = Paint.Align.CENTER
    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    color = TEXT
  }
  private val placedLabels = ArrayList<RectF>()

  // A control's word: below it (above one in the screen's lower half), or beside it, on
  // the side of the screen's middle, for the menus' column along the edge.
  private class Label(val rect: RectF, val word: String, val beside: Boolean = false)

  // Each word in a dark label by its control; a label that would cover another goes one
  // or two rows further, with a line to its control.
  private fun drawLabels(canvas: Canvas, list: List<Label>) {
    placedLabels.clear()
    labelText.textSize = 11 * dp
    val h = 20 * dp
    val inner = 6 * dp
    val gap = 4 * dp
    for (label in list) {
      val r = label.rect
      val word = label.word
      val w = labelText.measureText(word) + 2 * inner
      val box = RectF()
      if (label.beside) {
        val x = if (r.centerX() < width / 2f) r.right + gap else r.left - gap - w
        box.set(x, r.centerY() - h / 2, x + w, r.centerY() + h / 2)
        placedLabels.add(RectF(box))
        fill.color = LABEL
        canvas.drawRoundRect(box, 4 * dp, 4 * dp, fill)
        canvas.drawText(word, box.centerX(), box.centerY() - (labelText.ascent() + labelText.descent()) / 2, labelText)
        continue
      }
      val below = r.centerY() < height / 2f
      val x = (r.centerX() - w / 2).coerceIn(0f, max(0f, width - w))
      var lane = 0
      while (true) {
        val y = if (below) r.bottom + gap + lane * (h + gap) else r.top - gap - h - lane * (h + gap)
        box.set(x, y, x + w, y + h)
        if (lane >= 2 || placedLabels.none { RectF.intersects(it, box) }) break
        lane++
      }
      placedLabels.add(RectF(box))
      if (lane > 0) {
        stroke.color = BORDER
        stroke.strokeWidth = dp
        canvas.drawLine(r.centerX(), if (below) r.bottom else r.top, r.centerX(), if (below) box.top else box.bottom, stroke)
      }
      fill.color = LABEL
      canvas.drawRoundRect(box, 4 * dp, 4 * dp, fill)
      canvas.drawText(word, box.centerX(), box.centerY() - (labelText.ascent() + labelText.descent()) / 2, labelText)
    }
  }

  // The play controls: the pad, the buttons and the player's own keys. In the editor the
  // hidden ones are drawn too, faint.
  private fun drawPlay(canvas: Canvas, dimHidden: Boolean = false) {
    if (!padHidden || dimHidden) {
      val dim = padAlpha * if (padHidden) HIDDEN else 1f
      if (cross()) drawPad(canvas, dim) else drawStick(canvas, dim)
    }
    for (button in playButtons) {
      val alpha = button.alpha * if (button === gyroButton && !gyro.settings.on) GYRO_OFF else 1f
      if (button.visible) drawButton(canvas, button, alpha)
      else if (dimHidden) drawButton(canvas, button, HIDDEN * alpha)
    }
  }

  // The pad's cells: the four ways and sneaking in the middle; while forward or back is
  // held, the two corners on that side for going aslant.
  private fun drawPad(canvas: Canvas, dim: Float) {
    val gap = 10 * dp * (pad.width() / (PAD * dp))
    val cell = (pad.width() - 2 * gap) / 3
    val step = cell + gap
    val r = RectF()
    fun cellAt(col: Int, row: Int): RectF {
      r.set(pad.left + col * step, pad.top + row * step, pad.left + col * step + cell, pad.top + row * step + cell)
      return r
    }
    fun held(bits: Int) = (padKeys and bits) == bits
    drawKey(canvas, cellAt(1, 0), DPAD_UP, if (held(PAD_UP)) PRESSED else IDLE, dim)
    drawKey(canvas, cellAt(0, 1), DPAD_LEFT, if (held(PAD_LEFT)) PRESSED else IDLE, dim)
    drawKey(canvas, cellAt(2, 1), DPAD_RIGHT, if (held(PAD_RIGHT)) PRESSED else IDLE, dim)
    drawKey(canvas, cellAt(1, 2), DPAD_DOWN, if (held(PAD_DOWN)) PRESSED else IDLE, dim)
    drawKey(canvas, sneak, SNEAK_ICON, if (sneaking) ON else IDLE, dim)
    if (held(PAD_UP)) {
      drawKey(canvas, cellAt(0, 0), DPAD_UP_LEFT, if (held(PAD_UP or PAD_LEFT)) PRESSED else IDLE, dim)
      drawKey(canvas, cellAt(2, 0), DPAD_UP_RIGHT, if (held(PAD_UP or PAD_RIGHT)) PRESSED else IDLE, dim)
    }
    if (held(PAD_DOWN)) {
      drawKey(canvas, cellAt(0, 2), DPAD_DOWN_LEFT, if (held(PAD_DOWN or PAD_LEFT)) PRESSED else IDLE, dim)
      drawKey(canvas, cellAt(2, 2), DPAD_DOWN_RIGHT, if (held(PAD_DOWN or PAD_RIGHT)) PRESSED else IDLE, dim)
    }
  }

  // The joystick (variant B): a faint base with cut corners and a dark outline, the
  // knob a key of its own, and a short accent line along the top where the finger goes
  // to sprint, bright while it does.
  private fun drawStick(canvas: Canvas, dim: Float) {
    val k = pad.width() / (STICK * dp)
    val alpha = (255 * opacity() * dim).roundToInt().coerceIn(0, 255)
    if (alpha == 0) return
    val layer = canvas.saveLayerAlpha(pad.left - 2 * dp, pad.top - 2 * dp, pad.right + 2 * dp, pad.bottom + 2 * dp, alpha)
    outline(pad, 5 * dp * k, dp)
    fill.color = STICK_BASE
    canvas.drawPath(shape, fill)
    edge.color = BLOCK
    edge.strokeWidth = 2 * dp
    canvas.drawPath(shape, edge)
    edge.strokeWidth = dp
    stroke.color = if (edgeSprint) ACCENT_SOLID else SPRINT_MARK
    stroke.strokeWidth = (if (edgeSprint) 3 else 2) * dp
    canvas.drawLine(pad.centerX() - 12 * dp * k, pad.top + 4 * dp * k, pad.centerX() + 12 * dp * k, pad.top + 4 * dp * k, stroke)
    canvas.restoreToCount(layer)
    val half = KNOB * dp * k / 2
    val cx = pad.centerX() + knob.x
    val cy = pad.centerY() + knob.y
    val r = RectF(cx - half, cy - half, cx + half, cy + half)
    drawKey(canvas, r, null, IDLE, dim)
  }

  private fun drawButton(canvas: Canvas, button: Button, dim: Float) {
    val state = if (button.pressed) PRESSED else if (button.on) ON else IDLE
    drawKey(canvas, button.rect, button.icon, state, dim)
    if (button.icon != null) return
    button.picture?.let {
      drawPicture(canvas, button.rect, it, state, dim)
      return
    }
    // A key of the player's own: its name on the button.
    val sink = if (state == PRESSED) 3 * dp * button.rect.height() / (MAIN * dp) else 0f
    text.color = if (state == PRESSED) ON_ACCENT else TEXT
    text.alpha = (255 * opacity() * dim).roundToInt()
    text.typeface = Typeface.DEFAULT_BOLD
    // As large as fits: a long name («Wheel up») goes on two lines rather than shrink.
    val room = button.rect.width() * 0.86f
    val most = min(button.rect.height() * 0.4f, 18 * dp)
    text.textSize = most
    val wide = text.measureText(button.label)
    val lines = if (wide > room) twoLines(button.label, text) else listOf(button.label)
    if (lines.size > 1) {
      text.textSize = most * 0.8f
      text.textSize = min(text.textSize, text.textSize * room / max(1f, lines.maxOf { text.measureText(it) }))
      val step = text.fontSpacing * 0.95f
      val middle = button.rect.centerY() + sink - (text.ascent() + text.descent()) / 2
      canvas.drawText(lines[0], button.rect.centerX(), middle - step / 2, text)
      canvas.drawText(lines[1], button.rect.centerX(), middle + step / 2, text)
    } else {
      if (wide > room) text.textSize = most * room / wide
      canvas.drawText(button.label, button.rect.centerX(), button.rect.centerY() + sink - (text.ascent() + text.descent()) / 2, text)
    }
    text.typeface = Typeface.DEFAULT
    text.alpha = 255
  }

  // A mod's own picture on its key, as large as the design has it.
  private fun drawPicture(canvas: Canvas, r: RectF, picture: Bitmap, state: Int, dim: Float) {
    val half = r.height() * KeyFace.PICTURE / 2
    val sink = if (state == PRESSED) 3 * dp * r.height() / (MAIN * dp) else 0f
    pictures.alpha = (255 * PICTURE_SEEN * min(1f, dim * opacity() / USUAL_OPACITY)).roundToInt().coerceIn(0, 255)
    canvas.drawBitmap(picture, null, RectF(r.centerX() - half, r.centerY() + sink - half, r.centerX() + half, r.centerY() + sink + half), pictures)
  }

  private val pictures = Paint(Paint.FILTER_BITMAP_FLAG)

  // How see-through the controls are: the design's 70 %, times the player's choice.
  private fun opacity(): Float = if (solid) 1f else USUAL_OPACITY * current().opacity

  // The menus' keys brought out over a menu that reaches them.
  private var solid = false

  // The cut-corner outline of a key, `inset` in from its rect, into `shape`.
  private fun outline(r: RectF, corner: Float, inset: Float, top: Float = r.top) {
    val l = r.left + inset
    val t = top + inset
    val rt = r.right - inset
    val b = r.bottom - inset
    shape.reset()
    shape.moveTo(l + corner, t)
    shape.lineTo(rt - corner, t)
    shape.lineTo(rt, t + corner)
    shape.lineTo(rt, b - corner)
    shape.lineTo(rt - corner, b)
    shape.lineTo(l + corner, b)
    shape.lineTo(l, b - corner)
    shape.lineTo(l, t + corner)
    shape.close()
  }

  // One key in the «Game» look (variant B): a stone face with cut corners, a dark
  // outline, a light strip along the top and a dark one along the bottom like a block's
  // edges. Pressed it sinks and turns the accent; on (a toggle) it is dark green with a
  // mark in its corner. The whole key is see-through as one, as the player chose.
  private fun drawKey(canvas: Canvas, r: RectF, icon: Path?, state: Int, dim: Float, look: Float = 1f) {
    val k = min(r.width(), r.height()) / (MAIN * dp) * look
    val alpha = (255 * opacity() * dim).roundToInt().coerceIn(0, 255)
    if (alpha == 0) return
    val layer = canvas.saveLayerAlpha(r.left - 2 * dp, r.top - 2 * dp, r.right + 2 * dp, r.bottom + 2 * dp, alpha)
    val corner = 4 * dp * k
    val half = dp
    val inner = 2.48f * dp * k
    outline(r, corner, half)
    fill.color = if (state == ON) ON_FACE else FACE
    canvas.drawPath(shape, fill)
    edge.color = if (state == ON) ACCENT_SOLID else BLOCK
    edge.strokeWidth = 2 * dp
    canvas.drawPath(shape, edge)
    edge.strokeWidth = dp
    fill.color = LIGHT_EDGE
    canvas.drawRect(r.left + inner, r.top + half, r.right - inner, r.top + half + 3 * dp * k, fill)
    fill.color = BLOCK
    canvas.drawRect(r.left + inner, r.bottom - half - 4 * dp * k, r.right - inner, r.bottom - half, fill)
    var sink = 0f
    var iconColor = TEXT
    if (state == PRESSED) {
      sink = 3 * dp * k
      outline(r, corner, half, r.top + sink)
      fill.color = ACCENT_SOLID
      canvas.drawPath(shape, fill)
      edge.color = ACCENT_SOLID
      edge.strokeWidth = 2 * dp
      canvas.drawPath(shape, edge)
      edge.strokeWidth = dp
      fill.color = PRESSED_EDGE
      canvas.drawRect(r.left + inner, r.bottom - half - dp * k, r.right - inner, r.bottom - half, fill)
      iconColor = ON_ACCENT
    }
    if (state == ON) {
      fill.color = ACCENT_SOLID
      val m = 6 * dp * k
      canvas.drawRect(r.right - 14 * dp * k, r.top + 7 * dp * k, r.right - 14 * dp * k + m, r.top + 7 * dp * k + m, fill)
    }
    if (icon != null) drawIcon(canvas, r, icon, iconColor, sink)
    canvas.restoreToCount(layer)
  }

  // The icon in the middle of the key, half its size, each of its 16 cells a whole number
  // of the screen's pixels so it stays sharp.
  private fun drawIcon(canvas: Canvas, r: RectF, icon: Path, color: Int, sink: Float) {
    val want = min(r.width(), r.height()) * 0.5f
    val cell = max(1f, floor(want / TouchIcons.GRID))
    val size = cell * TouchIcons.GRID
    cells.color = color
    canvas.save()
    canvas.translate((r.centerX() - size / 2).roundToInt().toFloat(), (r.centerY() - size / 2 + sink).roundToInt().toFloat())
    canvas.scale(cell, cell)
    canvas.drawPath(icon, cells)
    canvas.restore()
  }

  // The keyboard for the game's text fields: chat, signs, books, names. The game reads
  // keys and characters, so the keyboard sends those and keeps no text of its own. The
  // view is a text field only while the player has asked for the keyboard: a keyboard app
  // bound to it gets a hardware keyboard's keys first, and some (Honor's) keep them as
  // text, so the game would never see the key itself.
  private var typing = false
  private var keyboardSeen = false

  override fun onCheckIsTextEditor() = typing

  override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection? {
    if (!typing) return null
    outAttrs.inputType = InputType.TYPE_NULL
    outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_FULLSCREEN or EditorInfo.IME_FLAG_NO_EXTRACT_UI
    return object : BaseInputConnection(this, false) {
      override fun commitText(text: CharSequence?, newCursorPosition: Int): Boolean {
        text?.codePoints()?.limit(256)?.forEach { game.text(it) }
        return true
      }

      override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
        repeat(beforeLength.coerceIn(0, 64)) {
          key(KeyEvent.KEYCODE_DEL, true)
          key(KeyEvent.KEYCODE_DEL, false)
        }
        return true
      }

      override fun performEditorAction(actionCode: Int): Boolean {
        key(KeyEvent.KEYCODE_ENTER, true)
        key(KeyEvent.KEYCODE_ENTER, false)
        return true
      }
    }
  }

  private fun keyboardShown() =
    ViewCompat.getRootWindowInsets(this)?.isVisible(WindowInsetsCompat.Type.ime()) == true

  private fun toggleKeyboard() = if (keyboardShown()) hideKeyboard() else showKeyboard()

  private fun showKeyboard() {
    val input = context.getSystemService(InputMethodManager::class.java) ?: return
    typing = true
    keyboardSeen = false
    requestFocus()
    input.restartInput(this)
    input.showSoftInput(this, 0)
  }

  private fun hideKeyboard() {
    context.getSystemService(InputMethodManager::class.java)?.hideSoftInputFromWindow(windowToken, 0)
    stopTyping()
  }

  private fun stopTyping() {
    if (!typing) return
    typing = false
    keyboardSeen = false
    context.getSystemService(InputMethodManager::class.java)?.restartInput(this)
  }

  private companion object {
    const val TAG = "game"
    const val TAP = 0
    const val HOLD = 1
    const val TOGGLE = 2
    // A mouse button (its number is the button's key): the middle one picks a block.
    const val MOUSE = 3
    // The gyroscope's button: a tap shorter than GYRO_TAP_MS turns it on or off, a hold
    // pauses it; off, the button is drawn at GYRO_OFF.
    const val GYRO = 4
    const val GYRO_TAP_MS = 300L
    const val GYRO_OFF = 0.5f
    // Mods' buttons: how many are by themselves, how many across the row of the
    // others, and how well a mod's picture is seen on its key.
    const val MODS_ALONE = 2
    const val MODS_ACROSS = 6
    const val PICTURE_SEEN = 0.92f
    // The tab of the menus' keys, in dp: its height, how far beside it a finger still takes
    // it (less over a menu that says nothing of itself), and its edges beside a key's of
    // the same width.
    const val TAB_HIGH = 52f
    const val TAB_REACH = 34f
    const val TAB_REACH_BLIND = 14f
    const val TAB_LOOK = 1.7f
    // The words of the skins mod's state file (stage 4).
    val STATES = setOf("water", "fly", "ride", "mob")
    const val DOWN_NAMED_MS = 3000L
    // How far a finger may move and still tap, and how long it holds to hit.
    const val SLOP = 10f

    const val PAD_UP = 1
    const val PAD_DOWN = 2
    const val PAD_LEFT = 4
    const val PAD_RIGHT = 8
    val PAD_KEYS = listOf(
      PAD_UP to KeyEvent.KEYCODE_W,
      PAD_DOWN to KeyEvent.KEYCODE_S,
      PAD_LEFT to KeyEvent.KEYCODE_A,
      PAD_RIGHT to KeyEvent.KEYCODE_D,
    )
    // By the angle from the pad's middle, from pointing right, a quarter of a turn
    // clockwise each (the screen's y goes down).
    val SECTORS = intArrayOf(
      PAD_RIGHT,
      PAD_DOWN or PAD_RIGHT,
      PAD_DOWN,
      PAD_DOWN or PAD_LEFT,
      PAD_LEFT,
      PAD_UP or PAD_LEFT,
      PAD_UP,
      PAD_UP or PAD_RIGHT,
    )

    // "Workbench", dark, for the editor's chips and the gamepad's pointer.
    val BORDER = Color.argb(90, 0xe6, 0xef, 0xe9)
    val TEXT = Color.rgb(0xe6, 0xef, 0xe9)
    val SURFACE_SOLID = Color.rgb(0x16, 0x21, 0x1b)
    val ACCENT_SOLID = Color.rgb(0x3d, 0xd6, 0x8c)
    val ON_ACCENT = Color.rgb(0x0e, 0x2a, 0x1e)

    // The «Game» keys (variant B): stone, a block's outline and its light edge.
    val FACE = Color.argb(250, 0x43, 0x58, 0x4b)
    val ON_FACE = Color.argb(245, 0x1a, 0x3a, 0x2a)
    val BLOCK = Color.rgb(0x0b, 0x12, 0x0e)
    val LIGHT_EDGE = Color.argb(224, 0xb8, 0xc7, 0xb6)
    val PRESSED_EDGE = Color.argb(204, 0x0e, 0x2a, 0x1e)
    const val USUAL_OPACITY = 0.7f
    // The joystick's base (#16211B at 22 %) and its sprint mark (the accent at 80 %).
    val STICK_BASE = Color.argb(56, 0x16, 0x21, 0x1b)
    val SPRINT_MARK = Color.argb(204, 0x3d, 0xd6, 0x8c)
    // The labels saying what each control does: a dark pill.
    val LABEL = Color.argb(240, 0x16, 0x21, 0x1b)
    const val TOUR_PREFS = "touch-controls"
    const val CAPTIONS_KEY = "captions"
    const val GAMES_KEY = "games"
    // The FPS counter's switch, in the same preferences.
    const val FPS_KEY = "showFps"
    // The editor: how near another control's middle a dragged one lines up
    // with it, in dp; how many changes undo keeps; how long a control slides back; the room
    // kept round the crosshair; the card's width; the three ways a control is seen.
    const val SNAP = 8f
    const val UNDOS = 30
    const val SLIDE_MS = 180L
    const val CROSS_CLEAR = 40f
    const val CARD = 200f
    // A key of the player's own: a wider card of two columns.
    const val KEY_CARD = 500f
    val SEEN = floatArrayOf(1f, 0.65f, 0.35f)
    val MUTED = Color.rgb(0x9d, 0xb3, 0xa6)
    val DANGER = Color.rgb(0xf0, 0x8a, 0x7a)
    val DANGER_ZONE = Color.argb(46, 0xf0, 0x8a, 0x7a)
    const val TOURS = 3
    // The first-run questions, asked once on a phone, and their three button sizes.
    const val WIZARD = "wizard"
    val WIZARD_SIZES = floatArrayOf(0.85f, 1f, 1.3f)
    const val TOUR_MS = 8000L
    // How faint a hidden control is in the editor.
    const val HIDDEN = 0.35f

    // A key's states.
    const val IDLE = 0
    const val PRESSED = 1
    const val ON = 2

    // Sizes in dp: the main keys, the small ones along the top and by the hotbar,
    // the pad, the least a finger takes, and the margin from the screen's edges.
    const val MAIN = 50f
    const val SMALL = 34f
    const val PAD = 150f
    // The joystick's base and knob, how far the knob leans before it walks, and the attack
    // button of the crosshair scheme, a little larger than the rest.
    const val STICK = 124f
    const val KNOB = 52f
    const val STICK_DEAD = 0.3f
    const val ATTACK = 56f
    const val TOUCH = 44f
    const val EDGE = 14f

    val SNEAK_ICON = TouchIcons.path("sneak")
    val DPAD_UP = TouchIcons.path("dpad-up")
    val DPAD_DOWN = TouchIcons.path("dpad-down")
    val DPAD_LEFT = TouchIcons.path("dpad-left")
    val DPAD_RIGHT = TouchIcons.path("dpad-right")
    val DPAD_UP_LEFT = TouchIcons.path("dpad-up-left")
    val DPAD_UP_RIGHT = TouchIcons.path("dpad-up-right")
    val DPAD_DOWN_LEFT = TouchIcons.path("dpad-down-left")
    val DPAD_DOWN_RIGHT = TouchIcons.path("dpad-down-right")
  }
}
