package to.fenek.launcher.game

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorFilter
import android.graphics.Paint
import android.graphics.Path
import android.graphics.PixelFormat
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.Drawable
import android.util.TypedValue
import android.view.Gravity
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.view.Window
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

// The touch controls' windows in the «Game» look (variant B; the
// windows were Android's own dialogs): the buttons' cut corners, a block's dark outline, a
// light top edge and a dark bottom one, pixel icons, and choices as pictures rather than
// radio buttons. The colours are the keys' (TouchControls), the sizes the design's dp.
internal object GameUi {
  val TEXT = Color.rgb(0xe6, 0xef, 0xe9)
  val MUTED = Color.rgb(0x9d, 0xb3, 0xa6)
  val SURFACE = Color.rgb(0x16, 0x21, 0x1b)
  val CHIP = Color.rgb(0x1f, 0x30, 0x28)
  val FACE = Color.rgb(0x43, 0x58, 0x4b)
  val ON_FACE = Color.rgb(0x1a, 0x3a, 0x2a)
  val BLOCK = Color.rgb(0x0b, 0x12, 0x0e)
  val LIGHT = Color.argb(224, 0xb8, 0xc7, 0xb6)
  val SOFT_LIGHT = Color.argb(89, 0xb8, 0xc7, 0xb6)
  val ACCENT = Color.rgb(0x3d, 0xd6, 0x8c)
  val ON_ACCENT = Color.rgb(0x0e, 0x2a, 0x1e)
  val ACCENT_LIGHT = Color.argb(178, 0xd6, 0xff, 0xe9)
  val ACCENT_DARK = Color.rgb(0x1c, 0x7a, 0x4e)
  val DANGER = Color.rgb(0xf0, 0x8a, 0x7a)
  // A line that warns (the screen held at 60 Hz): tokens.css's warning, dark.
  val WARN = Color.rgb(0xe0, 0xa4, 0x58)

  fun dp(context: Context, value: Float): Float = value * context.resources.displayMetrics.density

  fun px(context: Context, value: Float): Int = dp(context, value).roundToInt()

  fun text(context: Context, word: CharSequence, size: Float, color: Int = TEXT, bold: Boolean = false): TextView =
    TextView(context).apply {
      text = word
      setTextColor(color)
      setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
      typeface = Typeface.create("sans-serif-medium", if (bold) Typeface.BOLD else Typeface.NORMAL)
      isAllCaps = false
    }

  fun row(context: Context, gap: Float = 10f): LinearLayout =
    LinearLayout(context).apply {
      orientation = LinearLayout.HORIZONTAL
      gravity = Gravity.CENTER_VERTICAL
      showDividers = LinearLayout.SHOW_DIVIDER_MIDDLE
      dividerDrawable = Gap(px(context, gap))
    }

  fun column(context: Context, gap: Float = 8f): LinearLayout =
    LinearLayout(context).apply {
      orientation = LinearLayout.VERTICAL
      showDividers = LinearLayout.SHOW_DIVIDER_MIDDLE
      dividerDrawable = Gap(px(context, gap))
    }

  // An empty divider, so a row's children stand `size` apart.
  private class Gap(private val size: Int) : Drawable() {
    override fun draw(canvas: Canvas) {}

    override fun getIntrinsicWidth() = size

    override fun getIntrinsicHeight() = size

    override fun setAlpha(alpha: Int) {}

    override fun setColorFilter(colorFilter: ColorFilter?) {}

    @Deprecated("Deprecated in Java")
    override fun getOpacity() = PixelFormat.TRANSPARENT
  }

  fun weighted(weight: Float = 1f) = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, weight)
}

// A block's face with cut corners: a fill, a light strip along the top, a dark one along
// the bottom and a dark outline, as a window, a key, the green key, a choice or a chosen
// choice (with the green mark in its corner).
internal class BlockDrawable(private val dp: Float, look: Int) : Drawable() {
  var look = look
    set(value) {
      field = value
      invalidateSelf()
    }
  private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
  private val cells = Paint().apply { style = Paint.Style.FILL }
  private val path = Path()
  private val r = RectF()

  private fun cut(rect: RectF, corner: Float) {
    path.reset()
    path.moveTo(rect.left + corner, rect.top)
    path.lineTo(rect.right - corner, rect.top)
    path.lineTo(rect.right, rect.top + corner)
    path.lineTo(rect.right, rect.bottom - corner)
    path.lineTo(rect.right - corner, rect.bottom)
    path.lineTo(rect.left + corner, rect.bottom)
    path.lineTo(rect.left, rect.bottom - corner)
    path.lineTo(rect.left, rect.top + corner)
    path.close()
  }

  override fun draw(canvas: Canvas) {
    r.set(bounds)
    if (r.width() <= 0 || r.height() <= 0) return
    val window = look == WINDOW || look == WINDOW_DANGER
    val corner = (if (window) 6 else 4) * dp
    val fill: Int
    val top: Int
    val topHeight: Float
    val bottom: Int
    val outline: Int
    when (look) {
      KEY -> { fill = GameUi.FACE; top = GameUi.LIGHT; topHeight = 5f; bottom = GameUi.BLOCK; outline = GameUi.BLOCK }
      OK, PRESSED -> { fill = GameUi.ACCENT; top = GameUi.ACCENT_LIGHT; topHeight = 5f; bottom = GameUi.ACCENT_DARK; outline = GameUi.BLOCK }
      CHOICE -> { fill = GameUi.CHIP; top = GameUi.SOFT_LIGHT; topHeight = 4f; bottom = GameUi.BLOCK; outline = GameUi.BLOCK }
      CHOSEN, CHOSEN_PLAIN -> { fill = GameUi.ON_FACE; top = GameUi.SOFT_LIGHT; topHeight = 4f; bottom = GameUi.BLOCK; outline = GameUi.ACCENT }
      WINDOW_DANGER -> { fill = GameUi.SURFACE; top = GameUi.SOFT_LIGHT; topHeight = 4f; bottom = GameUi.BLOCK; outline = GameUi.DANGER }
      else -> { fill = GameUi.SURFACE; top = GameUi.SOFT_LIGHT; topHeight = 4f; bottom = GameUi.BLOCK; outline = GameUi.BLOCK }
    }
    cut(r, corner)
    paint.style = Paint.Style.FILL
    paint.color = fill
    canvas.drawPath(path, paint)
    canvas.save()
    canvas.clipPath(path)
    paint.color = top
    canvas.drawRect(r.left, r.top, r.right, r.top + topHeight * dp, paint)
    paint.color = bottom
    canvas.drawRect(r.left, r.bottom - 6 * dp, r.right, r.bottom, paint)
    canvas.restore()
    r.inset(dp, dp)
    cut(r, corner - dp / 2)
    paint.style = Paint.Style.STROKE
    paint.strokeWidth = 2 * dp
    paint.color = outline
    canvas.drawPath(path, paint)
    if (look == CHOSEN) {
      // The mark: a green square with a tick, in the top corner on the end side.
      val m = 18 * dp
      val rtl = layoutDirection == View.LAYOUT_DIRECTION_RTL
      val left = if (rtl) bounds.left + 6 * dp else bounds.right - 6 * dp - m
      val top0 = bounds.top + 6 * dp
      paint.style = Paint.Style.FILL
      paint.color = GameUi.ACCENT
      canvas.drawRect(left, top0, left + m, top0 + m, paint)
      val cell = max(1f, floor(12 * dp / TouchIcons.GRID))
      val size = cell * TouchIcons.GRID
      cells.color = GameUi.ON_ACCENT
      canvas.save()
      canvas.translate((left + (m - size) / 2).roundToInt().toFloat(), (top0 + (m - size) / 2).roundToInt().toFloat())
      canvas.scale(cell, cell)
      canvas.drawPath(TouchIcons.path("check"), cells)
      canvas.restore()
    }
  }

  override fun setAlpha(alpha: Int) {}

  override fun setColorFilter(colorFilter: ColorFilter?) {}

  @Deprecated("Deprecated in Java")
  override fun getOpacity() = PixelFormat.TRANSLUCENT

  companion object {
    const val WINDOW = 0
    const val KEY = 1
    const val OK = 2
    const val PRESSED = 3
    const val CHOICE = 4
    const val CHOSEN = 5
    const val WINDOW_DANGER = 6
    // Chosen, without the mark (the editor card's small choices).
    const val CHOSEN_PLAIN = 7
  }
}

// A pixel icon (TouchIcons), each of its 16 cells a whole number of the screen's pixels.
internal class IconDrawable(private val icon: Path, private val cell: Float, color: Int) : Drawable() {
  var color = color
    set(value) {
      field = value
      invalidateSelf()
    }
  private val paint = Paint().apply { style = Paint.Style.FILL }

  override fun draw(canvas: Canvas) {
    paint.color = color
    canvas.save()
    canvas.translate(bounds.left.toFloat(), bounds.top.toFloat())
    canvas.scale(cell, cell)
    canvas.drawPath(icon, paint)
    canvas.restore()
  }

  override fun getIntrinsicWidth() = (cell * TouchIcons.GRID).roundToInt()

  override fun getIntrinsicHeight() = (cell * TouchIcons.GRID).roundToInt()

  override fun setAlpha(alpha: Int) {}

  override fun setColorFilter(colorFilter: ColorFilter?) {}

  @Deprecated("Deprecated in Java")
  override fun getOpacity() = PixelFormat.TRANSLUCENT

  companion object {
    // Cells for an icon of about `size` dp.
    fun cellFor(context: Context, size: Float): Float = max(1f, floor(GameUi.dp(context, size) / TouchIcons.GRID))
  }
}

// A key of the windows: the stone face with an icon and a word, or the green one. Pressed
// it turns green, as the play buttons do; off it is faint.
@SuppressLint("ViewConstructor")
internal class GameButton(
  context: Context,
  word: CharSequence?,
  icon: String?,
  private val ok: Boolean = false,
  // A tile of the link windows (GameLinkSheet): a larger icon over the word.
  over: Boolean = false,
) : TextView(context) {
  // Set after TextView's own constructor, which already asks for the drawable state.
  private var face: BlockDrawable? = null
  private var mark: IconDrawable? = null

  // One of several that is taken already: its green outline says it.
  var chosen = false
    set(value) {
      field = value
      isSelected = value
      paint()
    }

  init {
    val face = BlockDrawable(GameUi.dp(context, 1f), if (ok) BlockDrawable.OK else BlockDrawable.KEY)
    val mark = icon?.let { IconDrawable(TouchIcons.path(it), IconDrawable.cellFor(context, if (over) 28f else 16f), GameUi.TEXT) }
    this.face = face
    this.mark = mark
    background = face
    text = word ?: ""
    contentDescription = word
    isAllCaps = false
    setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
    typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
    gravity = Gravity.CENTER
    minHeight = GameUi.px(context, 44f)
    minWidth = GameUi.px(context, 44f)
    val side = if (word.isNullOrEmpty()) GameUi.px(context, 10f) else GameUi.px(context, 14f)
    setPaddingRelative(side, 0, side, GameUi.px(context, 3f))
    compoundDrawablePadding = if (word.isNullOrEmpty()) 0 else GameUi.px(context, 8f)
    if (over) {
      setCompoundDrawablesRelativeWithIntrinsicBounds(null, mark, null, null)
      minHeight = GameUi.px(context, 96f)
      setPaddingRelative(side, GameUi.px(context, 10f), side, GameUi.px(context, 12f))
    } else {
      setCompoundDrawablesRelativeWithIntrinsicBounds(mark, null, null, null)
    }
    isClickable = true
    isFocusable = true
    paint()
  }

  private fun paint() {
    val face = face ?: return
    val green = ok || isPressed
    face.look = if (isPressed) BlockDrawable.PRESSED else if (ok) BlockDrawable.OK else if (chosen) BlockDrawable.CHOSEN_PLAIN else BlockDrawable.KEY
    val color = if (green) GameUi.ON_ACCENT else GameUi.TEXT
    setTextColor(color)
    mark?.color = color
  }

  override fun drawableStateChanged() {
    super.drawableStateChanged()
    paint()
  }

  override fun setEnabled(enabled: Boolean) {
    super.setEnabled(enabled)
    alpha = if (enabled) 1f else 0.45f
  }
}

// A choice as a picture: the picture over its word (or beside it), green and marked while
// chosen.
internal class GameChoice(
  context: Context,
  picture: View?,
  word: CharSequence,
  across: Boolean = false,
  // A small word-only choice has no room for the mark: its green outline says it.
  private val marked: Boolean = true,
) : LinearLayout(context) {
  private val face = BlockDrawable(GameUi.dp(context, 1f), BlockDrawable.CHOICE)
  val label = GameUi.text(context, word, 13f, bold = true)

  var chosen = false
    set(value) {
      field = value
      face.look = if (!value) BlockDrawable.CHOICE else if (marked) BlockDrawable.CHOSEN else BlockDrawable.CHOSEN_PLAIN
      isSelected = value
    }

  init {
    orientation = if (across) HORIZONTAL else VERTICAL
    gravity = if (across) Gravity.CENTER_VERTICAL or Gravity.START else Gravity.CENTER
    background = face
    val p = GameUi.px(context, 8f)
    // Room for the mark on the end side, and for the dark bottom edge.
    if (across) setPaddingRelative(p, p, GameUi.px(context, 30f), p + GameUi.px(context, 4f)) else setPaddingRelative(p, p, p, p + GameUi.px(context, 4f))
    if (picture != null) {
      addView(picture)
      addView(View(context), LayoutParams(p, p))
    }
    label.gravity = if (across) Gravity.START or Gravity.CENTER_VERTICAL else Gravity.CENTER
    addView(label)
    isClickable = true
    isFocusable = true
    contentDescription = word
  }
}

// A key's face with its icon, as a choice's picture.
internal class KeyFace(context: Context, icon: String?, size: Float, private val word: String? = null, private val picture: Bitmap? = null) : View(context) {
  private val face = BlockDrawable(GameUi.dp(context, 1f), BlockDrawable.KEY)
  private val mark = icon?.let { IconDrawable(TouchIcons.path(it), IconDrawable.cellFor(context, size / 2), GameUi.TEXT) }
  private val side = GameUi.px(context, size)
  private val letters = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    color = GameUi.TEXT
    textAlign = Paint.Align.CENTER
    typeface = Typeface.DEFAULT_BOLD
  }

  private val pictures = Paint(Paint.FILTER_BITMAP_FLAG)

  // A tilted icon (the phone leaning, for "By tilting"), in degrees.
  var turn = 0f

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) = setMeasuredDimension(side, side)

  override fun onDraw(canvas: Canvas) {
    face.setBounds(0, 0, width, height)
    face.draw(canvas)
    val m = mark
    if (m != null) {
      val w = m.intrinsicWidth
      val left = (width - w) / 2
      val top = (height - w) / 2 - GameUi.px(context, 1f)
      m.setBounds(left, top, left + w, top + w)
      canvas.save()
      canvas.rotate(turn, width / 2f, height / 2f)
      m.draw(canvas)
      canvas.restore()
    } else if (picture != null) {
      val half = height * PICTURE / 2
      val middle = height / 2f - GameUi.dp(context, 1f)
      canvas.drawBitmap(picture, null, RectF(width / 2f - half, middle - half, width / 2f + half, middle + half), pictures)
    } else if (word != null) {
      letters.textSize = min(height * 0.4f, GameUi.dp(context, 18f))
      canvas.drawText(word, width / 2f, height / 2f - (letters.ascent() + letters.descent()) / 2, letters)
    }
  }

  companion object {
    // A mod's own picture on its key, a share of the key's height.
    const val PICTURE = 0.62f
  }
}

// A value chosen on ten blocks, the way the game's own bars are: a finger on the row sets
// it, and the number stands at its end.
@SuppressLint("ViewConstructor")
internal class GameSegments(
  context: Context,
  private val low: Int,
  private val high: Int,
  private val step: Int,
  start: Int,
  private val show: (Int) -> String = { it.toString() },
) : View(context) {
  var value = start.coerceIn(low, high)
    private set
  var onChange: ((Int) -> Unit)? = null
  // Shown only, not set by a finger (the calibration's progress).
  var fixed = false
  private val dp = GameUi.dp(context, 1f)
  private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
  private val words = Paint(Paint.ANTI_ALIAS_FLAG).apply {
    color = GameUi.TEXT
    textSize = 13 * context.resources.displayMetrics.scaledDensity
    typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
  }

  init {
    isFocusable = true
    contentDescription = show(value)
  }

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
    setMeasuredDimension((COUNT * 18 * dp + (COUNT - 1) * 3 * dp + 10 * dp + 44 * dp).roundToInt(), (28 * dp).roundToInt())

  private fun barWidth() = COUNT * 18 * dp + (COUNT - 1) * 3 * dp

  private fun rtl() = layoutDirection == LAYOUT_DIRECTION_RTL

  override fun onDraw(canvas: Canvas) {
    val filled = if (high == low) COUNT else ((value - low).toFloat() / (high - low) * COUNT).roundToInt().coerceIn(0, COUNT)
    val top = 6 * dp
    val h = 16 * dp
    val start = if (rtl()) width - barWidth() else 0f
    for (i in 0 until COUNT) {
      val left = start + i * 21 * dp
      val index = if (rtl()) COUNT - 1 - i else i
      val on = index < max(filled, if (value > low) 1 else 0)
      paint.style = Paint.Style.FILL
      paint.color = if (on) GameUi.ACCENT else GameUi.CHIP
      canvas.drawRect(left, top, left + 18 * dp, top + h, paint)
      if (on) {
        paint.color = GameUi.ACCENT_LIGHT
        canvas.drawRect(left, top, left + 18 * dp, top + 3 * dp, paint)
      }
      paint.style = Paint.Style.STROKE
      paint.strokeWidth = 2 * dp
      paint.color = GameUi.BLOCK
      canvas.drawRect(left + dp, top + dp, left + 17 * dp, top + h - dp, paint)
    }
    val word = show(value)
    words.textAlign = if (rtl()) Paint.Align.LEFT else Paint.Align.RIGHT
    canvas.drawText(word, if (rtl()) 0f else width.toFloat(), top + h / 2 - (words.ascent() + words.descent()) / 2, words)
  }

  @SuppressLint("ClickableViewAccessibility")
  override fun onTouchEvent(event: MotionEvent): Boolean {
    if (fixed) return false
    when (event.actionMasked) {
      MotionEvent.ACTION_DOWN, MotionEvent.ACTION_MOVE -> {
        parent?.requestDisallowInterceptTouchEvent(true)
        val bar = barWidth()
        val start = if (rtl()) width - bar else 0f
        var share = ((event.x - start) / bar).coerceIn(0f, 1f)
        if (rtl()) share = 1f - share
        val steps = (high - low) / step
        val next = (low + (share * steps).roundToInt() * step).coerceIn(low, high)
        if (next != value) {
          value = next
          contentDescription = show(value)
          onChange?.invoke(value)
          invalidate()
        }
      }
      MotionEvent.ACTION_UP -> performClick()
    }
    return true
  }

  override fun performClick(): Boolean {
    super.performClick()
    return true
  }

  // Sets it without a finger (the calibration's progress).
  fun set(to: Int) {
    value = to.coerceIn(low, high)
    invalidate()
  }

  companion object {
    const val COUNT = 10
  }
}

// A switch as a block: dark with a grey knob at the start while off, green with a dark
// knob at the end while on.
internal class GameSwitch(context: Context, on: Boolean) : View(context) {
  var on = on
    set(value) {
      field = value
      isSelected = value
      invalidate()
    }
  var onChange: ((Boolean) -> Unit)? = null
  private val dp = GameUi.dp(context, 1f)
  private val paint = Paint()

  init {
    isClickable = true
    isFocusable = true
    setOnClickListener {
      this.on = !this.on
      onChange?.invoke(this.on)
    }
  }

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) = setMeasuredDimension((48 * dp).roundToInt(), (26 * dp).roundToInt())

  override fun onDraw(canvas: Canvas) {
    paint.style = Paint.Style.FILL
    paint.color = if (on) GameUi.ACCENT else GameUi.CHIP
    canvas.drawRect(0f, 0f, width.toFloat(), height.toFloat(), paint)
    paint.style = Paint.Style.STROKE
    paint.strokeWidth = 2 * dp
    paint.color = GameUi.BLOCK
    canvas.drawRect(dp, dp, width - dp, height - dp, paint)
    val end = (on && layoutDirection != LAYOUT_DIRECTION_RTL) || (!on && layoutDirection == LAYOUT_DIRECTION_RTL)
    val left = if (end) width - 22 * dp else 4 * dp
    paint.style = Paint.Style.FILL
    paint.color = if (on) GameUi.ON_ACCENT else GameUi.MUTED
    canvas.drawRect(left, 4 * dp, left + 18 * dp, height - 4 * dp, paint)
    paint.color = if (on) Color.BLACK else GameUi.BLOCK
    canvas.drawRect(left, height - 7 * dp, left + 18 * dp, height - 4 * dp, paint)
  }
}

// A small picture of the screen with the controls on it, for the layouts, the schemes and
// the first-run questions: each item a share of the screen.
internal class GamePreview(context: Context, private val items: List<Item>, private val wide: Float) : View(context) {
  // A control: where it is, as shares of the screen, what it is, its icon or its word, and
  // how well it is seen.
  class Item(val at: RectF, val kind: Int, val icon: String? = null, val word: String? = null, val seen: Float = 1f)

  private val dp = GameUi.dp(context, 1f)
  private val paint = Paint()

  // Its own width, or less where the row has less: three pictures side by side on a
  // narrow phone share what there is.
  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
    var w = (wide * dp).roundToInt()
    if (View.MeasureSpec.getMode(widthMeasureSpec) != View.MeasureSpec.UNSPECIFIED) {
      w = min(w, View.MeasureSpec.getSize(widthMeasureSpec))
    }
    setMeasuredDimension(w, (w * 0.45f).roundToInt())
  }

  override fun onDraw(canvas: Canvas) {
    val w = width.toFloat()
    val h = height.toFloat()
    // The world: sky and ground, flat, and the hotbar at the bottom middle.
    paint.style = Paint.Style.FILL
    paint.color = Color.rgb(0x2a, 0x42, 0x4c)
    canvas.drawRect(0f, 0f, w, h * 0.55f, paint)
    paint.color = Color.rgb(0x24, 0x38, 0x2b)
    canvas.drawRect(0f, h * 0.55f, w, h, paint)
    val slot = w * 0.035f
    val bar = slot * 9
    paint.color = Color.argb(160, 0x0b, 0x12, 0x0e)
    canvas.drawRect((w - bar) / 2, h - slot - 2 * dp, (w + bar) / 2, h - 2 * dp, paint)
    for (item in items) {
      val r = RectF(item.at.left * w, item.at.top * h, item.at.right * w, item.at.bottom * h)
      when (item.kind) {
        BASE -> {
          paint.style = Paint.Style.FILL
          paint.color = Color.argb(110, 0x16, 0x21, 0x1b)
          canvas.drawRect(r, paint)
          paint.style = Paint.Style.STROKE
          paint.strokeWidth = dp
          paint.color = GameUi.BLOCK
          canvas.drawRect(r, paint)
        }
        CROSS -> {
          paint.style = Paint.Style.FILL
          paint.color = GameUi.TEXT
          val cx = r.centerX()
          val cy = r.centerY()
          canvas.drawRect(cx - 5 * dp, cy - dp, cx + 5 * dp, cy + dp, paint)
          canvas.drawRect(cx - dp, cy - 5 * dp, cx + dp, cy + 5 * dp, paint)
        }
        else -> {
          paint.style = Paint.Style.FILL
          paint.color = GameUi.FACE
          canvas.drawRect(r, paint)
          paint.color = GameUi.LIGHT
          canvas.drawRect(r.left, r.top, r.right, r.top + max(1f, r.height() * 0.12f), paint)
          paint.style = Paint.Style.STROKE
          paint.strokeWidth = max(1f, dp * 0.75f)
          paint.color = GameUi.BLOCK
          canvas.drawRect(r, paint)
        }
      }
    }
    paint.style = Paint.Style.STROKE
    paint.strokeWidth = 2 * dp
    paint.color = GameUi.BLOCK
    canvas.drawRect(dp, dp, w - dp, h - dp, paint)
  }

  companion object {
    const val KEY = 0
    const val BASE = 1
    const val CROSS = 2
  }
}

// One window over the game: a title with its own things and a close key at the top, what
// it holds in the middle (scrolled when the screen is low), and its keys along the bottom.
// Back and the close key dismiss it as Cancel did.
internal class GameWindow(private val context: Context, title: CharSequence, danger: Boolean = false) {
  val dialog = Dialog(context)
  val head: LinearLayout = GameUi.row(context)
  val body: LinearLayout = GameUi.column(context, 10f)
  val footStart: LinearLayout = GameUi.row(context, 8f)
  val footEnd: LinearLayout = GameUi.row(context, 8f)
  val close = GameButton(context, null, "close")
  val title: TextView = GameUi.text(context, title, 18f, bold = true)
  private val panel: LinearLayout

  // A window with little in it is as narrow as a phone held upright; it widens again when
  // what it shows grows.
  var narrow = false
    set(value) {
      if (field == value) return
      field = value
      panel.requestLayout()
    }

  init {
    dialog.requestWindowFeature(Window.FEATURE_NO_TITLE)
    val screen = context.resources.displayMetrics
    val most = GameUi.px(context, 840f)
    val wide = min(screen.widthPixels - GameUi.px(context, 24f), most)
    val small = min(wide, GameUi.px(context, 360f))
    val tall = screen.heightPixels - GameUi.px(context, 16f)
    panel = object : LinearLayout(context) {
      override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) {
        super.onMeasure(
          View.MeasureSpec.makeMeasureSpec(if (narrow) small else wide, View.MeasureSpec.EXACTLY),
          View.MeasureSpec.makeMeasureSpec(tall, View.MeasureSpec.AT_MOST),
        )
      }
    }
    panel.orientation = LinearLayout.VERTICAL
    panel.background = BlockDrawable(GameUi.dp(context, 1f), if (danger) BlockDrawable.WINDOW_DANGER else BlockDrawable.WINDOW)
    panel.setPaddingRelative(GameUi.px(context, 22f), GameUi.px(context, 14f), GameUi.px(context, 22f), GameUi.px(context, 18f))
    head.addView(this.title, GameUi.weighted())
    close.contentDescription = context.getString(android.R.string.cancel)
    close.setOnClickListener { dialog.cancel() }
    val scroll = ScrollView(context)
    scroll.isFillViewport = false
    scroll.addView(body)
    val foot = LinearLayout(context)
    foot.orientation = LinearLayout.HORIZONTAL
    foot.gravity = Gravity.CENTER_VERTICAL
    foot.addView(footStart, GameUi.weighted())
    foot.addView(footEnd)
    panel.addView(head)
    panel.addView(scroll, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT, 1f).apply { topMargin = GameUi.px(context, 10f) })
    panel.addView(foot, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT).apply { topMargin = GameUi.px(context, 12f) })
    val holder = FrameLayout(context)
    holder.addView(panel, FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.CENTER))
    dialog.setContentView(holder)
    // A keyboard's Escape closes it as Back does.
    dialog.setOnKeyListener { _, code, event ->
      if (code == KeyEvent.KEYCODE_ESCAPE && event.action == KeyEvent.ACTION_UP) {
        dialog.cancel()
        true
      } else {
        code == KeyEvent.KEYCODE_ESCAPE
      }
    }
    dialog.window?.let { w ->
      w.setBackgroundDrawable(ColorDrawable(Color.TRANSPARENT))
      w.setLayout(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT)
      w.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND or WindowManager.LayoutParams.FLAG_FULLSCREEN)
      w.setDimAmount(0.55f)
    }
  }

  // The close key goes last in the title row, after what a window puts there.
  fun show() {
    head.addView(close)
    dialog.window?.let { w ->
      // Shown without taking the focus first, so the game's full screen stays as it is;
      // then it takes the focus for Back.
      w.addFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)
      @Suppress("DEPRECATION")
      (context as? Activity)?.window?.decorView?.systemUiVisibility?.let { w.decorView.systemUiVisibility = it }
    }
    dialog.show()
    dialog.window?.clearFlags(WindowManager.LayoutParams.FLAG_NOT_FOCUSABLE)
  }

  fun dismiss() = dialog.dismiss()

  // A caption over a group of the body.
  fun caption(word: CharSequence): TextView = GameUi.text(context, word, 12f, GameUi.MUTED)

  // A word with a switch at its end, a row of the body.
  fun switchRow(word: CharSequence, on: Boolean, into: LinearLayout = body): GameSwitch {
    val line = LinearLayout(context)
    line.orientation = LinearLayout.HORIZONTAL
    line.gravity = Gravity.CENTER_VERTICAL
    line.minimumHeight = GameUi.px(context, 36f)
    val label = GameUi.text(context, word, 13f)
    line.addView(label, GameUi.weighted())
    val switch = GameSwitch(context, on)
    switch.contentDescription = word
    line.addView(switch)
    line.setOnClickListener { switch.performClick() }
    into.addView(line, LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.WRAP_CONTENT))
    return switch
  }

  // A caption with its blocks under it.
  fun segmentsRow(
    word: CharSequence,
    low: Int,
    high: Int,
    step: Int,
    value: Int,
    into: LinearLayout = body,
    show: (Int) -> String = { it.toString() },
  ): GameSegments {
    val group = GameUi.column(context, 4f)
    group.addView(caption(word))
    val bar = GameSegments(context, low, high, step, value, show)
    bar.contentDescription = word
    group.addView(bar)
    into.addView(group)
    return bar
  }
}

// The calibration's picture: a phone lying flat on a table, or tilted with red marks when
// it moved.
internal class PhoneOnTable(context: Context) : View(context) {
  var moved = false
    set(value) {
      field = value
      invalidate()
    }
  private val dp = GameUi.dp(context, 1f)
  private val paint = Paint()

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) = setMeasuredDimension((240 * dp).roundToInt(), (70 * dp).roundToInt())

  override fun onDraw(canvas: Canvas) {
    paint.style = Paint.Style.FILL
    paint.color = GameUi.MUTED
    canvas.drawRect(0f, 52 * dp, 240 * dp, 60 * dp, paint)
    paint.color = GameUi.FACE
    canvas.drawRect(0f, 57 * dp, 240 * dp, 60 * dp, paint)
    canvas.drawRect(20 * dp, 60 * dp, 30 * dp, 70 * dp, paint)
    canvas.drawRect(210 * dp, 60 * dp, 220 * dp, 70 * dp, paint)
    canvas.save()
    if (moved) canvas.rotate(-6f, 120 * dp, 46 * dp)
    val top = (if (moved) 34 else 40) * dp
    paint.style = Paint.Style.FILL
    paint.color = GameUi.FACE
    canvas.drawRect(60 * dp, top, 180 * dp, top + 12 * dp, paint)
    paint.color = GameUi.LIGHT
    canvas.drawRect(60 * dp, top, 180 * dp, top + 3 * dp, paint)
    paint.style = Paint.Style.STROKE
    paint.strokeWidth = 2 * dp
    paint.color = GameUi.BLOCK
    canvas.drawRect(61 * dp, top + dp, 179 * dp, top + 11 * dp, paint)
    canvas.restore()
    if (moved) {
      paint.style = Paint.Style.FILL
      paint.color = GameUi.DANGER
      canvas.drawRect(44 * dp, 22 * dp, 48 * dp, 36 * dp, paint)
      canvas.drawRect(192 * dp, 22 * dp, 196 * dp, 36 * dp, paint)
    }
  }
}

// Which question of several this is: a block for each, green up to this one.
internal class GamePips(context: Context, private val count: Int) : View(context) {
  var at = 0
    set(value) {
      field = value
      invalidate()
    }
  private val dp = GameUi.dp(context, 1f)
  private val paint = Paint()

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
    setMeasuredDimension((count * 22 * dp + (count - 1) * 6 * dp).roundToInt(), (8 * dp).roundToInt())

  override fun onDraw(canvas: Canvas) {
    val rtl = layoutDirection == LAYOUT_DIRECTION_RTL
    for (i in 0 until count) {
      val left = if (rtl) width - (i + 1) * 28 * dp + 6 * dp else i * 28 * dp
      paint.style = Paint.Style.FILL
      paint.color = if (i <= at) GameUi.ACCENT else GameUi.CHIP
      canvas.drawRect(left, 0f, left + 22 * dp, height.toFloat(), paint)
      paint.style = Paint.Style.STROKE
      paint.strokeWidth = 2 * dp
      paint.color = GameUi.BLOCK
      canvas.drawRect(left + dp, dp, left + 21 * dp, height - dp, paint)
    }
  }
}

// The arrow of the menus at its real size, as a choice's picture: the settings show
// the three sizes as they will be on the screen.
internal class ArrowPicture(context: Context, private val size: Int) : View(context) {
  private val dp = GameUi.dp(context, 1f)

  override fun onMeasure(widthMeasureSpec: Int, heightMeasureSpec: Int) =
    setMeasuredDimension((40 * dp).roundToInt(), (40 * dp).roundToInt())

  override fun onDraw(canvas: Canvas) {
    val cell = max(1f, floor(size * dp / 16))
    // The arrow's point sits so that the arrow is in the middle.
    PointerArt.draw(canvas, PointerArt.ARROW, width / 2f - 5 * cell, height / 2f - 7.5f * cell, size, dp)
  }
}
