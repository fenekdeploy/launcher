package to.fenek.launcher.update

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller

// Android's installer's answer to a launcher update (UpdatePlugin.kt). Not exported: only
// the system, through the session's own PendingIntent, reaches it, so the screen it opens
// is the one the installer gave. When the installer wants the player's word,
// its confirmation screen opens; the installer's own screen then says how it ended and
// offers to open the new version. Nothing here is logged.
class UpdateReceiver : BroadcastReceiver() {
  override fun onReceive(context: Context, intent: Intent) {
    val status = intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)
    if (status != PackageInstaller.STATUS_PENDING_USER_ACTION) return
    val confirm =
      if (android.os.Build.VERSION.SDK_INT >= 33) {
        intent.getParcelableExtra(Intent.EXTRA_INTENT, Intent::class.java)
      } else {
        @Suppress("DEPRECATION") intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT)
      } ?: return
    try {
      context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
    } catch (e: Exception) {
      // No screen to ask from: the player presses Install again.
    }
  }
}
