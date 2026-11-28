package to.fenek.launcher.stay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import to.fenek.launcher.R

// The foreground service that keeps the launcher's process while it is out of sight
// (StayPlugin.kt). It does no work of its own: the core's connections, the game's
// supervision and the world's tunnel go on in the same process because it stays. Its
// notification says why, opens the launcher, and makes no sound.
class StayService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val line = intent?.getStringExtra(EXTRA_LINE)
    val channel = intent?.getStringExtra(EXTRA_CHANNEL).orEmpty()
    // Started without the core's words (never by the app itself): Android still wants the
    // notification shown before the service may end.
    startForeground(note(line.orEmpty(), channel))
    if (line == null) {
      ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
      stopSelf(startId)
    }
    // Not started again by the system after the process ends: the core starts it.
    return START_NOT_STICKY
  }

  private fun startForeground(note: Notification) {
    val type = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
    ServiceCompat.startForeground(this, NOTE_ID, note, type)
  }

  private fun note(line: String, channel: String): Notification {
    val manager = getSystemService(NotificationManager::class.java)
    val name = channel.ifEmpty { applicationInfo.loadLabel(packageManager).toString() }
    manager.createNotificationChannel(
      NotificationChannel(CHANNEL, name, NotificationManager.IMPORTANCE_LOW).apply {
        setShowBadge(false)
        enableVibration(false)
        setSound(null, null)
      },
    )
    val open =
      packageManager.getLaunchIntentForPackage(packageName)?.let {
        PendingIntent.getActivity(
          this,
          0,
          it,
          PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
      }
    return NotificationCompat.Builder(this, CHANNEL)
      .setSmallIcon(R.drawable.ic_stat_launcher)
      .setContentTitle(applicationInfo.loadLabel(packageManager))
      .setContentText(line)
      .setContentIntent(open)
      .setOngoing(true)
      .setSilent(true)
      .setShowWhen(false)
      .setLocalOnly(true)
      .setCategory(NotificationCompat.CATEGORY_SERVICE)
      .setVisibility(NotificationCompat.VISIBILITY_PRIVATE)
      .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
      .build()
  }

  companion object {
    const val EXTRA_LINE = "line"
    const val EXTRA_CHANNEL = "channel"
    private const val CHANNEL = "stay"
    private const val NOTE_ID = 7302
  }
}
