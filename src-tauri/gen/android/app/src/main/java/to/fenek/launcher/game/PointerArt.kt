package to.fenek.launcher.game

import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.Path
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.max
import kotlin.math.roundToInt

// The arrow in the game's menus: white pixel art with a dark outline on a grid of 16
// by 16, in the shape the game asks for (GameHost.cursorShape), each cell a whole number of
// the screen's pixels so it stays sharp. The point of each shape is where it clicks.
internal object PointerArt {
  const val ARROW = 0
  const val IBEAM = 1
  const val CROSSHAIR = 2
  const val HAND = 3
  const val RESIZE_EW = 4
  const val RESIZE_NS = 5
  const val RESIZE_ALL = 6
  const val NOT_ALLOWED = 7

  private const val GRID = 16
  private val OUTLINE = Color.rgb(0x0b, 0x12, 0x0e)

  private class Shape(val white: Path, val outline: Path, val pointX: Float, val pointY: Float)

  private fun rows(vararg lines: String): List<Pair<Int, Int>> =
    lines.flatMapIndexed { y, line -> line.mapIndexedNotNull { x, c -> if (c == 'o') x to y else null } }

  private val arrow =
    rows(
      "",
      ".o",
      ".oo",
      ".ooo",
      ".oooo",
      ".ooooo",
      ".oooooo",
      ".ooooooo",
      ".oooooooo",
      ".ooooo",
      ".oo.oo",
      ".o...oo",
      ".....oo",
      "......oo",
      "......oo",
    )
  private val hand =
    rows(
      "",
      "....oo",
      "....oo",
      "....oo",
      "....oo",
      "....oo.oo",
      "..o.oooooo.o",
      ".ooooooooooo",
      ".ooooooooooo",
      "..oooooooooo",
      "...ooooooooo",
      "...oooooooo",
      "....ooooooo",
      "....ooooooo",
    )
  private val ibeam = rows("", "....ooo.ooo", *Array(12) { ".......o" }, "....ooo.ooo")
  private val crosshair = (1 until 15).filter { it < 6 || it > 8 }.flatMap { listOf(7 to it, it to 7) } + (7 to 7)
  private val resizeEw: List<Pair<Int, Int>> = run {
    val cells = (2..13).map { it to 7 }.toMutableList()
    for ((x, h) in listOf(1 to 0, 2 to 1, 3 to 2)) for (y in 7 - h..7 + h) cells += listOf(x to y, 15 - x to y)
    cells
  }
  private val resizeNs = resizeEw.map { (x, y) -> y to x }
  private val notAllowed =
    (0 until GRID).flatMap { y ->
      (0 until GRID).mapNotNull { x ->
        val d = hypot(x - 7.5f, y - 7.5f)
        if ((d > 4.4f && d < 6.6f) || (kotlin.math.abs((x - 7.5f) + (y - 7.5f)) < 1f && d < 5f)) x to y else null
      }
    }

  private fun shape(white: List<Pair<Int, Int>>, pointX: Float, pointY: Float): Shape {
    val set = white.toSet()
    val around = HashSet<Pair<Int, Int>>()
    for ((x, y) in white) for (dy in -1..1) for (dx in -1..1) {
      val cell = x + dx to y + dy
      if (cell !in set && cell.first in 0 until GRID && cell.second in 0 until GRID) around += cell
    }
    fun path(cells: Collection<Pair<Int, Int>>) = Path().apply { for ((x, y) in cells) addRect(x.toFloat(), y.toFloat(), x + 1f, y + 1f, Path.Direction.CW) }
    return Shape(path(set), path(around), pointX, pointY)
  }

  // In the order of GAMEHOST_CURSOR_* (android/game/host/gamehost.h).
  private val SHAPES =
    listOf(
      shape(arrow, 0.5f, 0.5f),
      shape(ibeam, 7.5f, 7.5f),
      shape(crosshair, 7.5f, 7.5f),
      shape(hand, 4.5f, 0.5f),
      shape(resizeEw, 7.5f, 7.5f),
      shape(resizeNs, 7.5f, 7.5f),
      shape(resizeEw + resizeNs, 7.5f, 7.5f),
      shape(notAllowed, 7.5f, 7.5f),
    )

  private val paint = Paint().apply { style = Paint.Style.FILL }

  /** Draws `shape` with its point at `x`, `y`, about `size` dp across. */
  fun draw(canvas: Canvas, shape: Int, x: Float, y: Float, size: Int, dp: Float, alpha: Int = 255) {
    val s = SHAPES.getOrElse(shape) { SHAPES[ARROW] }
    val cell = max(1f, floor(size * dp / GRID))
    canvas.save()
    canvas.translate((x - s.pointX * cell).roundToInt().toFloat(), (y - s.pointY * cell).roundToInt().toFloat())
    canvas.scale(cell, cell)
    paint.color = OUTLINE
    paint.alpha = alpha
    canvas.drawPath(s.outline, paint)
    paint.color = Color.WHITE
    paint.alpha = alpha
    canvas.drawPath(s.white, paint)
    canvas.restore()
  }
}
