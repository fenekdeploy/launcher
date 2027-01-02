package to.fenek.launcher.game

import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max

// Where the open menu has something to press, as the skins mod says it in the run's `menu`
// file (`Cover.java`): the menus' size in the game's units, the distance between the points it
// asked, and a row of bits for each row of points. A mod's menu that draws itself is unknown.
class MenuCover private constructor(private val line: String, val width: Int, val height: Int, private val step: Int, private val rows: List<BooleanArray>) {
  val unknown get() = rows.isEmpty()

  override fun equals(other: Any?) = other is MenuCover && other.line == line

  override fun hashCode() = line.hashCode()

  // Whether the menu has something inside a rectangle of a view `across` by `down`.
  fun hits(left: Float, top: Float, right: Float, bottom: Float, across: Float, down: Float): Boolean {
    if (unknown || across <= 0f || down <= 0f) return false
    val x = width / across / step
    val y = height / down / step
    for (row in inside(top * y, bottom * y, rows.size)) {
      val bits = rows[row]
      for (col in inside(left * x, right * x, bits.size)) if (bits[col]) return true
    }
    return false
  }

  // The points between two places counted in steps: the first point is at a half.
  private fun inside(from: Float, to: Float, count: Int): IntRange =
    max(0, ceil(from - 0.5f).toInt())..minOf(count - 1, floor(to - 0.5f).toInt())

  companion object {
    const val MOST_BYTES = 4096
    private const val MOST_SIZE = 100000
    private const val MOST_POINTS = 100

    // The file's line, or null for anything but what the mod writes.
    fun from(said: String): MenuCover? {
      if (said.length > MOST_BYTES) return null
      val line = said.trim()
      val words = line.split(' ')
      if (words.size < 3) return null
      val width = number(words[0]) ?: return null
      val height = number(words[1]) ?: return null
      if (words.size == 3 && words[2] == "?") return MenuCover(line, width, height, 1, emptyList())
      val step = number(words[2]) ?: return null
      val across = max(1, width / step)
      val down = max(1, height / step)
      if (across > MOST_POINTS || down > MOST_POINTS || words.size != 3 + down) return null
      val rows = ArrayList<BooleanArray>(down)
      for (i in 0 until down) {
        val word = words[3 + i]
        if (word.length != (across + 3) / 4 || !word.all { it in '0'..'9' || it in 'a'..'f' }) return null
        rows.add(BooleanArray(across) { word[it / 4].digitToInt(16) shr (3 - it % 4) and 1 == 1 })
      }
      return MenuCover(line, width, height, step, rows)
    }

    private fun number(word: String): Int? =
      if (word.isEmpty() || word.length > 6 || !word.all { it in '0'..'9' }) null else word.toInt().takeIf { it in 1..MOST_SIZE }
  }
}
