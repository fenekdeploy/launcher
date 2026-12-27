package to.fenek.launcher.game

import android.util.Log
import android.view.KeyEvent
import kotlin.math.abs

// The arrow's arithmetic in the menus and the player's own buttons in a layout's
// file checked on a real phone, in debug builds only:
// the game screen runs these as it opens and says how many passed, and the phone lab's play
// test (.github/android-lab/play.mjs) fails on any that did not. The release build has none.
object PointerChecks {
  private fun near(a: Float, b: Float) = abs(a - b) < 0.001f

  private val checks: List<Pair<String, () -> Boolean>> =
    listOf(
      // A slow finger moves the arrow by its own way times the speed.
      "slow is the speed" to { near(PointerMath.gain(1f, 0f, 10, 100), 1f) && near(PointerMath.gain(1f, 0f, 10, 200), 2f) },
      // A quick one goes further, never more than MOST_GAIN times, and never slower.
      "fast goes further" to {
        val slow = PointerMath.gain(1f, 0f, 10, 100)
        val mid = PointerMath.gain(10f, 0f, 10, 100)
        val fast = PointerMath.gain(100f, 0f, 10, 100)
        mid > slow && fast > mid && near(fast, 2.5f) && near(PointerMath.gain(1000f, 0f, 1, 100), 2.5f)
      },
      // No time between two moves (two events in one frame) is the plain speed.
      "no time is plain" to { near(PointerMath.gain(50f, 50f, 0, 150), 1.5f) },
      // A speed out of bounds is held to them.
      "speed bounded" to { near(PointerMath.gain(1f, 0f, 10, 10), 0.5f) && near(PointerMath.gain(1f, 0f, 10, 900), 2f) },
      // The arrow stays on the screen.
      "kept on screen" to {
        val (x, y) = PointerMath.moved(10f, 10f, -100f, 5000f, 1f, 800f, 400f)
        near(x, 0f) && near(y, 399f)
      },
      "moves by the gain" to {
        val (x, y) = PointerMath.moved(100f, 100f, 10f, -20f, 2f, 800f, 400f)
        near(x, 120f) && near(y, 60f)
      },
      // A tap is short and still; a hold is long and still; a slide is neither.
      "tap" to { PointerMath.tap(100, 2f, 3f) && !PointerMath.tap(300, 0f, 0f) && !PointerMath.tap(100, 9f, 0f) && !PointerMath.tap(100, 6f, 6f) },
      "hold" to { PointerMath.hold(300, 1f, 1f) && !PointerMath.hold(299, 0f, 0f) && !PointerMath.hold(500, 20f, 0f) },
      // Preferences as anyone could have written them: junk is the usual value.
      "settings junk" to {
        val junk = PointerSettings.from(mapOf("pointerArrow" to "yes", "pointerSize" to 999, "pointerSpeed" to 60))
        val kept = PointerSettings.from(mapOf("pointerArrow" to true, "pointerSize" to 36, "pointerSpeed" to 175))
        junk == PointerSettings() && kept == PointerSettings(true, 36, 175) && PointerSettings.from(emptyMap<String, Any>()) == PointerSettings()
      },
      "settings round trip" to {
        val s = PointerSettings(true, 20, 50, false)
        PointerSettings.from(s.values()) == s && PointerSettings().snap && !PointerSettings.from(mapOf("pointerSnap" to false)).snap
      },
      // The skins mod's line of slots: what it writes is read, anything else is none.
      "slots read" to {
        val slots = GameSlots.from("427 240 133 54 151 54\n")
        slots != null && slots.width == 427 && slots.corners.contentEquals(intArrayOf(133, 54, 151, 54))
      },
      "slots junk" to {
        listOf("", "\n", "427 240", "427 240 133", "427 240 133 -5", "0 240 1 1", "427 240 500 54", "427 240 1 999",
          "427 240 1x 2", "9999999 2 1 1", "427  240 1 1", "427 240 " + "1 1 ".repeat(GameSlots.MOST + 1))
          .all { GameSlots.from(it) == null }
      },
      // In a slot (or just round it) the arrow goes to its middle; between slots it stays.
      // The view is twice the menus' size here, so a unit is two pixels.
      "snap to the middle" to {
        val slots = GameSlots(400, 200, intArrayOf(100, 50, 118, 50))
        val inSlot = PointerSnap.snapped(slots, 202f, 102f, 800f, 400f)
        val nextOne = PointerSnap.snapped(slots, 237f, 130f, 800f, 400f)
        val round = PointerSnap.snapped(slots, 199f, 99f, 800f, 400f)
        inSlot != null && near(inSlot.first, 216f) && near(inSlot.second, 116f) &&
          nextOne != null && near(nextOne.first, 252f) && near(nextOne.second, 116f) &&
          round != null && near(round.first, 216f)
      },
      "no slot stays" to {
        val slots = GameSlots(400, 200, intArrayOf(100, 50))
        PointerSnap.snapped(slots, 100f, 100f, 800f, 400f) == null && PointerSnap.snapped(null, 202f, 102f, 800f, 400f) == null &&
          PointerSnap.snapped(slots, 202f, 102f, 0f, 400f) == null
      },
      // A button of the player's own keeps the keys it presses together and where it is.
      "own keys round trip" to {
        val layout = TouchLayout()
        layout.keys.add(TouchLayout.Key(listOf(KeyEvent.KEYCODE_SHIFT_LEFT, TouchLayout.MOUSE_LEFT), 0.5f, 0.5f, 1f, where = TouchLayout.IN_MENUS))
        layout.keys.add(TouchLayout.Key(listOf(KeyEvent.KEYCODE_M), 0.4f, 0.5f, 1f, mode = TouchLayout.TOGGLE))
        val back = TouchLayout.fromCode(TouchLayout.code(layout))?.keys
        back != null && back.size == 2 && back[0].codes == layout.keys[0].codes && back[0].where == TouchLayout.IN_MENUS &&
          back[1].codes == layout.keys[1].codes && back[1].where == TouchLayout.IN_GAME && back[1].mode == TouchLayout.TOGGLE
      },
      // As anyone could have written it: unknown keys, repeats and more than three are left
      // out, an unknown place is the world, and the wheel only works once a tap.
      "own keys junk" to {
        fun one(rest: String) =
          TouchLayout.parse("""{"version":2,"controls":{},"keys":[{"key":59,"x":0.5,"y":0.5,$rest}]}""").keys.single()
        val junk = one(""""with":[59,"x",-7,41,29,30],"where":"moon"""")
        val wheel = one(""""with":[${TouchLayout.WHEEL_UP}],"mode":"toggle","where":7""")
        val word = one(""""with":"41","where":"both"""")
        junk.codes == listOf(59) && junk.where == TouchLayout.IN_GAME &&
          wheel.codes == listOf(59, TouchLayout.WHEEL_UP) && wheel.mode == TouchLayout.ONCE && wheel.where == TouchLayout.IN_GAME &&
          word.codes == listOf(59) && word.where == TouchLayout.BOTH
      },
    )

  @JvmStatic
  fun run() {
    val failed = ArrayList<String>()
    for ((name, check) in checks) {
      val passed =
        try {
          check()
        } catch (e: RuntimeException) {
          false
        }
      if (!passed) failed.add(name)
    }
    val passed = checks.size - failed.size
    val line = "pointer checks: $passed passed, ${failed.size} failed" + if (failed.isEmpty()) "" else ": ${failed.joinToString(", ")}"
    Log.i("game", line)
  }
}
