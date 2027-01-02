package to.fenek.launcher.game

import android.animation.ValueAnimator
import android.content.Context
import android.content.res.Configuration
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.drawable.BitmapDrawable
import android.graphics.drawable.GradientDrawable
import android.text.TextUtils
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.animation.LinearInterpolator
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.TextView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import java.io.File

// The game screen while the game starts: until the
// game draws its first frame, the installation's picture, name and facts line, the
// crafting grid with "Starting the game…" and a "Stop" button, over the whole screen; the
// touch controls wait under it. Under the waiting row, a tip about this phone.
// Colors are tokens.css's, following the launcher's chosen theme or falling back to the
// phone's system theme.
internal class GameStart(context: Context, private val onStop: () -> Unit) : FrameLayout(context) {
  private var night =
    (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) == Configuration.UI_MODE_NIGHT_YES
  private var bg = 0
  private var surface = 0
  private var sunken = 0
  private var border = 0
  private var borderStrong = 0
  private var ink = 0
  private var muted = 0
  private var accent = 0

  private val picture = ImageView(context)
  private val tile =
    FrameLayout(context).apply {
      visibility = View.GONE
      addView(picture, LayoutParams(px(64f), px(64f), Gravity.CENTER))
    }
  private val title = line(22f, true).apply { visibility = View.GONE }
  private val facts = line(14f, false).apply { visibility = View.GONE }
  private val status = line(14f, false)
  private val grid = Grid()
  // Two lines from the start, so a longer tip moves nothing.
  private val tip =
    line(14f, false).apply {
      minLines = 2
      maxLines = 3
      setLineSpacing(px(3f).toFloat(), 1f)
      visibility = View.GONE
    }
  private val stop =
    TextView(context).apply {
      setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
      typeface = android.graphics.Typeface.create("sans-serif-medium", android.graphics.Typeface.BOLD)
      isAllCaps = false
      gravity = Gravity.CENTER
      minHeight = px(44f)
      setPadding(px(16f), 0, px(16f), 0)
      isClickable = true
      isFocusable = true
      visibility = View.GONE
      setOnClickListener { onStop() }
    }

  init {
    // It takes every touch while it is shown: none reaches the controls under it.
    isClickable = true
    applyTheme(night)
    val head =
      LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        addView(tile, LinearLayout.LayoutParams(px(96f), px(96f)))
        addView(title, spaced(12f))
        addView(facts, spaced(12f))
      }
    val waiting =
      LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        addView(grid, LinearLayout.LayoutParams(px(35f), px(35f)))
        addView(status, LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply { marginStart = px(12f) })
      }
    val column =
      LinearLayout(context).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        setPadding(px(24f), 0, px(24f), 0)
        addView(head)
        addView(waiting, spaced(24f))
        addView(tip, spaced(20f))
      }
    addView(column, LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT, Gravity.CENTER))
    // The bottom end corner: clear of display cutouts and system bars (SHORT_EDGES).
    addView(stop, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.END).apply {
      setMargins(px(24f), px(24f), px(24f), px(24f))
    })
    ViewCompat.setOnApplyWindowInsetsListener(this) { _, insets ->
      val clear =
        insets.getInsets(
          WindowInsetsCompat.Type.displayCutout() or WindowInsetsCompat.Type.systemBars(),
        )
      val base = px(24f)
      val endInset = if (layoutDirection == View.LAYOUT_DIRECTION_RTL) clear.left else clear.right
      val lp = stop.layoutParams as LayoutParams
      lp.setMargins(base, base, base, base + clear.bottom)
      lp.marginEnd = base + endInset
      stop.layoutParams = lp
      insets
    }
  }

  private fun applyTheme(isDark: Boolean) {
    night = isDark
    bg = if (night) Color.rgb(0x0f, 0x17, 0x13) else Color.rgb(0xf3, 0xf5, 0xf0)
    surface = if (night) Color.rgb(0x16, 0x21, 0x1b) else Color.WHITE
    sunken = if (night) Color.rgb(0x12, 0x1c, 0x17) else Color.rgb(0xee, 0xf2, 0xec)
    border = if (night) Color.rgb(0x26, 0x3a, 0x2f) else Color.rgb(0xd6, 0xde, 0xd8)
    borderStrong = if (night) Color.rgb(0x36, 0x50, 0x3f) else Color.rgb(0xb9, 0xc6, 0xbd)
    ink = if (night) Color.rgb(0xe6, 0xef, 0xe9) else Color.rgb(0x15, 0x23, 0x1c)
    muted = if (night) Color.rgb(0x9d, 0xb3, 0xa6) else Color.rgb(0x5b, 0x6b, 0x61)
    accent = if (night) Color.rgb(0x3d, 0xd6, 0x8c) else Color.rgb(0x1e, 0x7a, 0x4e)
    setBackgroundColor(bg)
    tile.background = box(sunken, border, 12f)
    title.setTextColor(ink)
    facts.setTextColor(muted)
    status.setTextColor(muted)
    tip.setTextColor(ink)
    stop.setTextColor(ink)
    stop.background = box(surface, borderStrong, 8f)
    grid.invalidate()
  }

  /** What the launch says: the installation's name, facts and picture, the words and theme. */
  fun show(name: String, about: String, cover: File?, words: TouchWords, dark: Boolean? = null) {
    if (dark != null && dark != night) applyTheme(dark)
    title.text = name
    title.visibility = if (name.isEmpty()) View.GONE else View.VISIBLE
    facts.text = about
    facts.visibility = if (about.isEmpty()) View.GONE else View.VISIBLE
    this.words = words
    status.text = if (quiet) words.stuck else words.starting
    stop.text = words.stop
    stop.contentDescription = words.stop
    stop.visibility = View.VISIBLE
    val bitmap = cover?.let { picture(it) }
    if (bitmap != null) {
      // A pixel picture stays sharp: drawn without smoothing.
      picture.setImageDrawable(BitmapDrawable(resources, bitmap).apply { paint.isFilterBitmap = false })
      tile.visibility = View.VISIBLE
    }
  }

  private var words = TouchWords()

  private var tips: List<StartTip> = listOf()
  private var onTip: (StartTip) -> Unit = {}
  private var tipAt = 0
  private val nextTip =
    Runnable {
      tip.animate().alpha(0f).setDuration(150).withEndAction {
        tipAt = (tipAt + 1) % tips.size
        sayTip()
        tip.animate().alpha(1f).setDuration(150).start()
      }.start()
    }

  /** Shows `list` one after another; `shown` hears of each the first time it is seen. */
  fun tips(list: List<StartTip>, shown: (StartTip) -> Unit) {
    if (list.isEmpty() || tips.isNotEmpty()) return
    tips = list
    onTip = shown
    fitTip(width, height)
  }

  // Beside "Stop" on both sides, as the tip stands in the middle; a window too small for the
  // tip has none.
  private fun fitTip(across: Int, down: Int) {
    if (tips.isEmpty() || across == 0) return
    val room = across - 2 * (stop.width + (stop.layoutParams as LayoutParams).marginEnd + px(16f))
    val fits = stop.width > 0 && room >= px(200f) && down >= px(320f)
    val wide = minOf(room, px(420f))
    // Only a new width: setting one asks for another layout, which comes back here.
    if (fits && tip.maxWidth != wide) tip.maxWidth = wide
    if (fits == (tip.visibility == View.VISIBLE)) return
    tip.visibility = if (fits) View.VISIBLE else View.GONE
    removeCallbacks(nextTip)
    if (fits) sayTip()
  }

  private var said = 0

  private fun sayTip() {
    tip.text = tips[tipAt].text
    if (tipAt == said) {
      said++
      onTip(tips[tipAt])
    }
    if (tips.size > 1) postDelayed(nextTip, StartTips.SHOWN_MS)
  }

  override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
    super.onLayout(changed, left, top, right, bottom)
    // After this pass: a view asked to lay out again inside one is passed over.
    if (tips.isNotEmpty()) post { fitTip(right - left, bottom - top) }
  }

  /** Whether the game has written nothing for [QUIET_MS]: the grid stands still and the
   * line says the game is not responding, until the game writes again. */
  var quiet = false
    set(value) {
      if (field == value) return
      field = value
      status.text = if (value) words.stuck else words.starting
      grid.still(value)
    }

  /** Off the screen in 150 ms, then gone. */
  fun leave(then: () -> Unit) {
    isClickable = false
    removeCallbacks(nextTip)
    tip.animate().cancel()
    animate().alpha(0f).setDuration(150).withEndAction {
      grid.stop()
      then()
    }.start()
  }

  // The core kept only a square of 96 pixels (crate::icons::save_cover); anything else
  // is not drawn.
  private fun picture(file: File): android.graphics.Bitmap? =
    try {
      val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      BitmapFactory.decodeFile(file.path, bounds)
      if (bounds.outWidth != COVER_SIDE || bounds.outHeight != COVER_SIDE) null else BitmapFactory.decodeFile(file.path)
    } catch (e: RuntimeException) {
      null
    } catch (e: OutOfMemoryError) {
      null
    }

  private fun line(size: Float, strong: Boolean): TextView =
    TextView(context).apply {
      setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
      typeface =
        android.graphics.Typeface.create(if (strong) "sans-serif-medium" else "sans-serif", android.graphics.Typeface.NORMAL)
      isAllCaps = false
      maxLines = 1
      ellipsize = TextUtils.TruncateAt.END
      gravity = Gravity.CENTER
      textAlignment = View.TEXT_ALIGNMENT_CENTER
    }

  private fun spaced(top: Float) =
    LinearLayout.LayoutParams(LinearLayout.LayoutParams.WRAP_CONTENT, LinearLayout.LayoutParams.WRAP_CONTENT).apply {
      topMargin = px(top)
      gravity = Gravity.CENTER_HORIZONTAL
    }

  private fun box(fill: Int, line: Int, radius: Float) =
    GradientDrawable().apply {
      setColor(fill)
      setStroke(px(1f), line)
      cornerRadius = GameUi.dp(context, radius)
    }

  private fun px(value: Float) = GameUi.px(context, value)

  // The crafting grid of the launcher's design: nine cells of 10 dp, 2.5 dp apart, each lit in
  // turn around the edge and the middle, 810 ms a round.
  private inner class Grid : View(context) {
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val cell = RectF()
    private var at = 0f
    private val turn =
      ValueAnimator.ofFloat(0f, ROUND_MS.toFloat()).apply {
        duration = ROUND_MS
        repeatCount = ValueAnimator.INFINITE
        interpolator = LinearInterpolator()
        addUpdateListener {
          at = it.animatedValue as Float
          invalidate()
        }
      }

    override fun onAttachedToWindow() {
      super.onAttachedToWindow()
      turn.start()
    }

    override fun onDetachedFromWindow() {
      turn.cancel()
      super.onDetachedFromWindow()
    }

    fun stop() = turn.cancel()

    // Standing still: every cell dark, the round paused where it was.
    private var standing = false

    fun still(on: Boolean) {
      standing = on
      if (on) turn.pause() else turn.resume()
      invalidate()
    }

    override fun onDraw(canvas: Canvas) {
      val side = GameUi.dp(context, 10f)
      val gap = GameUi.dp(context, 2.5f)
      val radius = GameUi.dp(context, 2f)
      for (index in 0 until 9) {
        val x = (index % 3) * (side + gap)
        val y = (index / 3) * (side + gap)
        cell.set(x, y, x + side, y + side)
        paint.color = mix(border, accent, if (standing) 0f else light(at, STEP[index]))
        canvas.drawRoundRect(cell, radius, radius, paint)
      }
    }
  }

  companion object {
    // The side of the core's picture (crate::icons::COVER_SIDE).
    const val COVER_SIDE = 96
    const val ROUND_MS = 810L
    // Each cell's step, 90 ms apart, by its place: the top row, down the right side,
    // along the bottom, up the left, then the middle.
    val STEP = intArrayOf(0, 1, 2, 7, 8, 3, 6, 5, 4)

    // How lit a cell is at `at` ms of the round, for its step: full for 11% of the round
    // from its start, fading to nothing by 33%, as the launcher's grid (tokens.css).
    fun light(at: Float, step: Int): Float {
      val phase = (((at - step * 90f) % ROUND_MS) + ROUND_MS) % ROUND_MS / ROUND_MS
      return when {
        phase <= 0.11f -> 1f
        phase >= 0.33f -> 0f
        else -> 1f - (phase - 0.11f) / 0.22f
      }
    }

    // How long the game may write nothing before the screen says it is not responding:
    // a game that loads writes its log all the time, a slow phone included.
    const val QUIET_MS = 90_000L

    /** The game has written nothing to its output for [QUIET_MS]. */
    fun quietFor(now: Long, lastGrowth: Long): Boolean = now - lastGrowth >= QUIET_MS

    /** The game has drawn: frames in at least two of the host's quarter-second slices. */
    fun drawn(raw: IntArray, filled: Int): Boolean {
      var slices = 0
      for (slice in 0 until minOf(filled, raw.size / 2)) if (raw[slice * 2] > 0) slices++
      return slices >= 2
    }

    fun mix(from: Int, to: Int, amount: Float): Int {
      val a = amount.coerceIn(0f, 1f)
      fun part(shift: Int) = (((from shr shift) and 0xff) * (1 - a) + ((to shr shift) and 0xff) * a).toInt()
      return Color.rgb(part(16), part(8), part(0))
    }
  }
}
