package to.fenek.launcher.game

import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.IBinder
import android.util.Log

// Keeps the game's process running while the player is in the launcher or elsewhere
// (stage 15): a process whose only activity is out of sight counts as cached, and
// Android freezes cached processes, so the game, its integrated server and our skins
// mod's invite door stopped there. A world open to friends froze for them, and the
// launcher's opening of it waited on a game that did not answer. A service started in
// the game's own process (AndroidManifest.xml, `:game`) keeps it out of the cache: it
// does nothing itself, holds nothing and ends with the game screen or the process.
class GameKeep : Service() {
  override fun onBind(intent: Intent?): IBinder? = null

  // Never started again by the system: a game that ended stays ended.
  override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int = START_NOT_STICKY

  companion object {
    // Started with the game screen, stopped when it finishes (GameActivity.kt, which never
    // touches an intent itself). A start Android refuses leaves the game as it was.
    fun keep(context: Context, on: Boolean) {
      try {
        val intent = Intent(context, GameKeep::class.java)
        if (on) context.startService(intent) else context.stopService(intent)
      } catch (e: Exception) {
        Log.w("GameKeep", "the game keeper: ${e.javaClass.simpleName}")
      }
    }
  }
}
