package to.fenek.launcher

import android.app.Activity
import android.content.Intent
import android.os.Bundle

// The launcher's place in its own task while its screen is closed for a game
// (MainActivity.leaveForGame): started under the game screen in the same moment as it, never
// shown before. When the launcher's task comes to the front again (the game ended, or the
// player picked the launcher in the recent apps) it opens the launcher's screen once more and
// goes. Started at any other time (the screen came back already, the process is new), it only
// goes, and what lies under it shows.
class LauncherBack : Activity() {
  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    window.decorView.setBackgroundColor(getColor(R.color.system_bars))
  }

  override fun onResume() {
    super.onResume()
    waiting = false
    if (MainActivity.leftForGame) startActivity(Intent(this, MainActivity::class.java))
    finish()
    @Suppress("DEPRECATION") overridePendingTransition(0, 0)
  }

  companion object {
    // Whether one waits under the game to hold the launcher's task: set as the game starts
    // (Android makes it only when its turn comes), cleared once it showed and went. The
    // player may come back to the launcher before its screen closed for the game: closing
    // the screen after that would end the whole task, and the game's end would find no
    // launcher (game/GamePlugin.kt, leaveLauncher).
    @Volatile var waiting = false
  }
}
