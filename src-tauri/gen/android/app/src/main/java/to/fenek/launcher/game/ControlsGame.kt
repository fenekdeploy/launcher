package to.fenek.launcher.game

// What the touch controls ask a game and send it.
interface ControlsGame {
  // Whether the game holds the cursor: the player is in the world.
  fun grabbed(): Boolean

  fun key(code: Int, action: Int, mods: Int)

  fun text(codepoint: Int)

  fun pointer(action: Int, source: Int, button: Int, x: Float, y: Float)

  fun scroll(x: Float, y: Float)

  fun cursorShape(): Int
}

// The game that runs in this process.
object RunningGame : ControlsGame {
  override fun grabbed() = GameHost.grabbed()

  override fun key(code: Int, action: Int, mods: Int) = GameHost.key(code, action, mods)

  override fun text(codepoint: Int) = GameHost.text(codepoint)

  override fun pointer(action: Int, source: Int, button: Int, x: Float, y: Float) = GameHost.pointer(action, source, button, x, y)

  override fun scroll(x: Float, y: Float) = GameHost.scroll(x, y)

  override fun cursorShape() = GameHost.cursorShape()
}

// No game: the controls' editor in the launcher (TouchEditor). GameHost loads the game's
// library when it is first named, so the launcher's process never names it.
object NoGame : ControlsGame {
  override fun grabbed() = false

  override fun key(code: Int, action: Int, mods: Int) = Unit

  override fun text(codepoint: Int) = Unit

  override fun pointer(action: Int, source: Int, button: Int, x: Float, y: Float) = Unit

  override fun scroll(x: Float, y: Float) = Unit

  override fun cursorShape() = PointerArt.ARROW
}
