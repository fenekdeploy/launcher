package to.fenek.launcher.game

import android.graphics.Bitmap
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.PixelCopy
import android.view.SurfaceView

// Test Lab's try of zink (LabPlay.ZINK), in debug builds only: Test Lab sends us no
// picture, and on the lab's Adreno 720 Turnip's tiles left most of the frame black while the
// game counted its frames as usual. So the frame on the screen is read a few times in the
// world, and the log says how many of its points are black and how many colours they have.
object ZinkLab {
  private const val SIDE = 16
  private val LOOKS = listOf(150L, 210L, 270L)

  @JvmStatic
  fun run(surface: SurfaceView) {
    val main = Handler(Looper.getMainLooper())
    for (at in LOOKS) main.postDelayed({ look(surface, main) }, at * 1000)
  }

  private fun look(surface: SurfaceView, main: Handler) {
    if (!surface.holder.surface.isValid) {
      Log.i("game", "zink lab: no window")
      return
    }
    val picture = Bitmap.createBitmap(SIDE * 20, SIDE * 10, Bitmap.Config.ARGB_8888)
    try {
      PixelCopy.request(surface, picture, { result -> say(result, picture) }, main)
    } catch (e: IllegalArgumentException) {
      Log.i("game", "zink lab: the window went")
    }
  }

  private fun say(result: Int, picture: Bitmap) {
    if (result != PixelCopy.SUCCESS) {
      Log.i("game", "zink lab: no picture, $result")
      return
    }
    val points =
      (0 until SIDE * SIDE).map {
        picture.getPixel((it % SIDE) * 20 + 10, (it / SIDE) * 10 + 5)
      }
    val black = points.count { Color.red(it) + Color.green(it) + Color.blue(it) < 24 }
    Log.i("game", "zink lab: ${points.size} points, $black black, ${points.toSet().size} colours")
  }
}
