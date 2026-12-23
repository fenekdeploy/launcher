package to.fenek.launcher.stay

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import to.fenek.launcher.R

// The foreground service that keeps the launcher's process while it is out of sight
// (StayPlugin.kt). It does no work of its own: the core's connections, the game's
// supervision, active voice calls and the world's tunnel go on in the same process because
// it stays. Its notification says why, opens the launcher, and makes no sound.
class StayService : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
    val line = intent?.getStringExtra(EXTRA_LINE)
    val channel = intent?.getStringExtra(EXTRA_CHANNEL).orEmpty()
    val microphone = intent?.getBooleanExtra(EXTRA_MICROPHONE, false) == true
    // Started without the core's words (never by the app itself): Android still wants the
    // notification shown before the service may end.
    startForeground(note(line.orEmpty(), channel), line != null && microphone)
    if (line == null) {
      kept = false
      ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
      stopSelf(startId)
    }
    // Not started again by the system after the process ends: the core starts it.
    return START_NOT_STICKY
  }

  private fun startForeground(note: Notification, microphone: Boolean) {
    val mic =
      microphone &&
        Build.VERSION.SDK_INT >= 30 &&
        ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) ==
          PackageManager.PERMISSION_GRANTED
    val base = if (Build.VERSION.SDK_INT >= 34) ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE else 0
    val type = if (mic) base or ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE else base
    try {
      ServiceCompat.startForeground(this, NOTE_ID, note, type)
      StayService.microphone = mic
      kept = true
    } catch (e: SecurityException) {
      // Android takes the microphone's type only from an app in front: the call keeps the
      // service without it, and the core asks again (src-tauri/src/tray.rs) until it is.
      if (!mic) throw e
      ServiceCompat.startForeground(this, NOTE_ID, note, base)
      StayService.microphone = false
      kept = true
    }
  }

  override fun onDestroy() {
    microphone = false
    kept = false
    super.onDestroy()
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
    // Whether the service holds the microphone's type now: without it Android 14 and
    // later give the launcher silence from the microphone while it is out of sight.
    @Volatile var microphone = false
    // Whether the service keeps the process now: only then may the launcher's screen close
    // while a game plays (MainActivity.leaveForGame), else Android could end the process
    // that supervises the game.
    @Volatile var kept = false
    const val EXTRA_LINE = "line"
    const val EXTRA_CHANNEL = "channel"
    const val EXTRA_MICROPHONE = "microphone"
    private const val CHANNEL = "stay"
    private const val NOTE_ID = 7302
  }
}
