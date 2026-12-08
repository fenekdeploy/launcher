package to.fenek.launcher

import android.app.Activity
import android.content.Intent
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.net.Uri
import android.provider.Settings
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import android.widget.Button
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView

// A WebView too old for the launcher's page: the page
// would stay white, so the core (src-tauri/src/phone_webview.rs) asks for this screen on
// top of it, in the launcher's language. It says what to update and opens it in Google
// Play, or in the phone's settings where there is no Play; "Close" ends the launcher.
object OldWebView {
  /** The phone's WebView: its package, its name as the phone shows it, its version. */
  fun current(activity: Activity): Triple<String, String, String>? {
    val info = WebView.getCurrentWebViewPackage() ?: return null
    val label =
      try {
        info.applicationInfo?.loadLabel(activity.packageManager)?.toString()
      } catch (e: RuntimeException) {
        null
      }
    return Triple(info.packageName, label ?: info.packageName, info.versionName ?: "")
  }

  class Words(
    val title: String,
    val body: String,
    val facts: String,
    val store: String,
    val settings: String,
    val close: String,
    val tip: String,
  )

  fun show(activity: Activity, words: Words, pkg: String) {
    if (activity.isFinishing || activity.isDestroyed) return
    val dark =
      (activity.resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK) ==
        Configuration.UI_MODE_NIGHT_YES
    // Workbench colours (src/styles/tokens.css), light and dark.
    val ground = if (dark) 0xFF0F1712.toInt() else 0xFFF3F5F0.toInt()
    val ink = if (dark) 0xFFE6EFE9.toInt() else 0xFF15231C.toInt()
    val ink2 = if (dark) 0xFFC9D8CF.toInt() else 0xFF2F4A3C.toInt()
    val muted = if (dark) 0xFF8FA197.toInt() else 0xFF5B6B61.toInt()
    val surface = if (dark) 0xFF18231C.toInt() else Color.WHITE
    val border = if (dark) 0xFF2C3A31.toInt() else 0xFFD6DED8.toInt()
    val accent = if (dark) 0xFF2F9A63.toInt() else 0xFF1E7A4C.toInt()
    val accentText = if (dark) 0xFF7FD3A5.toInt() else 0xFF1E7A4C.toInt()

    fun dp(value: Int) =
      TypedValue.applyDimension(
          TypedValue.COMPLEX_UNIT_DIP,
          value.toFloat(),
          activity.resources.displayMetrics,
        )
        .toInt()
    fun box(fill: Int, line: Int, radius: Int) =
      GradientDrawable().apply {
        setColor(fill)
        cornerRadius = dp(radius).toFloat()
        if (line != 0) setStroke(dp(1), line)
      }
    fun label(words: String, size: Float, color: Int, bold: Boolean = false) =
      TextView(activity).apply {
        text = words
        setTextColor(color)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, size)
        gravity = Gravity.CENTER
        if (bold) typeface = Typeface.DEFAULT_BOLD
      }
    fun button(words: String, main: Boolean, act: () -> Unit) =
      Button(activity).apply {
        text = words
        isAllCaps = false
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 15f)
        typeface = Typeface.DEFAULT_BOLD
        setTextColor(if (main) Color.WHITE else accentText)
        background = if (main) box(accent, 0, 10) else box(Color.TRANSPARENT, border, 10)
        stateListAnimator = null
        setOnClickListener { act() }
        layoutParams =
          LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, dp(48)).apply {
            topMargin = dp(8)
          }
      }

    val tip =
      label(words.tip, 14f, ink, false).apply {
        gravity = Gravity.START
        background = box(surface, border, 12)
        setPadding(dp(12), dp(12), dp(12), dp(12))
        visibility = View.GONE
      }
    val middle =
      LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        gravity = Gravity.CENTER_HORIZONTAL
        addView(
          ImageView(activity).apply { setImageResource(R.drawable.fenek_think) },
          LinearLayout.LayoutParams(dp(128), dp(128)),
        )
        val gap = { v: View, top: Int ->
          addView(
            v,
            LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
              )
              .apply { topMargin = dp(top) },
          )
        }
        gap(label(words.title, 22f, ink, true), 12)
        gap(label(words.body, 15f, ink2), 10)
        gap(label(words.facts, 13f, muted), 10)
        gap(tip, 12)
      }
    val question =
      Button(activity).apply {
        text = "?"
        setTextColor(ink2)
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 17f)
        background = box(surface, border, 22)
        stateListAnimator = null
        setOnClickListener {
          tip.visibility = if (tip.visibility == View.VISIBLE) View.GONE else View.VISIBLE
        }
      }
    val hasStore = store(pkg).resolveActivity(activity.packageManager) != null
    val column =
      LinearLayout(activity).apply {
        orientation = LinearLayout.VERTICAL
        setPadding(dp(16), dp(16), dp(16), dp(16))
        addView(
          question,
          LinearLayout.LayoutParams(dp(44), dp(44)).apply { gravity = Gravity.END },
        )
        addView(
          ScrollView(activity).apply {
            isFillViewport = true
            addView(
              FrameLayout(activity).apply {
                addView(
                  middle,
                  FrameLayout.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT,
                    Gravity.CENTER,
                  ),
                )
              }
            )
          },
          LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, 0, 1f),
        )
        addView(
          button(if (hasStore) words.store else words.settings, true) {
            val settings =
              Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.parse("package:$pkg"))
            val tries = if (hasStore) listOf(store(pkg), settings) else listOf(settings)
            val opened =
              tries.any { open ->
                try {
                  activity.startActivity(open.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                  true
                } catch (e: RuntimeException) {
                  false
                }
              }
            if (!opened) tip.visibility = View.VISIBLE
          }
        )
        addView(button(words.close, false) { activity.finishAndRemoveTask() })
      }
    val screen =
      FrameLayout(activity).apply {
        setBackgroundColor(ground)
        isClickable = true
        fitsSystemWindows = true
        addView(column)
      }
    activity.addContentView(
      screen,
      ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
    )
  }

  private fun store(pkg: String) =
    Intent(Intent.ACTION_VIEW, Uri.parse("market://details?id=$pkg")).setPackage(
      "com.android.vending"
    )
}
