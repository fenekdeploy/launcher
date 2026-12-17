package to.fenek.launcher.push

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.ProcessLifecycleOwner
import com.google.firebase.messaging.FirebaseMessagingService
import com.google.firebase.messaging.RemoteMessage
import to.fenek.launcher.MainActivity
import to.fenek.launcher.R

// A friend wrote or called while the launcher is closed (services/friends/src/push.rs).
// The push says only which, `chat` or `call`: the words are the launcher's own, in its
// language, kept by the core through PushPlugin. Nothing here is logged.
class PushService : FirebaseMessagingService() {
  override fun onMessageReceived(message: RemoteMessage) {
    val kind = message.data["kind"]
    if (kind != KIND_CHAT && kind != KIND_CALL) return
    // In front, the launcher's live connection shows it already.
    if (inFront()) return
    val prefs = getSharedPreferences(PushPlugin.PREFS, Context.MODE_PRIVATE)
    if (!prefs.getBoolean(PushPlugin.ON, false)) return
    val text = prefs.getString(if (kind == KIND_CALL) PushPlugin.CALL else PushPlugin.CHAT, null)
    if (text.isNullOrEmpty()) return
    val manager = NotificationManagerCompat.from(this)
    if (!manager.areNotificationsEnabled()) return
    if (Build.VERSION.SDK_INT >= 26) {
      val name = prefs.getString(PushPlugin.CHANNEL, null).takeUnless { it.isNullOrEmpty() } ?: text
      getSystemService(NotificationManager::class.java)
        ?.createNotificationChannel(
          NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_HIGH),
        )
    }
    val open =
      PendingIntent.getActivity(
        this,
        0,
        Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
      )
    val notification =
      NotificationCompat.Builder(this, CHANNEL)
        .setSmallIcon(R.drawable.ic_stat_launcher)
        .setContentTitle(text)
        .setContentIntent(open)
        .setAutoCancel(true)
        .setCategory(if (kind == KIND_CALL) NotificationCompat.CATEGORY_CALL else NotificationCompat.CATEGORY_MESSAGE)
        .setPriority(NotificationCompat.PRIORITY_HIGH)
        .build()
    try {
      manager.notify(if (kind == KIND_CALL) ID_CALL else ID_CHAT, notification)
    } catch (e: SecurityException) {
      // The player did not allow notifications.
    }
  }

  // A new token needs nothing here: the core asks Firebase for the current one each
  // time it connects to the friends service and sends it when it changed.
  override fun onNewToken(token: String) {}

  private fun inFront(): Boolean =
    ProcessLifecycleOwner.get().lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)

  companion object {
    private const val KIND_CHAT = "chat"
    private const val KIND_CALL = "call"
    private const val CHANNEL = "friends-push"
    private const val ID_CHAT = 7401
    private const val ID_CALL = 7402
  }
}
