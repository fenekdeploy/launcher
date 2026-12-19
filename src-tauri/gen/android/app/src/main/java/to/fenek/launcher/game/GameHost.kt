package to.fenek.launcher.game

import android.view.Surface

// The game host (android/game/host/gamehost.c, stage 3c): starts the game's Java
// runtime in this process and hands it the screen.
object GameHost {
  init {
    System.loadLibrary("gamehost")
  }

  // Starts the game's VM on a thread of its own, once per process: 0 when it runs. The
  // environment is "NAME=value" pairs, of the names the host allows only. A game the
  // launcher started runs in `workingDir` and writes its output and exit code into
  // `runDir` (game.out, game.exit); the lab's check has neither. `logOutput` also puts
  // the output into the system log.
  @JvmStatic
  external fun start(
    javaHome: String,
    environment: Array<String>,
    jvmOptions: Array<String>,
    mainClass: String,
    gameArgs: Array<String>,
    workingDir: String?,
    runDir: String?,
    logOutput: Boolean,
  ): Int

  // The activity's surface, or null once it is gone.
  @JvmStatic external fun setSurface(surface: Surface?)

  // The player's input, queued for the game (android/game/host/gamehost.h).
  // action: 0 down, 1 up, 2 repeat; mods: Android's meta state.
  @JvmStatic external fun key(code: Int, action: Int, mods: Int)

  @JvmStatic external fun text(codepoint: Int)

  // action: 0 down, 1 up, 2 move; source: 0 touch, 1 mouse; button: 0 left, 1 right, 2 middle.
  @JvmStatic external fun pointer(action: Int, source: Int, button: Int, x: Float, y: Float)

  @JvmStatic external fun scroll(x: Float, y: Float)

  // The game's frame against the screen on each side, 0.25 to 1: the game draws a
  // smaller frame and Android stretches it, so the host turns the places above into the
  // frame's. How far a finger moves while the game holds the cursor stays as it is.
  @JvmStatic external fun frame(x: Float, y: Float)

  // How far the picture is lifted over the phone's keyboard, in the screen's pixels: the
  // host moves every place above down by as much (KeyboardLift).
  @JvmStatic external fun lift(pixels: Int)

  // The bottom of an SDL game's text field in the frame's pixels, or -1 when it gave none.
  @JvmStatic external fun textArea(): Int

  @JvmStatic external fun focus(focused: Boolean)

  // The screen's refresh rate the activity asked Android for, in whole hertz, and what the
  // host may do on the game's drawing thread: 1 the frame hint, 2 the big cores.
  @JvmStatic external fun pace(hz: Int, allowed: Int)

  // The game's sound off while its screen is not shown, and on again: `openal` is the
  // engine's libopenal, which the game loaded itself.
  @JvmStatic external fun sound(openal: String, on: Boolean)

  // Whether the game holds the cursor (looking around): the touch controls show the play
  // buttons only then.
  @JvmStatic external fun grabbed(): Boolean

  // The shape the game asked its cursor to take (GAMEHOST_CURSOR_* in gamehost.h, in
  // the order of PointerArt.SHAPES): the arrow in the menus is drawn in it.
  @JvmStatic external fun cursorShape(): Int

  // The gamepad: whether one is connected, its buttons by GLFW's bits and its six axes
  // (android/game/host/gamehost.h).
  @JvmStatic external fun gamepad(connected: Boolean, buttons: Int, axes: FloatArray)

  // Whether the game itself (a controller mod) read the gamepad in the last seconds.
  @JvmStatic external fun gamepadRead(): Boolean

  // The system's clipboard as UTF-8, handed over only when the player pastes (Ctrl+V).
  @JvmStatic external fun paste(text: ByteArray)

  // How many times the game copied, and what it copied last (UTF-8), for the system's
  // clipboard.
  @JvmStatic external fun copies(): Int

  @JvmStatic external fun copied(): ByteArray?

  // The oldest link or folder the game asked to open, or null (GameLinks).
  @JvmStatic external fun takeLink(): String?

  // The last half minute of frames for the FPS counter, oldest first: per quarter
  // second its frames and its longest frame in 0.1 ms, two ints each, the last slice still
  // running. Returns how many slices it filled.
  @JvmStatic external fun frames(out: IntArray): Int

  // The whole run's frames, six ints: begun, shown, not shown (no window, or the screen
  // refused), milliseconds a frame has been on its way (0: none is), whether the game has
  // a window now, and how many windows it has had. Returns how many ints it filled.
  @JvmStatic external fun swaps(out: IntArray): Int

  // Prints the Java stacks of the game's drawing and starting threads onto its output and
  // waits for them, a few seconds at most. False when none came.
  @JvmStatic external fun stacks(): Boolean

  // The player left the game screen for good.
  @JvmStatic external fun close()
}
