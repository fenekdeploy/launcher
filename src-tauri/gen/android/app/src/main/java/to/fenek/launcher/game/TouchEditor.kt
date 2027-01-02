package to.fenek.launcher.game

import android.app.Activity
import android.annotation.SuppressLint
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Point
import android.graphics.Rect
import android.os.Build
import android.os.Bundle
import android.os.SystemClock
import android.util.Log
import android.view.KeyEvent
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.activity.ComponentActivity
import androidx.activity.OnBackPressedCallback
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import java.io.File
import kotlin.math.max
import kotlin.math.min
import org.json.JSONArray
import org.json.JSONObject

// One installation's touch controls in the launcher:
// the game screen's own view with no game behind it, so the launcher moves,
// draws and reads the buttons exactly as the game does.
internal class TouchPlan(val dir: File, val words: TouchWords, val mods: List<ModKey>, val picture: File?) {
  // The controls as this installation's game screen would have them.
  fun controls(context: Context) =
    TouchControls(context, NoGame) { true }.also {
      it.words = words
      it.modKeys = mods
      it.options = File(dir, "options.txt")
    }

  companion object {
    // From the core (commands/touch.rs): paths inside the app only.
    fun from(context: Context, json: JSONObject): TouchPlan {
      val own = { path: String -> GameLaunch.own(context, path) }
      val scratch = own(json.getString("scratch"))
      val dir = own(json.getString("dir"))
      check(dir.isDirectory) { "no game folder" }
      // Android reads a JSON null as the word "null" with optString.
      // A background that is not right costs the background alone.
      val picture =
        try {
          if (json.isNull("picture")) null else own(json.getString("picture"))
        } catch (e: Exception) {
          null
        }
      val mods = ModKey.from(json.optJSONArray("mods"), scratch, own)
      return TouchPlan(dir, TouchWords.from(json.optJSONObject("words")), mods, picture)
    }
  }
}

internal object TouchPictures {
  private const val MOST = 9

  // The phone held across, in pixels, and its cut-outs then, as the game screen has them.
  private fun screen(activity: Activity): Pair<Point, Rect> {
    val size = Point()
    if (Build.VERSION.SDK_INT >= 30) {
      val bounds = activity.windowManager.maximumWindowMetrics.bounds
      size.set(bounds.width(), bounds.height())
    } else {
      @Suppress("DEPRECATION") activity.windowManager.defaultDisplay.getRealSize(size)
    }
    val cut = if (Build.VERSION.SDK_INT >= 28) activity.window.decorView.rootWindowInsets?.displayCutout else null
    val here = Rect(cut?.safeInsetLeft ?: 0, cut?.safeInsetTop ?: 0, cut?.safeInsetRight ?: 0, cut?.safeInsetBottom ?: 0)
    if (size.x >= size.y) return size to here
    // Upright: its top is the left side of the phone held across.
    return Point(size.y, size.x) to Rect(here.top, here.right, here.bottom, here.left)
  }

  // `layouts`: a layout's JSON each, or null for the one the installation has. One that is
  // not right has no picture.
  fun of(activity: Activity, plan: TouchPlan, layouts: JSONArray): JSONObject {
    val (size, cut) = screen(activity)
    val read =
      (0 until min(layouts.length(), MOST)).map { i ->
        layouts.optJSONObject(i)?.let {
          try {
            TouchLayout.parse(it.toString())
          } catch (e: Exception) {
            TouchLayout()
          }
        }
      }
    val density = activity.resources.displayMetrics.density.toDouble()
    val pictures = JSONArray()
    for (items in plan.controls(activity).pictures(read, size.x, size.y, cut)) {
      val list = JSONArray()
      for (item in items) {
        val kind = when (item.kind) { GamePreview.BASE -> "base"; GamePreview.CROSS -> "cross"; else -> "key" }
        val one =
          JSONObject()
            .put("kind", kind)
            .put("x", item.at.left.toDouble())
            .put("y", item.at.top.toDouble())
            .put("w", item.at.width().toDouble())
            .put("h", item.at.height().toDouble())
            .put("seen", item.seen.toDouble())
        item.icon?.let { one.put("icon", it) }
        item.word?.let { one.put("word", it) }
        list.put(one)
      }
      pictures.put(list)
    }
    return JSONObject()
      .put("width", size.x / density)
      .put("height", size.y / density)
      .put("density", density)
      .put("cut", JSONArray(listOf(cut.left / density, cut.top / density, cut.right / density, cut.bottom / density)))
      .put("pictures", pictures)
  }
}

// The editor's screen: the installation's last screenshot with the controls' editor over it,
// in the window GameActivity has (cut-outs, hidden bars, held across), so a share of the
// screen is the same place in both.
class TouchEditorActivity : ComponentActivity() {
  private var controls: TouchControls? = null
  private var lastBack = 0L
  // Who asked for this screen, told as it closes whether the layout was kept.
  private var mine: ((Boolean) -> Unit)? = null

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    // Android made the screen again after it ended the app: what was moved is gone, and so
    // is the plan.
    val (plan, asked) = next ?: return finish()
    next = null
    mine = asked
    shown = this
    if (Build.VERSION.SDK_INT >= 28) {
      window.attributes.layoutInDisplayCutoutMode = WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
    }
    WindowCompat.setDecorFitsSystemWindows(window, false)
    WindowInsetsControllerCompat(window, window.decorView).apply {
      hide(WindowInsetsCompat.Type.systemBars())
      systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    }
    val behind = ImageView(this)
    behind.scaleType = ImageView.ScaleType.CENTER_CROP
    val made = plan.controls(this)
    made.onEditorClosed = { kept ->
      answer(kept)
      finish()
    }
    controls = made
    setContentView(
      FrameLayout(this).apply {
        addView(behind)
        addView(made)
      },
    )
    made.requestFocus()
    onBackPressedDispatcher.addCallback(this, object : OnBackPressedCallback(true) { override fun handleOnBackPressed() = back() })
    Thread {
      val picture = plan.picture?.let { shown(it) }
      runOnUiThread { if (picture != null && !isDestroyed) behind.setImageBitmap(picture) }
    }.start()
    Log.i("LauncherGame", "touch editor: open in the launcher")
  }

  override fun onDestroy() {
    if (shown === this) shown = null
    answer(false)
    super.onDestroy()
  }

  private fun answer(kept: Boolean) {
    mine?.invoke(kept)
    mine = null
  }

  // Some phones send two for one press, as to the game screen.
  private fun back() {
    val now = SystemClock.uptimeMillis()
    if (now - lastBack < 400) return
    lastBack = now
    controls?.leaveEditing() ?: finish()
  }

  override fun dispatchKeyEvent(event: KeyEvent): Boolean {
    if (event.keyCode != KeyEvent.KEYCODE_ESCAPE) return super.dispatchKeyEvent(event)
    if (event.action == KeyEvent.ACTION_UP && !event.isCanceled) back()
    return true
  }

  // A picture no larger than the screen needs; none when it can't be read.
  private fun shown(file: File): Bitmap? =
    try {
      val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      BitmapFactory.decodeFile(file.path, size)
      if (size.outWidth !in 1..MOST_SIDE || size.outHeight !in 1..MOST_SIDE) {
        null
      } else {
        var step = 1
        while (max(size.outWidth, size.outHeight) / (step * 2) >= SIDE) step *= 2
        BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = step })
      }
    } catch (e: Exception) {
      null
    } catch (e: OutOfMemoryError) {
      null
    }

  internal companion object {
    private const val MOST_SIDE = 16_384
    private const val SIDE = 1280

    // What the next screen edits and who waits for it, until it is made; touched on the
    // screen's thread only.
    private var next: Pair<TouchPlan, (Boolean) -> Unit>? = null
    // The screen open now, cleared as it ends.
    @SuppressLint("StaticFieldLeak") private var shown: TouchEditorActivity? = null

    // Started from the launcher's screen of now, with the answer kept here: a result goes
    // to the screen the app's plugins were made with, which a weak phone closes for the
    // game (MainActivity.closeForGame).
    fun open(from: Activity, plan: TouchPlan, answer: (Boolean) -> Unit) {
      shown?.finish()
      next?.second?.invoke(false)
      next = plan to answer
      try {
        from.startActivity(Intent(from, TouchEditorActivity::class.java))
      } catch (e: RuntimeException) {
        next = null
        throw e
      }
    }
  }
}
