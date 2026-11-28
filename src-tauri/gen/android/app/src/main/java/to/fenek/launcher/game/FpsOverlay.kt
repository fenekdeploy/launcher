package to.fenek.launcher.game

import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.DashPathEffect
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.text.Layout
import android.text.StaticLayout
import android.text.TextPaint
import android.text.TextUtils
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

// The FPS counter over the game: one line on
// a dark label, `58 FPS · 1,4 GB`, the memory yellow while the phone is short of it and a
// thermometer while it is hot. A tap opens a panel under it: the last half minute as a
// chart (green from 30 frames a second, yellow from 20, red below), why the game lags in
// one line and, when a smaller frame helps, «Lower resolution». The touch controls say
// where the line goes and pass the taps; this draws them and says what a tap hit.
internal class FpsOverlay(context: Context, private val dp: Float) {
  val meter = FpsMeter(context)
  var open = false
  val plate = RectF()
  val panel = RectF()
  val lower = RectF()
  var lowerShown = false
    private set

  private val text = Paint(Paint.ANTI_ALIAS_FLAG).apply { typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL) }
  private val small = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = GameUi.MUTED }
  private val why = TextPaint(Paint.ANTI_ALIAS_FLAG).apply {
    typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
    color = GameUi.TEXT
  }
  private val keyText = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
    color = GameUi.ON_ACCENT
    textAlign = Paint.Align.CENTER
  }
  private val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
  private val bar = Paint().apply { style = Paint.Style.FILL }
  private val cells = Paint().apply { style = Paint.Style.FILL }
  private val guide = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    style = Paint.Style.STROKE
    color = Color.argb(89, 0xe6, 0xef, 0xe9)
  }
  private val block = BlockDrawable(dp, BlockDrawable.WINDOW)
  private val key = BlockDrawable(dp, BlockDrawable.OK)
  private var whyLayout: StaticLayout? = null
  private var whyWord = ""
  private var whyWidth = 0

  init {
    guide.strokeWidth = dp
    guide.pathEffect = DashPathEffect(floatArrayOf(4 * dp, 3 * dp), 0f)
  }

  private fun memoryWord(words: TouchWords) = "${FpsMeter.gigabytes(meter.bytes, words.decimal)} ${words.gigabytes}"

  private fun fpsWord() = "${meter.fps} FPS"

  /** The line's width now, for the controls to find it a place. */
  fun width(words: TouchWords): Float {
    text.textSize = TEXT_SIZE * dp
    var w = text.measureText(fpsWord()) + text.measureText(memoryWord(words)) + text.measureText(DOT) + 2 * GAP * dp + 2 * PAD * dp
    if (meter.heat > 0) w += (ICON + GAP) * dp
    return w
  }

  /** The line's height. */
  fun height() = HEIGHT * dp

  /** The line, at `plate`, as see-through as the controls are. */
  fun drawLine(canvas: Canvas, words: TouchWords, opacity: Float, rtl: Boolean) {
    fill.color = Color.argb((240 * opacity).roundToInt().coerceIn(60, 240), 0x16, 0x21, 0x1b)
    canvas.drawRoundRect(plate, 4 * dp, 4 * dp, fill)
    text.textSize = TEXT_SIZE * dp
    val y = plate.centerY() - (text.ascent() + text.descent()) / 2
    // The parts in reading order: the frames, the dot, the memory, the thermometer.
    val parts = listOf(fpsWord() to GameUi.TEXT, DOT to GameUi.TEXT, memoryWord(words) to if (meter.lowMemory) WARN else GameUi.TEXT)
    val gap = GAP * dp
    var x = if (rtl) plate.right - PAD * dp else plate.left + PAD * dp
    for ((word, color) in parts) {
      val w = text.measureText(word)
      text.color = color
      canvas.drawText(word, if (rtl) x - w else x, y, text)
      x += if (rtl) -(w + gap) else w + gap
    }
    if (meter.heat > 0) {
      val size = ICON * dp
      iconAt(canvas, if (rtl) x - size / 2 else x + size / 2, plate.centerY(), size, if (meter.heat > 1) GameUi.DANGER else WARN)
    }
  }

  // A pixel icon of about `size` with its middle at (x, y).
  private fun iconAt(canvas: Canvas, x: Float, y: Float, size: Float, color: Int) {
    val cell = max(1f, floor(size / TouchIcons.GRID))
    val whole = cell * TouchIcons.GRID
    cells.color = color
    canvas.save()
    canvas.translate((x - whole / 2).roundToInt().toFloat(), (y - whole / 2).roundToInt().toFloat())
    canvas.scale(cell, cell)
    canvas.drawPath(TouchIcons.path("thermometer"), cells)
    canvas.restore()
  }

  private fun whyOf(words: TouchWords, cause: Int): String =
    when (cause) {
      FpsMeter.HOT -> words.fpsHot
      FpsMeter.MEMORY -> words.fpsMemory
      FpsMeter.HEAVY -> words.fpsHeavy
      else -> ""
    }

  /**
   * Lays the panel out from `top` down, along the safe area's left edge (its right one
   * when the line is on the screen's right half), kept within it. `canLower`: a smaller
   * frame can still be set.
   */
  fun placePanel(words: TouchWords, safe: RectF, onRight: Boolean, top: Float, canLower: Boolean, rtl: Boolean) {
    val w = min(PANEL * dp, safe.width())
    val cause = meter.cause()
    lowerShown = canLower && (cause == FpsMeter.HOT || cause == FpsMeter.HEAVY)
    val word = whyOf(words, cause)
    keyText.textSize = 14 * dp
    val keyWidth = if (lowerShown) keyText.measureText(words.lowerResolution) + 28 * dp else 0f
    val inner = w - 2 * INSET * dp
    val iconRoom = if (cause == FpsMeter.HOT) (16 + 6) * dp else 0f
    val textRoom = (inner - iconRoom - (if (lowerShown) keyWidth + 10 * dp else 0f)).roundToInt().coerceAtLeast(1)
    why.textSize = 13 * dp
    if (word != whyWord || textRoom != whyWidth || whyLayout == null) {
      whyWord = word
      whyWidth = textRoom
      whyLayout =
        if (word.isEmpty()) null
        else StaticLayout.Builder.obtain(word, 0, word.length, why, textRoom)
          .setMaxLines(2)
          .setEllipsize(TextUtils.TruncateAt.END)
          .setAlignment(Layout.Alignment.ALIGN_NORMAL)
          .build()
    }
    val rowHeight = if (lowerShown) 44 * dp else if (whyLayout != null) max(20 * dp, whyLayout!!.height.toFloat()) else 0f
    val h = (4 + INSET + CHART) * dp + (if (rowHeight > 0) 10 * dp + rowHeight else 0f) + 16 * dp
    val left = if (onRight) safe.right - w else safe.left
    var y = top
    if (y + h > safe.bottom) y = max(safe.top, safe.bottom - h)
    panel.set(left, y, left + w, y + h)
    if (lowerShown) {
      val rowTop = panel.top + (4 + INSET + CHART + 10) * dp
      // At the end of the row: the right, or the left right to left.
      if (rtl) {
        val start = panel.left + INSET * dp
        lower.set(start, rowTop, start + keyWidth, rowTop + 44 * dp)
      } else {
        val end = panel.right - INSET * dp
        lower.set(end - keyWidth, rowTop, end, rowTop + 44 * dp)
      }
    } else {
      lower.setEmpty()
    }
  }

  /** The panel laid out by placePanel; in a right-to-left language it is mirrored. */
  fun drawPanel(canvas: Canvas, words: TouchWords, rtl: Boolean) {
    block.look = BlockDrawable.WINDOW
    block.setBounds(panel.left.roundToInt(), panel.top.roundToInt(), panel.right.roundToInt(), panel.bottom.roundToInt())
    block.draw(canvas)
    val inset = INSET * dp
    val chartTop = panel.top + 4 * dp + inset
    val chartBottom = chartTop + CHART * dp
    val labels = 22 * dp
    val left = panel.left + inset + (if (rtl) labels else 0f)
    val right = panel.right - inset - (if (rtl) 0f else labels)
    val bars = meter.bars
    var top = 64
    for (v in bars) top = max(top, v)
    fun yOf(v: Int) = chartBottom - (chartBottom - chartTop) * v / top
    // The guides at 60 and 30 frames a second, with their numbers on the end side.
    small.textSize = 10 * dp
    small.textAlign = if (rtl) Paint.Align.LEFT else Paint.Align.RIGHT
    for (line in intArrayOf(60, 30)) {
      val y = yOf(line)
      canvas.drawLine(left, y, right, y, guide)
      val x = if (rtl) panel.left + inset else panel.right - inset
      canvas.drawText(line.toString(), x, y - (small.ascent() + small.descent()) / 2, small)
    }
    val gap = 0.8f * dp
    val each = (right - left - gap * (bars.size - 1)) / bars.size
    for ((i, v) in bars.withIndex()) {
      if (v <= 0) continue
      bar.color = if (v >= FpsMeter.SMOOTH) GameUi.ACCENT else if (v >= FpsMeter.JERKY) WARN else GameUi.DANGER
      // The newest at the end of the reading: the right, or the left right to left.
      val x = if (rtl) right - (i + 1) * each - i * gap else left + i * (each + gap)
      canvas.drawRect(x, yOf(v), x + each, chartBottom, bar)
    }
    val layout = whyLayout
    val rowTop = chartBottom + 10 * dp
    val rowHeight = if (lowerShown) 44 * dp else layout?.height?.toFloat() ?: 0f
    if (layout != null) {
      val iconRoom = if (whyWord == words.fpsHot) 22 * dp else 0f
      val middle = rowTop + rowHeight / 2
      if (iconRoom > 0) {
        val x = if (rtl) panel.right - inset - 8 * dp else panel.left + inset + 8 * dp
        iconAt(canvas, x, middle, 16 * dp, if (meter.heat > 1) GameUi.DANGER else WARN)
      }
      canvas.save()
      val x = if (rtl) panel.right - inset - iconRoom - layout.width else panel.left + inset + iconRoom
      canvas.translate(x, middle - layout.height / 2f)
      layout.draw(canvas)
      canvas.restore()
    }
    if (lowerShown) {
      val r = lower
      key.setBounds(r.left.roundToInt(), r.top.roundToInt(), r.right.roundToInt(), r.bottom.roundToInt())
      key.draw(canvas)
      keyText.textSize = 14 * dp
      canvas.drawText(words.lowerResolution, r.centerX(), r.centerY() - 1.5f * dp - (keyText.ascent() + keyText.descent()) / 2, keyText)
    }
  }

  companion object {
    // Sizes in dp: the line's words, its height and padding, the gap between its parts,
    // the thermometer; the panel's width, inner margin and chart.
    const val TEXT_SIZE = 12.5f
    const val HEIGHT = 22f
    const val PAD = 8f
    const val GAP = 5f
    const val ICON = 14f
    const val PANEL = 320f
    const val INSET = 14f
    const val CHART = 56f
    const val DOT = "·"
    // The "Workbench" warning colour (tokens.css, dark): low memory, a warm phone, a jerky
    // quarter second.
    val WARN = Color.rgb(0xe0, 0xa4, 0x58)
  }
}
