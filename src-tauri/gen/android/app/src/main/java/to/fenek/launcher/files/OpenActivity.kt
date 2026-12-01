package to.fenek.launcher.files

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Bundle
import to.fenek.launcher.MainActivity

// «Open with» and «Share to» from another app: a browser, Telegram or Files hands
// the launcher a .mrpack, .zip, .jar or .png. This screen shows nothing: it copies the one
// document it was given into the app's cache, cache/opened/<random>/<clean name>, within
// the largest size the launcher takes, while it still holds the right to read it, and
// brings the launcher to the front. The launcher's page asks for the copy
// (`FilesPlugin.opened`) and the core decides by the file's content what it is; nothing is
// installed or started without the player's press. Only VIEW and SEND reach it (the
// manifest's filters), and it reads only the address it was given.
class OpenActivity : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    val uri = documentOf(intent)
    if (uri == null || uri.scheme != "content") {
      finish()
      return
    }
    val context = applicationContext
    Thread {
      val answer =
        try {
          FilesPlugin.copyIn(context, uri, OPENED_MAX, FilesPlugin.OPENED)
        } catch (_: Exception) {
          null
        }
      // The nullable reads: JSObject's one-argument getString gives "" for a missing key,
      // which hid a too large file's or a full disk's word behind an empty path.
      val path = answer?.getString("path", null)
      FilesPlugin.noteOpened(path, answer?.getString("problem", null))
      runOnUiThread {
        val main = Intent(context, MainActivity::class.java)
        main.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_REORDER_TO_FRONT)
        startActivity(main)
        finish()
      }
    }.start()
  }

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

  companion object {
    // The largest file opened from another app: an exported world or modpack (the core's
    // `IMPORT_ZIP_MAX`).
    const val OPENED_MAX = 8L * 1024 * 1024 * 1024
  }
}
