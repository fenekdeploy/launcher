package to.fenek.launcher.files

import android.animation.ValueAnimator
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.text.TextUtils
import android.text.format.Formatter
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.animation.LinearInterpolator
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.TextView
import java.io.File
import java.io.IOException
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicLong
import to.fenek.launcher.MainActivity

// «Open with» and «Share to» from another app: a browser, Telegram or Files hands
// the launcher a .mrpack, .zip, .jar or .png. It copies the one document it was given into
// the app's cache, cache/opened/<random>/<clean name>, within the largest size the launcher
// takes, while it still holds the right to read it, and brings the launcher to the front.
// Quick files finish before SHOW_DELAY_MS with no UI flash; large files show a compact
// progress card with the crafting grid, clean file name and copied byte progress. The
// launcher's page asks for the copy (`FilesPlugin.opened`) and the core decides by the
// file's content what it is; nothing is installed or started without the player's press.
// Only VIEW and SEND reach it (the manifest's filters), and it reads only the address it
// was given. Nothing here is logged.
class OpenActivity : Activity() {
  private val mainHandler = Handler(Looper.getMainLooper())
  private val done = AtomicBoolean(false)
  private var overlay: CopyCard? = null
  private var showCard: Runnable? = null
  @Volatile private var latestName: String = ""
  @Volatile private var latestCopied: Long = 0L
  @Volatile private var latestTotal: Long = -1L
  @Volatile private var lastPostedAt: Long = 0L

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val uri = documentOf(intent)
    if (uri == null || uri.scheme != "content") {
      finish()
      return
    }
    val context = applicationContext
    // Only the newest open counts: an older copy still waiting or running stops, so many
    // documents sent at once never copy one after another to the end.
    val turn = NEWEST.incrementAndGet()
    val stale = { done.get() || NEWEST.get() != turn }
    val show = Runnable {
      if (done.get() || isFinishing || isDestroyed) return@Runnable
      val card = CopyCard(this)
      card.update(latestName, latestCopied, latestTotal)
      overlay = card
      setContentView(card)
    }
    showCard = show
    mainHandler.postDelayed(show, SHOW_DELAY_MS)

    Thread {
      val rawName = FilesPlugin.displayName(context, uri)
      if (!rawName.isNullOrBlank()) latestName = FilesPlugin.cleanName(rawName)
      val answer =
        try {
          // One copy at a time: documents opened together wait their turn instead of
          // filling the phone side by side (only the newest is kept anyway).
          synchronized(COPYING) {
            if (stale()) throw Superseded()
            FilesPlugin.copyIn(context, uri, OPENED_MAX, FilesPlugin.OPENED) { copied, total ->
              // Thrown inside the copy, which then removes what it wrote.
              if (stale()) throw Superseded()
              latestCopied = copied
              latestTotal = total
              val now = SystemClock.uptimeMillis()
              if (overlay != null && (now - lastPostedAt >= PROGRESS_INTERVAL_MS || (total > 0 && copied >= total))) {
                lastPostedAt = now
                mainHandler.post {
                  if (!done.get() && !isFinishing && !isDestroyed) {
                    overlay?.update(latestName, latestCopied, latestTotal)
                  }
                }
              }
            }
          }
        } catch (_: Exception) {
          null
        }
      // A newer open, or the player leaving this screen, ended it: it says nothing.
      if (stale()) {
        // A copy that finished just as it went stale is nobody's: it goes too.
        answer?.getString("path", null)?.let { File(it).parentFile?.deleteRecursively() }
        done.set(true)
        mainHandler.post { if (!isFinishing && !isDestroyed) finish() }
        return@Thread
      }
      // The nullable reads: JSObject's one-argument getString gives "" for a missing key,
      // which hid a too large file's or a full disk's word behind an empty path.
      val path = answer?.getString("path", null)
      FilesPlugin.noteOpened(path, answer?.getString("problem", null))
      done.set(true)
      mainHandler.post {
        showCard?.let { mainHandler.removeCallbacks(it) }
        overlay?.stop()
        val main = Intent(context, MainActivity::class.java)
        main.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
        startActivity(main)
        finish()
      }
    }.start()
  }

  override fun onDestroy() {
    // Leaving the screen before the copy ends stops it (a turned screen opens anew).
    done.set(true)
    showCard?.let { mainHandler.removeCallbacks(it) }
    overlay?.stop()
    overlay = null
    super.onDestroy()
  }

  private class Superseded : IOException()

  private fun documentOf(intent: Intent?): Uri? {
    intent ?: return null
    return when (intent.action) {
      Intent.ACTION_VIEW -> intent.data
      Intent.ACTION_SEND ->
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
          intent.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java)
        } else {
          @Suppress("DEPRECATION") intent.getParcelableExtra(Intent.EXTRA_STREAM)
        }
      else -> null
    }
  }

  // Translucent backdrop and compact progress card styled with tokens.css colors and the
  // launcher's 9-cell crafting grid animation.
  private class CopyCard(context: Context) : FrameLayout(context) {
    private val night =
      (context.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    private val scrim = if (night) Color.argb(0x8f, 0x0a, 0x0f, 0x0c) else Color.argb(0x5c, 0x15, 0x23, 0x1c)
    private val surface = if (night) Color.rgb(0x16, 0x21, 0x1b) else Color.WHITE
    private val track = if (night) Color.rgb(0x0f, 0x17, 0x13) else Color.rgb(0xee, 0xf2, 0xec)
    private val border = if (night) Color.rgb(0x26, 0x3a, 0x2f) else Color.rgb(0xd6, 0xde, 0xd8)
    private val ink = if (night) Color.rgb(0xe6, 0xef, 0xe9) else Color.rgb(0x15, 0x23, 0x1c)
    private val muted = if (night) Color.rgb(0x9d, 0xb3, 0xa6) else Color.rgb(0x5b, 0x6b, 0x61)
    private val accent = if (night) Color.rgb(0x3d, 0xd6, 0x8c) else Color.rgb(0x1e, 0x7a, 0x4e)

    private val grid = Grid(context)
    private val fileLine =
      TextView(context).apply {
        setTextColor(muted)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 12f)
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.MIDDLE
        visibility = View.GONE
      }
    private val bar = ProgressBarView(context).apply { visibility = View.GONE }
    private val bytesLine =
      TextView(context).apply {
        setTextColor(muted)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
        fontFeatureSettings = "tnum"
        maxLines = 1
      }
    private val percentLine =
      TextView(context).apply {
        setTextColor(muted)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 11f)
        fontFeatureSettings = "tnum"
        maxLines = 1
        visibility = View.GONE
      }
    private val metaRow =
      LinearLayout(context).apply {
        orientation = LinearLayout.HORIZONTAL
        gravity = Gravity.CENTER_VERTICAL
        visibility = View.GONE
        addView(
          bytesLine,
          LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f),
        )
        addView(
          percentLine,
          LinearLayout.LayoutParams(
            LinearLayout.LayoutParams.WRAP_CONTENT,
            LinearLayout.LayoutParams.WRAP_CONTENT,
          ).apply { marginStart = px(8f) },
        )
      }

    init {
      setBackgroundColor(scrim)
      isClickable = true
      val title =
        TextView(context).apply {
          text = context.applicationInfo.loadLabel(context.packageManager)
          setTextColor(ink)
          setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
          typeface = Typeface.create("sans-serif-medium", Typeface.BOLD)
          maxLines = 1
          ellipsize = TextUtils.TruncateAt.END
        }
      val textCol =
        LinearLayout(context).apply {
          orientation = LinearLayout.VERTICAL
          addView(title)
          addView(
            fileLine,
            LinearLayout.LayoutParams(
              LinearLayout.LayoutParams.MATCH_PARENT,
              LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = px(2f) },
          )
        }
      val head =
        LinearLayout(context).apply {
          orientation = LinearLayout.HORIZONTAL
          gravity = Gravity.CENTER_VERTICAL
          addView(grid, LinearLayout.LayoutParams(px(28f), px(28f)))
          addView(
            textCol,
            LinearLayout.LayoutParams(0, LinearLayout.LayoutParams.WRAP_CONTENT, 1f).apply {
              marginStart = px(12f)
            },
          )
        }
      val card =
        LinearLayout(context).apply {
          orientation = LinearLayout.VERTICAL
          setPadding(px(18f), px(16f), px(18f), px(16f))
          elevation = dp(12f)
          background =
            GradientDrawable().apply {
              setColor(surface)
              setStroke(px(1f), border)
              cornerRadius = dp(14f)
            }
          addView(head)
          addView(
            bar,
            LinearLayout.LayoutParams(LinearLayout.LayoutParams.MATCH_PARENT, px(6f)).apply {
              topMargin = px(12f)
            },
          )
          addView(
            metaRow,
            LinearLayout.LayoutParams(
              LinearLayout.LayoutParams.MATCH_PARENT,
              LinearLayout.LayoutParams.WRAP_CONTENT,
            ).apply { topMargin = px(6f) },
          )
        }
      val maxW = (resources.displayMetrics.widthPixels - px(48f)).coerceAtLeast(px(160f))
      val width = minOf(px(284f), maxW)
      addView(card, LayoutParams(width, LayoutParams.WRAP_CONTENT, Gravity.CENTER))
    }

    fun update(name: String, copied: Long, total: Long) {
      if (name.isNotEmpty()) {
        fileLine.text = name
        fileLine.visibility = View.VISIBLE
      }
      if (total > 0L) {
        val clamped = copied.coerceIn(0L, total)
        val fraction = clamped.toFloat() / total.toFloat()
        val pct = ((clamped * 100L) / total).toInt().coerceIn(0, 100)
        bar.visibility = View.VISIBLE
        bar.setFraction(fraction)
        metaRow.visibility = View.VISIBLE
        bytesLine.text =
          "${Formatter.formatShortFileSize(context, clamped)} / ${Formatter.formatShortFileSize(context, total)}"
        percentLine.text = "$pct%"
        percentLine.visibility = View.VISIBLE
      } else if (copied > 0L) {
        bar.visibility = View.GONE
        metaRow.visibility = View.VISIBLE
        bytesLine.text = Formatter.formatShortFileSize(context, copied)
        percentLine.visibility = View.GONE
      }
    }

    fun stop() = grid.stop()

    private fun dp(value: Float) = value * resources.displayMetrics.density
    private fun px(value: Float) = dp(value).toInt().coerceAtLeast(1)

    private inner class ProgressBarView(context: Context) : View(context) {
      private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
      private val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.STROKE }
      private val rect = RectF()
      private var fraction = 0f

      fun setFraction(value: Float) {
        val next = value.coerceIn(0f, 1f)
        if (next == fraction) return
        fraction = next
        invalidate()
      }

      override fun onDraw(canvas: Canvas) {
        val w = width.toFloat()
        val h = height.toFloat()
        if (w <= 0f || h <= 0f) return
        val r = h / 2f
        val inset = dp(0.5f)
        rect.set(inset, inset, w - inset, h - inset)
        paint.color = track
        canvas.drawRoundRect(rect, r, r, paint)
        stroke.color = border
        stroke.strokeWidth = dp(1f)
        canvas.drawRoundRect(rect, r, r, stroke)
        val fill = (w * fraction).coerceIn(0f, w)
        if (fill > 0f) {
          val fillW = maxOf(fill, h).coerceAtMost(w)
          val start = if (layoutDirection == View.LAYOUT_DIRECTION_RTL) w - fillW else 0f
          rect.set(start, 0f, start + fillW, h)
          paint.color = accent
          canvas.drawRoundRect(rect, r, r, paint)
        }
      }
    }

    private inner class Grid(context: Context) : View(context) {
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

      override fun onDraw(canvas: Canvas) {
        val side = dp(8f)
        val gap = dp(2f)
        val radius = dp(2f)
        for (index in 0 until 9) {
          val x = (index % 3) * (side + gap)
          val y = (index / 3) * (side + gap)
          cell.set(x, y, x + side, y + side)
          paint.color = mix(border, accent, light(at, STEP[index]))
          canvas.drawRoundRect(cell, radius, radius, paint)
        }
      }
    }
  }

  companion object {
    // The largest file opened from another app: an exported world or modpack (the core's
    // `IMPORT_ZIP_MAX`).
    const val OPENED_MAX = 8L * 1024 * 1024 * 1024
    private val COPYING = Any()
    // The number of the newest open; older ones stop at their next step.
    private val NEWEST = AtomicLong(0)
    private const val SHOW_DELAY_MS = 200L
    private const val PROGRESS_INTERVAL_MS = 64L
    private const val ROUND_MS = 810L
    private val STEP = intArrayOf(0, 1, 2, 7, 8, 3, 6, 5, 4)

    private fun light(at: Float, step: Int): Float {
      val phase = (((at - step * 90f) % ROUND_MS) + ROUND_MS) % ROUND_MS / ROUND_MS
      return when {
        phase <= 0.11f -> 1f
        phase >= 0.33f -> 0f
        else -> 1f - (phase - 0.11f) / 0.22f
      }
    }

    private fun mix(from: Int, to: Int, amount: Float): Int {
      val a = amount.coerceIn(0f, 1f)
      fun part(shift: Int) = (((from shr shift) and 0xff) * (1 - a) + ((to shr shift) and 0xff) * a).toInt()
      return Color.rgb(part(16), part(8), part(0))
    }
  }
}
