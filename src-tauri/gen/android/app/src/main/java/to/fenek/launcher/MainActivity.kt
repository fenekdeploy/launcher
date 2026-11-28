package to.fenek.launcher

import android.os.Bundle
import android.view.View
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat

class MainActivity : TauriActivity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    // A crash in the app's own code is kept for the next start's record.
    LauncherExit.keepCrashes(applicationContext)
    // Light icons on the rail's dark green, which also fills the bars' strips.
    val bars = SystemBarStyle.dark(getColor(R.color.system_bars))
    enableEdgeToEdge(statusBarStyle = bars, navigationBarStyle = bars)
    super.onCreate(savedInstanceState)
    // The interface stays clear of the status bar, the navigation bar, a camera cutout
    // and the keyboard: the page gets the space between them, as on a computer.
    val content = findViewById<View>(android.R.id.content)
    content.setBackgroundColor(getColor(R.color.system_bars))
    ViewCompat.setOnApplyWindowInsetsListener(content) { view, insets ->
      val clear =
        insets.getInsets(
          WindowInsetsCompat.Type.systemBars() or
            WindowInsetsCompat.Type.displayCutout() or
            WindowInsetsCompat.Type.ime(),
        )
      view.setPadding(clear.left, clear.top, clear.right, clear.bottom)
      WindowInsetsCompat.CONSUMED
    }
  }
}
