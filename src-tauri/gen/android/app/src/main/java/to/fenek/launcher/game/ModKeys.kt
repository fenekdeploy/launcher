package to.fenek.launcher.game

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.view.KeyEvent
import java.io.File
import org.json.JSONArray

// A mod's key that gets a button, as the core's
// game launch names it: the mod's ID, the key's ID in `options.txt`, the key it has until the
// game wrote one, whether it is held, the button's word and the mod's own picture.
class ModKey(val id: String, val key: String, val usual: String?, val hold: Boolean, val name: String, val picture: Bitmap?) {
  companion object {
    private const val MOST = 24
    private const val MOST_BYTES = 512 * 1024L
    private const val MOST_SIDE = 2048
    private const val SIDE = 128
    private val ID = Regex("^[a-z0-9_-]{1,64}$")
    private val KEY = Regex("^[A-Za-z0-9._-]{1,96}$")
    private val PICTURE = Regex("^mod-key-\\d{1,2}\\.png$")

    // The launch's list; one that is not right is left out. `own` checks that a path is the
    // app's, and a picture must lie in the run's folder.
    fun from(list: JSONArray?, run: File, own: (String) -> File): List<ModKey> {
      if (list == null) return listOf()
      val found = ArrayList<ModKey>()
      for (i in 0 until minOf(list.length(), MOST)) {
        val one = list.optJSONObject(i) ?: continue
        val id = one.optString("id")
        val key = one.optString("key")
        val name = one.optString("name")
        if (!ID.matches(id) || !KEY.matches(key) || found.any { it.id == id }) continue
        if (name.isBlank() || name.length > 64 || name.any { it < ' ' }) continue
        val usual = if (one.isNull("usual")) null else one.optString("usual")
        val picture = if (one.isNull("icon")) null else picture(one.optString("icon"), run, own)
        found.add(ModKey(id, key, usual, one.optBoolean("hold", false), name, picture))
      }
      return found
    }

    private fun picture(path: String, run: File, own: (String) -> File): Bitmap? =
      try {
        val file = own(path)
        val there = file.parentFile == run.canonicalFile && PICTURE.matches(file.name) && file.isFile && file.length() <= MOST_BYTES
        if (there) small(file) else null
      } catch (e: Exception) {
        null
      }

    private fun small(file: File): Bitmap? {
      val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      BitmapFactory.decodeFile(file.path, size)
      if (size.outWidth !in 1..MOST_SIDE || size.outHeight !in 1..MOST_SIDE) return null
      var step = 1
      while (maxOf(size.outWidth, size.outHeight) / (step * 2) >= SIDE) step *= 2
      return BitmapFactory.decodeFile(file.path, BitmapFactory.Options().apply { inSampleSize = step })
    }

    // The keys a mod's key is pressed with, as `options.txt` says (`lines`): none when it
    // has no key, or one this screen does not send.
    fun codes(lines: List<String>, key: String, usual: String?): List<Int> {
      val start = "key_$key:"
      val said = lines.firstOrNull { it.startsWith(start) }?.substring(start.length)?.trim() ?: usual ?: return listOf()
      // Forge writes a modifier after the key: `key.keyboard.b:CONTROL`, `48:SHIFT`.
      val words = said.split(':')
      val code = code(words[0]) ?: return listOf()
      val with =
        when (words.getOrNull(1)) {
          "CONTROL" -> KeyEvent.KEYCODE_CTRL_LEFT
          "SHIFT" -> KeyEvent.KEYCODE_SHIFT_LEFT
          "ALT" -> KeyEvent.KEYCODE_ALT_LEFT
          else -> null
        }
      return listOfNotNull(with, code)
    }

    private fun code(word: String): Int? {
      if (word.startsWith("key.keyboard.")) return NAMED[word.substring(13)]
      if (word.startsWith("key.mouse.")) return MOUSE[word.substring(10)]
      // Before 1.13 a number of LWJGL 2; the mouse's buttons are -100 and up.
      val number = word.toIntOrNull() ?: return null
      return if (number < 0) TouchLayout.MOUSE.take(3).getOrNull(number + 100) else OLD[number]
    }

    private val MOUSE =
      mapOf("left" to TouchLayout.MOUSE_LEFT, "right" to TouchLayout.MOUSE_RIGHT, "middle" to TouchLayout.MOUSE_MIDDLE)

    private val NAMED: Map<String, Int> =
      ('a'..'z').associate { it.toString() to KeyEvent.KEYCODE_A + (it - 'a') } +
        ('0'..'9').associate { it.toString() to KeyEvent.KEYCODE_0 + (it - '0') } +
        (1..12).associate { "f$it" to KeyEvent.KEYCODE_F1 + (it - 1) } +
        mapOf(
          "space" to KeyEvent.KEYCODE_SPACE,
          "enter" to KeyEvent.KEYCODE_ENTER,
          "backspace" to KeyEvent.KEYCODE_DEL,
          "tab" to KeyEvent.KEYCODE_TAB,
          "left.shift" to KeyEvent.KEYCODE_SHIFT_LEFT,
          "left.control" to KeyEvent.KEYCODE_CTRL_LEFT,
          "left.alt" to KeyEvent.KEYCODE_ALT_LEFT,
          "up" to KeyEvent.KEYCODE_DPAD_UP,
          "down" to KeyEvent.KEYCODE_DPAD_DOWN,
          "left" to KeyEvent.KEYCODE_DPAD_LEFT,
          "right" to KeyEvent.KEYCODE_DPAD_RIGHT,
          "grave.accent" to KeyEvent.KEYCODE_GRAVE,
          "minus" to KeyEvent.KEYCODE_MINUS,
          "equal" to KeyEvent.KEYCODE_EQUALS,
          "left.bracket" to KeyEvent.KEYCODE_LEFT_BRACKET,
          "right.bracket" to KeyEvent.KEYCODE_RIGHT_BRACKET,
          "semicolon" to KeyEvent.KEYCODE_SEMICOLON,
          "apostrophe" to KeyEvent.KEYCODE_APOSTROPHE,
          "comma" to KeyEvent.KEYCODE_COMMA,
          "period" to KeyEvent.KEYCODE_PERIOD,
          "slash" to KeyEvent.KEYCODE_SLASH,
          "backslash" to KeyEvent.KEYCODE_BACKSLASH,
        )

    // LWJGL 2's numbers, which are a keyboard's scan codes: its rows from left to right.
    private val OLD: Map<Int, Int> =
      HashMap<Int, Int>().apply {
        fun row(from: Int, letters: String) = letters.forEachIndexed { i, c -> put(from + i, NAMED.getValue(c.toString())) }
        row(2, "1234567890")
        row(16, "qwertyuiop")
        row(30, "asdfghjkl")
        row(44, "zxcvbnm")
        for (i in 0 until 10) put(59 + i, KeyEvent.KEYCODE_F1 + i)
        put(87, KeyEvent.KEYCODE_F11)
        put(88, KeyEvent.KEYCODE_F12)
        for ((number, name) in
          mapOf(
            12 to "minus", 13 to "equal", 14 to "backspace", 15 to "tab", 26 to "left.bracket", 27 to "right.bracket",
            28 to "enter", 29 to "left.control", 39 to "semicolon", 40 to "apostrophe", 41 to "grave.accent",
            42 to "left.shift", 43 to "backslash", 51 to "comma", 52 to "period", 53 to "slash", 56 to "left.alt",
            57 to "space", 200 to "up", 203 to "left", 205 to "right", 208 to "down",
          )) put(number, NAMED.getValue(name))
      }
  }
}
