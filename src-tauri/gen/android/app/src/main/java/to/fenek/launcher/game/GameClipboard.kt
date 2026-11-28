package to.fenek.launcher.game

import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.view.Choreographer

// The game and the system's clipboard (stage 4): what
// the game copies (coordinates, a command, a sign's text) goes to the system's clipboard;
// the system's clipboard is read only when the player pastes with Ctrl+V, never because
// the game or a mod asks. Pasting from the on-screen keyboard needs neither: the keyboard
// types the text.
class GameClipboard(private val context: Context) {
  private val clipboard = context.getSystemService(ClipboardManager::class.java)
  private var copies = GameHost.copies()

  private val frame = object : Choreographer.FrameCallback {
    override fun doFrame(frameTimeNanos: Long) {
      val now = GameHost.copies()
      if (now != copies) {
        copies = now
        val text = GameHost.copied()?.toString(Charsets.UTF_8)
        if (text != null) {
          try {
            clipboard?.setPrimaryClip(ClipData.newPlainText("Minecraft", text))
          } catch (e: RuntimeException) {
            // The system refused (too large, or no clipboard service): the game keeps its own.
          }
        }
      }
      Choreographer.getInstance().postFrameCallback(this)
    }
  }

  fun start() = Choreographer.getInstance().postFrameCallback(frame)

  fun stop() = Choreographer.getInstance().removeFrameCallback(frame)

  // Before the game sees Ctrl+V: the system's clipboard as text, at most 64 KiB of valid UTF-8.
  fun paste() {
    val text =
      try {
        clipboard?.primaryClip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(context)?.toString()
      } catch (e: RuntimeException) {
        null
      } ?: return
    GameHost.paste(utf8Prefix(text, MAX_BYTES))
  }

  private companion object {
    const val MAX_BYTES = 1 shl 16

    fun utf8Prefix(text: String, maxBytes: Int): ByteArray {
      var chars = text.length.coerceAtMost(maxBytes)
      if (chars > 0 && chars < text.length && text[chars - 1].isHighSurrogate()) {
        chars--
      }
      val bytes = text.substring(0, chars).toByteArray(Charsets.UTF_8)
      if (bytes.size <= maxBytes) return bytes
      var end = maxBytes
      while (end > 0 && (bytes[end].toInt() and 0xC0) == 0x80) {
        end--
      }
      return bytes.copyOf(end)
    }
  }
}
