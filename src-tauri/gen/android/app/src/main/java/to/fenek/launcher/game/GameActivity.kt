package to.fenek.launcher.game

import android.app.Activity
import android.graphics.PixelFormat
import android.hardware.Sensor
import android.hardware.SensorManager
import android.os.Build
import android.os.Bundle
import android.os.Process
import android.os.SystemClock
import android.util.Log
import android.view.InputDevice
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.WindowManager
import android.widget.FrameLayout
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import to.fenek.launcher.BuildConfig
import java.io.File
import java.io.FileOutputStream
import java.io.IOException

// The game's screen, in the app's own `:game` process (stage 3c):
// a full-screen surface, and our Java runtime started in this process by
// the game host. The process ends with the game.
//
// It runs the game the launcher's core kept for it (GameLaunch.kt), else the phone lab's
// check (android/game/check/GameCheck.java), and takes nothing from whoever started it:
// the debug APK exports it so the lab can start it with `am start`; the release one does
// not export it (the_game_activity_is_the_apps_own in src-tauri/tests/security_config.rs).
class GameActivity : Activity(), SurfaceHolder.Callback {
  private lateinit var controls: TouchControls
  private lateinit var capture: MouseCapture
  private lateinit var gamepad: GamepadControls
  private lateinit var clipboard: GameClipboard
  private lateinit var links: GameLinks
  private lateinit var linkSheet: GameLinkSheet
  private lateinit var surface: SurfaceView
  // The start screen until the game's first frame.
  private var start: GameStart? = null
  // The run's folder once the launch is read: Stop writes the game's end there.
  @Volatile private var runDir: File? = null
  @Volatile private var rendererName: String = "mobileglues"
  // Whether this game runs on a fix of the engine (EngineFix).
  @Volatile private var engineFixed = false
  // The game's frame, percent of each side: the whole screen until the launch says.
  private var framePercent = GameFrame.WHOLE
  // What the surface was last set to: the screen's size and the percent.
  private var frameFor = Triple(0, 0, 0)
  // The game frame's height against the screen's, for KeyboardLift.
  private var frameY = 1f
  // The screen's refresh rate and steady frames, once the launch is read.
  private var pace: GamePace? = null
  // Worlds on the player's own Wi-Fi (GameLan).
  private val lan = GameLan(this)

  override fun onCreate(savedInstanceState: Bundle?) {
    super.onCreate(savedInstanceState)
    window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
    if (Build.VERSION.SDK_INT >= 28) {
      window.attributes.layoutInDisplayCutoutMode =
        WindowManager.LayoutParams.LAYOUT_IN_DISPLAY_CUTOUT_MODE_SHORT_EDGES
    }
    WindowCompat.setDecorFitsSystemWindows(window, false)
    WindowInsetsControllerCompat(window, window.decorView).apply {
      hide(WindowInsetsCompat.Type.systemBars())
      systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
    }
    val view = SurfaceView(this)
    surface = view
    // 32 bits a pixel like the EGL config (an Android 9 Mali refused a surface of another
    // format), but opaque: versions before 1.17 leave the picture's alpha at 0 in most
    // places, and an Android 16 screen showed a translucent surface as black, with only
    // the text of the menus left (nightly Phones runs 46939340521 and 47326856673).
    view.holder.setFormat(PixelFormat.RGBX_8888)
    view.holder.addCallback(this)
    // The frame follows the screen's size (a rotation, a folding phone opened).
    view.addOnLayoutChangeListener { _, _, _, _, _, _, _, _, _ -> setFrame() }
    // The touch controls over the game take every touch and the keyboard's focus.
    controls = TouchControls(this) { event -> mouse(event) }
    // The touch buttons wait under the start screen until the game draws.
    controls.visibility = android.view.View.INVISIBLE
    val starting = GameStart(this) { stopStarting() }
    start = starting
    val root = FrameLayout(this).apply {
      addView(view)
      addView(controls)
      addView(starting)
    }
    setContentView(root)
    KeyboardLift(root, view) { frameY }
    controls.requestFocus()
    // A debug build checks the gyroscope's arithmetic on the phone (GyroChecks in
    // src/debug): the phone lab's play test reads the line it says. A release build has no
    // such class.
    if (BuildConfig.DEBUG) {
      try {
        Class.forName("to.fenek.launcher.game.GyroChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "gyro checks: not run")
      }
      try {
        Class.forName("to.fenek.launcher.game.FrameChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "frame checks: not run")
      }
      try {
        Class.forName("to.fenek.launcher.game.FpsChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "fps checks: not run")
      }
      try {
        Class.forName("to.fenek.launcher.game.PointerChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "pointer checks: not run")
      }
      // The lab changes the frame while the game runs (stage 3, FrameLab).
      try {
        val onPercent: (Int) -> Unit = { percent -> changeFrame(percent) }
        Class.forName("to.fenek.launcher.game.FrameLab")
          .getMethod("watch", android.content.Context::class.java, Function1::class.java)
          .invoke(null, this, onPercent)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "frame lab: not run")
      }
      try {
        Class.forName("to.fenek.launcher.game.PaceChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "pace checks: not run")
      }
      try {
        Class.forName("to.fenek.launcher.game.TipChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "tip checks: not run")
      }
      try {
        Class.forName("to.fenek.launcher.game.LanChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "lan checks: not run")
      }
      try {
        Class.forName("to.fenek.launcher.game.InviteChecks").getMethod("run").invoke(null)
      } catch (e: ReflectiveOperationException) {
        Log.w("game", "invite checks: not run")
      }
    }
    capture = MouseCapture(controls, ::button) { GameHost.grabbed() }
    controls.onGrab = { grabbed -> capture.follow(grabbed) }
    // Back on Android 13 and newer comes as a back callback, not a key, to an app that
    // targets Android 16 (predictive back): without its own callback the system would
    // send the player to the launcher instead of the game's menu.
    if (Build.VERSION.SDK_INT >= 33) {
      onBackInvokedDispatcher.registerOnBackInvokedCallback(android.window.OnBackInvokedDispatcher.PRIORITY_DEFAULT) { back() }
    }
    gamepad = GamepadControls(this, controls) { x, y, shown -> controls.gamepadCursor(x, y, shown) }
    // Its settings open from the controls' settings (stage 5).
    controls.gamepad = gamepad
    clipboard = GameClipboard(this)
    linkSheet = GameLinkSheet(this)
    links = GameLinks(this, linkSheet)
    Log.i(TAG, "screen: opened, game started $started, kept state ${savedInstanceState != null}")
    if (started) return
    // Brought back (from the recent apps) after its process ended: the game is gone,
    // nothing to show. A new game screen has no saved state.
    if (savedInstanceState != null) {
      finishAndRemoveTask()
      return
    }
    started = true
    GameKeep.keep(this, true)
    Thread({ launch() }, "game-prepare").start()
  }

  // The surface's life in Android's log, numbers only: a game that never draws on a phone
  // is read from these lines and the host's "host: window" ones.
  override fun surfaceCreated(holder: SurfaceHolder) {
    Log.i(TAG, "surface: created, valid ${holder.surface.isValid}")
    GameHost.setSurface(holder.surface)
    pace?.surface(holder.surface)
  }

  /** A new percent for the frame while the game runs: bounded again, set on the UI thread. */
  fun changeFrame(percent: Int) {
    runOnUiThread {
      framePercent = GameFrame.percent(percent)
      controls.framePercent = framePercent
      setFrame()
    }
  }

  // The surface at the game's frame: Android stretches a smaller one over the
  // screen, and the host turns the screen's places into the frame's. Set again only when
  // the screen's size or the percent changed: setting it lays the view out again.
  private fun setFrame() {
    val width = surface.width
    val height = surface.height
    val now = Triple(width, height, framePercent)
    if (width <= 0 || height <= 0 || now == frameFor) return
    frameFor = now
    val size = GameFrame.size(width, height, framePercent)
    if (size == null) {
      frameY = 1f
      GameHost.frame(1f, 1f)
      surface.holder.setSizeFromLayout()
    } else {
      frameY = size[1].toFloat() / height
      GameHost.frame(size[0].toFloat() / width, size[1].toFloat() / height)
      surface.holder.setFixedSize(size[0], size[1])
    }
    // Numbers only, for the phone lab.
    Log.i(TAG, "frame: ${size?.get(0) ?: width} ${size?.get(1) ?: height} of $width $height")
  }

  override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
    Log.i(TAG, "surface: changed $width $height, format $format, valid ${holder.surface.isValid}")
    GameHost.setSurface(holder.surface)
    pace?.surface(holder.surface)
  }

  override fun surfaceDestroyed(holder: SurfaceHolder) {
    Log.i(TAG, "surface: destroyed")
    pace?.surface(null)
    GameHost.setSurface(null)
  }

  // The tips about this phone while the game starts, each on its first few starts.
  private fun showTips(tips: List<StartTip>) {
    val seen = getSharedPreferences(StartTips.PREFS, MODE_PRIVATE)
    val gyro = getSystemService(SensorManager::class.java)?.getDefaultSensor(Sensor.TYPE_GYROSCOPE) != null
    val picked =
      StartTips.pick(tips, pace?.leftHz(), gyro, gamepad.connected) { id -> seen.getInt(id, 0) }
    start?.tips(picked) { tip -> seen.edit().putInt(tip.id, seen.getInt(tip.id, 0) + 1).apply() }
  }

  // The screen's rate and steady frames for this game: the player's choice is the
  // phone's own, kept by the game screen.
  private fun startPace(plan: PacePlan, run: File?) {
    val kept = getSharedPreferences(GamePace.PREFS, MODE_PRIVATE)
    val started = GamePace(this, plan, run)
    started.choice = kept.getString(GamePace.CHOICE, null) ?: PaceRules.AUTO
    controls.pace = started
    pace = started
    started.start()
    if (surface.holder.surface.isValid) started.surface(surface.holder.surface)
  }

  // The game keeps running while the player is in the launcher or elsewhere, silent.
  override fun onStart() {
    super.onStart()
    Log.i(TAG, "screen: shown")
    gamepad.start()
    clipboard.start()
    links.start()
    linkSheet.back()
    lan.start()
    if (started) GameHost.sound(openal(), true)
  }

  override fun onStop() {
    Log.i(TAG, "screen: hidden")
    gamepad.stop()
    clipboard.stop()
    links.stop()
    lan.stop()
    if (started) GameHost.sound(openal(), false)
    super.onStop()
  }

  private fun openal() = "${applicationInfo.nativeLibraryDir}/libopenal.so"

  override fun onWindowFocusChanged(hasFocus: Boolean) {
    super.onWindowFocusChanged(hasFocus)
    // A game that loses the focus pauses itself: the log says when, and whether it came back.
    Log.i(TAG, "screen: focus ${if (hasFocus) "yes" else "no"}")
    GameHost.focus(hasFocus)
    // Android lets go of a captured mouse with the focus: back in the game, it takes it again.
    capture.follow(hasFocus && GameHost.grabbed())
  }

  override fun onDestroy() {
    Log.i(TAG, "screen: closed, for good $isFinishing")
    pace?.stop()
    if (::linkSheet.isInitialized) linkSheet.close()
    if (isFinishing) {
      GameKeep.keep(this, false)
      GameHost.close()
    }
    super.onDestroy()
  }

  // Back, whichever way the system sends it (a key, the back callback, onBackPressed;
  // some phones send two of them for one press, so a second within 400 ms is the same
  // press): it leaves the touch controls editor, asking about its changes, else it is the game's
  // Escape. A keyboard's Escape goes the same way: Android 16 also hands it to the back
  // callback, and the game would get it twice, closing its menu and opening it again.
  private var lastBack = 0L

  private fun back() {
    val now = SystemClock.uptimeMillis()
    if (now - lastBack < 400) return
    lastBack = now
    if (controls.editingNow()) {
      controls.leaveEditing()
    } else {
      GameHost.key(KeyEvent.KEYCODE_BACK, 0, 0)
      GameHost.key(KeyEvent.KEYCODE_BACK, 1, 0)
    }
  }

  @Deprecated("Back before Android 13, and where the app is not given the back callback")
  override fun onBackPressed() = back()

  // Keys to the game; the volume and the system's own keys stay the system's.
  override fun dispatchKeyEvent(event: KeyEvent): Boolean {
    if (gamepad.key(event)) return true
    if (event.keyCode == KeyEvent.KEYCODE_BACK || event.keyCode == KeyEvent.KEYCODE_ESCAPE) {
      if (event.action == KeyEvent.ACTION_UP && !event.isCanceled) back()
      return true
    }
    if (event.isSystem) return super.dispatchKeyEvent(event)
    // A keyboard of its own (a Chromebook's, a tablet's cover): the touch buttons step aside.
    if (event.action == KeyEvent.ACTION_DOWN && event.device?.let { !it.isVirtual && it.keyboardType == InputDevice.KEYBOARD_TYPE_ALPHABETIC } == true) {
      controls.desk = true
    }
    when (event.action) {
      KeyEvent.ACTION_DOWN -> {
        // The player pastes: only then does the game get the system's clipboard.
        if (event.keyCode == KeyEvent.KEYCODE_V && event.isCtrlPressed && event.repeatCount == 0) clipboard.paste()
        GameHost.key(event.keyCode, if (event.repeatCount > 0) 2 else 0, event.metaState)
        val codepoint = event.getUnicodeChar(event.metaState)
        if (codepoint > 0) GameHost.text(codepoint)
      }
      KeyEvent.ACTION_UP -> GameHost.key(event.keyCode, 1, event.metaState)
      KeyEvent.ACTION_MULTIPLE ->
        event.characters?.codePoints()?.limit(256)?.forEach { GameHost.text(it) }
    }
    return true
  }

  // A gamepad's sticks and triggers.
  override fun dispatchGenericMotionEvent(event: MotionEvent): Boolean =
    gamepad.motion(event) || super.dispatchGenericMotionEvent(event)

  private fun mouse(event: MotionEvent): Boolean {
    if (!event.isFromSource(InputDevice.SOURCE_MOUSE)) return false
    capture.at(event.x, event.y, event.getToolType(0) == MotionEvent.TOOL_TYPE_MOUSE)
    controls.desk = true
    when (event.actionMasked) {
      MotionEvent.ACTION_HOVER_MOVE, MotionEvent.ACTION_MOVE -> GameHost.pointer(2, 1, 0, event.x, event.y)
      MotionEvent.ACTION_BUTTON_PRESS -> GameHost.pointer(0, 1, button(event.actionButton), event.x, event.y)
      MotionEvent.ACTION_BUTTON_RELEASE -> GameHost.pointer(1, 1, button(event.actionButton), event.x, event.y)
      MotionEvent.ACTION_SCROLL ->
        GameHost.scroll(event.getAxisValue(MotionEvent.AXIS_HSCROLL), event.getAxisValue(MotionEvent.AXIS_VSCROLL))
    }
    return true
  }

  private fun button(android: Int): Int =
    when (android) {
      MotionEvent.BUTTON_SECONDARY -> 1
      MotionEvent.BUTTON_TERTIARY -> 2
      MotionEvent.BUTTON_BACK -> 3
      MotionEvent.BUTTON_FORWARD -> 4
      else -> 0
    }

  // The words of the skins mod's state file; none when it is missing, too long or not
  // plain words.
  private fun stateIn(file: File): Set<String> =
    try {
      if (!file.isFile || file.length() > 64) {
        emptySet()
      } else {
        file.readText(Charsets.US_ASCII).trim().split(' ').filter { it.isNotEmpty() && it.all { c -> c in 'a'..'z' } }.toSet()
      }
    } catch (e: java.io.IOException) {
      emptySet()
    } catch (e: SecurityException) {
      emptySet()
    }

  private fun coverIn(file: File): MenuCover? =
    try {
      if (!file.isFile || file.length() > MenuCover.MOST_BYTES) null else MenuCover.from(file.readText(Charsets.US_ASCII))
    } catch (e: java.io.IOException) {
      null
    } catch (e: SecurityException) {
      null
    }

  private fun slotsIn(file: File): GameSlots? =
    try {
      if (!file.isFile || file.length() > GameSlots.MOST_BYTES) null else GameSlots.from(file.readText(Charsets.US_ASCII))
    } catch (e: java.io.IOException) {
      null
    } catch (e: SecurityException) {
      null
    }

  private fun launch() {
    // A game the launcher's core started, else the phone lab's check.
    val game =
      try {
        GameLaunch.take(this)
      } catch (e: Exception) {
        Log.e(TAG, "the launch is not right: ${e.javaClass.simpleName}")
        runOnUiThread { finish() }
        return
      }
    game?.let { written(File(it.run, "game.pid"), "${Process.myPid()}\n") }
    runDir = game?.run
    rendererName = game?.renderer ?: "mobileglues"
    // The phone lab's check (no launch) has no installation to show.
    if (game == null) {
      runOnUiThread { leaveStart() }
    } else {
      runOnUiThread { if (!isDestroyed) start?.show(game.title, game.facts, game.cover, game.touch, game.dark) }
      watchFirstFrame()
    }
    runOnUiThread {
      if (!isDestroyed) {
        startPace(game?.pace ?: PacePlan(), game?.run)
        game?.let { showTips(it.tips) }
      }
    }
    game?.let {
      runOnUiThread {
        framePercent = it.resolution
        controls.framePercent = framePercent
        setFrame()
        controls.words = it.touch
        links.gameDir = it.dir
        links.safe = it.safeLinks
        linkSheet.words = it.links
        linkSheet.gameDir = it.dir
        linkSheet.facts = it.facts
        linkSheet.oldGame = it.lwjgl2
        // A percent the player sets in "Controls" (stage 6) draws the game at once,
        // and stays the installation's own: the core reads the run's `resolution` after
        // the game, a number only.
        val chosen = File(it.run, "resolution")
        controls.onFramePercent = { percent ->
          changeFrame(percent)
          val kept = GameFrame.percent(percent)
          Thread { written(chosen, "$kept\n") }.start()
        }
        // Which scheme and ready layout the player plays with, for the launcher's anonymous
        // counts (stage 5): two known words in the run's folder, nothing else.
        val used = File(it.run, "touch-used")
        controls.onLayout = { word -> Thread { written(used, "$word\n") }.start() }
        controls.modKeys = it.modKeys
        controls.options = File(it.dir, "options.txt")
        controls.onInvite = { GameWorld.toLauncher(this, "worlds") }
      }
      // "Invite friends" in the menus while the game plays its own world, on a phone that
      // may keep it for friends (stage 15): game.json is looked at every two seconds,
      // and twice a second whether the mod's button on "Open to LAN" was pressed.
      val share = if (it.hosts) GameWorld.shareOf(this, it.jvm) else null
      if (share != null) {
        Thread(
            {
              // What an earlier run left there is not followed.
              val gate = InviteGate(GameWorld.invite(share)?.first ?: 0L)
              var looks = 0
              while (!isFinishing && !isDestroyed) {
                if (looks++ % 4 == 0) {
                  val own = GameWorld.own(share)
                  runOnUiThread { controls.invitable = own }
                }
                val invite = GameWorld.invite(share)
                if (
                  invite != null &&
                    gate.take(
                      invite.first,
                      invite.second,
                      System.currentTimeMillis(),
                      SystemClock.elapsedRealtime(),
                    )
                ) {
                  runOnUiThread { GameWorld.toLauncher(this, "worlds") }
                }
                try {
                  Thread.sleep(500)
                } catch (e: InterruptedException) {
                  break
                }
              }
            },
            "game-world",
          )
          .apply { isDaemon = true }
          .start()
      }
      // The buttons by the player's state (stage 4): the skins mod writes what the
      // player could see for themselves to the run's `touch` file; read four times a
      // second, at most 64 bytes of known words.
      // Where an open container's slots are comes the same way, in `slots`,
      // and where the open menu has something to press, in `menu`.
      val touch = File(it.run, "touch")
      val slotsFile = File(it.run, "slots")
      val menuFile = File(it.run, "menu")
      Thread(
          {
            var said: Set<String>? = null
            var slotsSaid: GameSlots? = null
            var coverSaid: MenuCover? = null
            while (!isFinishing && !isDestroyed) {
              val now = stateIn(touch)
              if (now != said) {
                said = now
                runOnUiThread { controls.state = now }
              }
              val slots = slotsIn(slotsFile)
              if (slots != slotsSaid) {
                slotsSaid = slots
                runOnUiThread { controls.slots = slots }
              }
              val cover = coverIn(menuFile)
              if (cover != coverSaid) {
                coverSaid = cover
                runOnUiThread { controls.cover = cover }
              }
              try {
                Thread.sleep(250)
              } catch (e: InterruptedException) {
                break
              }
            }
          },
          "game-touch",
        )
        .apply { isDaemon = true }
        .start()
      // How hard the phone had it, for the launcher's anonymous counts: the worst
      // heat and memory of the game so far, two known words in the run's `phone-state`,
      // written when they get worse. Looked at every five seconds, counter on or off.
      // A Test Lab try (LabPlay, debug only): what the drawing thread waits for.
      if (BuildConfig.DEBUG && File(filesDir, "lab-looks").isFile) {
        try {
          val onPercent: (Int) -> Unit = { percent -> runOnUiThread { changeFrame(percent) } }
          Class.forName("to.fenek.launcher.game.DrawLab")
            .getMethod("run", File::class.java, Function1::class.java)
            .invoke(null, it.run, onPercent)
        } catch (e: ReflectiveOperationException) {
          Log.w(TAG, "draw lab: not run")
        }
      }
      // Another: a game that opens no world by itself.
      if (BuildConfig.DEBUG && File(filesDir, "lab-menu").isFile) {
        try {
          Class.forName("to.fenek.launcher.game.MenuLab")
            .getMethod("run", SurfaceView::class.java)
            .invoke(null, surface)
        } catch (e: ReflectiveOperationException) {
          Log.w(TAG, "menu lab: not run")
        }
      }
      // Another: zink, whose picture is looked at.
      if (BuildConfig.DEBUG && File(filesDir, "lab-zink").isFile) {
        try {
          Class.forName("to.fenek.launcher.game.ZinkLab")
            .getMethod("run", SurfaceView::class.java)
            .invoke(null, surface)
        } catch (e: ReflectiveOperationException) {
          Log.w(TAG, "zink lab: not run")
        }
      }
      val strain = File(it.run, FpsMeter.STRAIN_FILE)
      Thread(
          {
            val meter = FpsMeter(this)
            var heat = 0
            var low = false
            var said = ""
            while (!isFinishing && !isDestroyed) {
              val lookedAt = android.os.SystemClock.uptimeMillis()
              meter.strain()
              // The debug build says what the counter counts, over the five seconds since
              // the last look, for the phone lab to hold against SurfaceFlinger.
              if (BuildConfig.DEBUG) {
                Log.i(TAG, "fps counter: ${"%.1f".format(java.util.Locale.ROOT, meter.fiveSeconds())}")
                // And what may slow it: the cores' clocks (a hot phone lowers them, also
                // before Android 10, which has no thermal status), memory and heat.
                Log.i(TAG, "phone state: ${meter.stateLine()}")
                // And which of the game's threads take the cores: drawing, the world's own
                // server, Java's compiler or its garbage collector.
                Log.i(TAG, "busy threads: ${meter.busyThreads(5)}")
                // And where the render thread spends its time: its own code or which call
                // into the system (the graphics driver's ioctls), forty looks a second apart.
                Log.i(TAG, "render thread calls: ${meter.renderCalls(40, 25)}")
                // And which memory comes and goes: the graphics driver's or the C heap's.
                Log.i(TAG, "memory maps: ${meter.memoryMaps()}")
                // And the Java frames the drawing threads stand at: the host prints them
                // (`"Render thread" RUNNABLE`, `\tat …`) when this file appears.
                written(File(it.run, "game.render"), "\n")
              }
              heat = maxOf(heat, meter.heat)
              low = low || meter.lowMemory
              val word = FpsMeter.strainWords(heat, low)
              if (word != said) {
                said = word
                written(strain, "$word\n")
              }
              // Five seconds a look, the debug build's second of looks at the render thread
              // included: the labs count the lines as five seconds each.
              try {
                Thread.sleep((5_000 - (android.os.SystemClock.uptimeMillis() - lookedAt)).coerceIn(1_000L, 5_000L))
              } catch (e: InterruptedException) {
                break
              }
            }
          },
          "game-strain",
        )
        .apply { isDaemon = true }
        .start()
    }
    val files =
      try {
        GameFiles.prepare(this)
      } catch (e: Exception) {
        Log.e(TAG, "the game's files are not right: ${e.javaClass.simpleName}")
        null
      }
    if (files == null) {
      Log.e(TAG, "this build carries no game engine")
      fail(game, game?.touch?.filesDamaged ?: TouchWords().filesDamaged)
      return
    }
    val natives = applicationInfo.nativeLibraryDir
    val home = File(filesDir, "game-home").apply { mkdirs() }
    // The data folder a Linux desktop has (XDG, $HOME/.local/share): lwjgl3ify stops
    // without it, to write a hidden .desktop entry there, which stays in the app's own.
    File(home, ".local/share").mkdirs()
    val shaders = File(filesDir, "mobileglues").apply { mkdirs() }
    // A Test Lab try (LabPlay, debug only) that starts the game with no caches.
    val coldLab = BuildConfig.DEBUG && File(filesDir, "lab-cold").isFile
    MobileGluesSettings.write(this, shaders, coldLab)
    // The engine's LWJGL 2 layer (lwjglx) only for an LWJGL 2 game (and the self-check):
    // a loader's module layer (NeoForge, Forge) takes every jar of the classpath as a
    // module, and lwjglx's org.lwjgl packages would clash with LWJGL 3's own.
    // On the APK's Java 25 the flattened jars (lwjgl/, android/game/build.sh); the
    // downloaded Javas 8, 17 and 21 take theirs from the multi-release ones (lwjgl-mr/),
    // as on a computer.
    val java = game?.java ?: 25
    val lwjgl = if (java >= 25) "lwjgl" else "lwjgl-mr"
    // A fix of the engine the core checked for this game: each of its files stands
    // in for the APK's of the same name, unless it did not run on this phone (EngineFix).
    val fix = game?.engineHome?.let { EngineFix.take(this, it) }
    engineFixed = fix != null
    val engineFile = { own: File -> fix?.let { File(it, own.name) }?.takeIf { it.isFile } ?: own }
    val engineJars = File(files, lwjgl).listFiles().orEmpty().toList()
      .filter { game == null || game.lwjgl2 || !it.name.startsWith("lwjgl-lwjglx") }
      .filter { jar -> game?.lwjglModules?.contains(jar.name.removeSuffix(".jar")) ?: true }
      .map(engineFile)
    // The game's OpenGL, for LWJGL and for the window stand-in alike.
    val opengl = engineFile(File(natives, "lib${game?.renderer ?: "mobileglues"}.so")).path
    val checkJars = if (game == null) File(files, "check").listFiles().orEmpty().toList() else listOf()
    // A loader's ASM older than 9.8 cannot read Java 25's classes: the engine's takes its
    // place (GameLaunch.newerAsm, android/game/build.sh). On Java 8 an asm-all older than
    // 5 cannot read the engine's LWJGL: asm-all 5.0.4 takes its place (olderAsmAll). The
    // Javas 17 and 21 run the loader's own ASM, as on a computer.
    val asm = File(files, "asm")
    val asm8 = File(files, "asm8")
    val swap: (List<String>) -> List<String> = when {
      java >= 25 -> { paths -> GameLaunch.newerAsm(paths, asm) }
      java == 8 -> { paths -> GameLaunch.olderAsmAll(paths, asm8) }
      else -> { paths -> paths }
    }
    val gameClasspath = swap(game?.classpath.orEmpty())
    val modulePath = swap(game?.modulePath.orEmpty())
    // Java 8 carries Caciocavallo (android/jre/8/build.sh, stage 5): AWT without a
    // screen, so the versions before 1.6, which launchwrapper opens as an applet in a
    // Frame, have a window to put it in, and old mods that ask AWT for the screen or the
    // clipboard get an answer. The game still draws through LWJGL on this activity's
    // surface. The runtime's own folder, checked in GameLaunch.javaHomeOk.
    val cacio = game?.javaHome?.takeIf { java == 8 }?.let { File(it, "lib/cacio.jar") }?.takeIf { it.isFile }
    val classpath = ((engineJars + checkJars).filter { it.name.endsWith(".jar") }.sortedBy { it.name }.map { it.path } +
      listOfNotNull(cacio?.path) + gameClasspath).joinToString(":")
    // The newer Javas have no windows at all: the host keeps their AWT headless, whatever a
    // mod sets (gamehost.c, keep_awt_headless). Mods still draw text with AWT's fonts, and
    // Java finds the phone's by this list (android/game/fontconfig.properties).
    val awtOptions =
      if (cacio == null) listOf(
        "-Djava.awt.headless=true",
        "-Dsun.awt.fontconfig=${File(files, "fontconfig.properties").path}",
      )
      else listOf(
        "-Djava.awt.headless=false",
        "-Dawt.toolkit=net.java.openjdk.cacio.ctc.CTCToolkit",
        "-Djava.awt.graphicsenv=net.java.openjdk.cacio.ctc.CTCGraphicsEnvironment",
      )
    val environment = arrayOf(
      "MG_DIR_PATH=${shaders.path}",
      "HOME=${home.path}",
      "TMPDIR=${cacheDir.path}",
      // The window stand-in loads this OpenGL's EGL (android/game/glfw); gl4es reads no
      // precompiled shader archive from a folder.
      "LAUNCHER_GL=${game?.renderer ?: "mobileglues"}",
      "LAUNCHER_GL_LIBRARY=$opengl",
      // Our Mesa's libraries for zink (stage 8), checked by the core for this game:
      // the window stand-in loads them from here by their full paths.
      "LAUNCHER_MESA=${game?.mesaHome?.let { File(it, "lib").path } ?: ""}",
      // "1" has Turnip draw in tiles (android/game/glfw): a debug lab try alone, to compare.
      "LAUNCHER_ZINK_TILES=${if (zinkTiles()) "1" else ""}",
      "LIBGL_NOPSA=1",
      // A Java 8 game (1.16 and older) waits in its frame while its screen is away,
      // drawing nothing into the stand-in surface (android/game/glfw): classic quits on
      // the GL error Mali gives there. A newer game keeps going, as a host of friends.
      "LAUNCHER_HIDDEN=${if (java == 8) "pause" else "run"}",
      // An LWJGL 2 game is told a new window size on more than one poll (android/game/glfw).
      "LAUNCHER_LWJGL2=${if (game?.lwjgl2 == true) "1" else "0"}",
      // Where the core asks, MobileGlues sends the game's 8-bit texture updates in another
      // way (android/engine/mobileglues.diff): "pitch" (an Adreno 5xx) through a
      // buffer of its own with rows padded to 64 pixels, the only rows that driver updates a
      // texture from quickly; "batch" (a PowerVR behind ANGLE) many small ones as a
      // few large, since that driver prepares each on the processor.
      // The labs' tries (debug only) send them as they come (Test Lab's LabPlay) or through
      // those rows on any phone (the phone lab's play-pitch test), to compare.
      "LAUNCHER_UPLOADS=${uploads(game?.uploads ?: "")}",
      // MobileGlues says the driver's times ("times") and has it work on a thread of its own
      // ("on"): the phone lab's gl-thread test alone (debug only), to compare.
      "LAUNCHER_GL_THREAD=${glThread(game?.glThread == true)}",
      // Files of mods our Android builds are loaded for (android/game/host/libraries.c).
      "LAUNCHER_LIBRARIES=${game?.modLibraries.orEmpty()}",
    )
    val javaHome = game?.javaHome ?: File(files, "jre")
    // A native patch the core checked for this game is found before the APK's own,
    // our builds of mods' libraries after them: a mod that asks for one by its plain
    // name finds it there.
    val modFolders = game?.modLibraryFolders.orEmpty()
    val libraries = (listOfNotNull(game?.nativesHome?.path, fix?.path, natives) + modFolders).joinToString(File.pathSeparator)
    // The game's own options first: these come last and win.
    val hostOptions = listOf(
      "-Djava.class.path=$classpath",
      // Libraries by name only from the APK's own, read-only folder,
      // a native patch's, an engine fix's and our builds of mods' libraries.
      "-Djava.library.path=$libraries",
      "-Dorg.lwjgl.librarypath=$libraries",
      // JNA's native side built for the phone (android/engine/build.sh): 26.4 loads it at
      // start, and the one in Mojang's jar needs a desktop Linux.
      "-Djna.boot.library.path=$libraries",
      // The engine carries no jemalloc.
      "-Dorg.lwjgl.system.allocator=system",
      "-Dorg.lwjgl.egl.explicitInit=true",
      "-Djava.io.tmpdir=${cacheDir.path}",
      "-Duser.home=${home.path}",
      "-XX:-UsePerfData",
      "-XX:+DisableAttachMechanism",
    ) + (
      // Where JNA looks for the library of a mod's own binding.
      if (modFolders.isEmpty()) listOf() else listOf("-Djna.library.path=${modFolders.joinToString(File.pathSeparator)}")
    ) + awtOptions + (
      // The debug APK's game says each garbage collection, its pause and the heap after it
      // (one line each): the labs read them beside the frames (.github/test-lab/run.mjs).
      // Java 8 knows no -Xlog and would not start.
      if (BuildConfig.DEBUG && game != null && game.java > 8) listOf("-Xlog:gc:stdout") else listOf()
    ) + (
      // A Test Lab try (LabPlay, debug only): Java's quick compiler alone, to see whether a
      // slow phone's game waits on code its slow compiler has not reached yet.
      if (BuildConfig.DEBUG && game != null && File(filesDir, "lab-quick-jit").isFile) {
        Log.i(TAG, "lab play: quick compiler alone")
        listOf("-XX:TieredStopAtLevel=1")
      } else listOf()
    ) + (
      // Java's class cache (GameCds): the archive of the classes an earlier game loaded,
      // or the list of this game's for one.
      if (game == null) listOf()
      else GameCds.options(this, javaHome, java, classpath, modulePath.isNotEmpty(), cold = coldLab)
    )
    val options =
      if (game == null) {
        hostOptions + listOf(
          "-Dorg.lwjgl.opengl.explicitInit=true",
          "-Dorg.lwjgl.openal.explicitInit=true",
          "-Xms64m",
          "-Xmx512m",
        )
      } else {
        // The game makes OpenGL and OpenAL itself: LWJGL takes them by these names.
        game.jvm + hostOptions + listOf(
          "-Dorg.lwjgl.opengl.libname=$opengl",
          "-Dorg.lwjgl.openal.libname=$natives/libopenal.so",
          // Vulkan through our own library, which hands the system's driver on and
          // keeps the game's surface on the activity's window (android/game/vulkan).
          "-Dorg.lwjgl.vulkan.libname=$natives/libgamevulkan.so",
        ) + (if (modulePath.isEmpty()) listOf() else listOf("--module-path=${modulePath.joinToString(":")}"))
      }
    val code = GameHost.start(
      javaHome.path,
      environment,
      options.toTypedArray(),
      game?.main ?: "GameCheck",
      game?.args.orEmpty().toTypedArray(),
      game?.dir?.path,
      game?.run?.path,
      game == null || BuildConfig.DEBUG,
    )
    if (code != 0) {
      Log.e(TAG, "the game did not start")
      fail(game, game?.touch?.javaStartFailed ?: TouchWords().javaStartFailed)
    }
  }

  // The start screen goes once the game has drawn in two quarter seconds (GameHost.frames):
  // Mojang's own loading screen, or the game itself, then shows with the touch buttons.
  private fun watchFirstFrame() {
    Thread(
        {
          val raw = IntArray(FpsMeter.SLICES * 2)
          // The game's output (gamehost.c, game.out): when it stops growing for a long
          // while before the first frame, the start screen says the game is not responding.
          val output = runDir?.let { File(it, "game.out") }
          var size = -1L
          var grew = SystemClock.uptimeMillis()
          var said = false
          val swaps = IntArray(6)
          var turns = 0
          while (!isFinishing && !isDestroyed) {
            val now = SystemClock.uptimeMillis()
            val counted =
              try {
                GameHost.swaps(swaps)
              } catch (e: UnsatisfiedLinkError) {
                0
              }
            if (counted >= 6) {
              // Twice a minute, numbers only: whether the game draws, and on what.
              if (turns % 120 == 119) Log.i(TAG, "start screen: ${swapWords(swaps)}")
            }
            turns++
            val length = output?.length() ?: 0L
            if (length != size) {
              size = length
              grew = now
            }
            val quiet = GameStart.quietFor(now, grew)
            if (quiet != said) {
              said = quiet
              Log.i(TAG, if (quiet) "start screen: not responding" else "start screen: responding")
              runOnUiThread { start?.quiet = quiet }
            }
            val filled =
              try {
                GameHost.frames(raw)
              } catch (e: UnsatisfiedLinkError) {
                0
              }
            if (GameStart.drawn(raw, filled)) {
              GameCds.drawn(this)
              if (engineFixed) EngineFix.drawn(this)
              runOnUiThread { leaveStart() }
              break
            }
            try {
              Thread.sleep(250)
            } catch (e: InterruptedException) {
              break
            }
          }
        },
        "game-start",
      )
      .apply { isDaemon = true }
      .start()
  }

  private fun swapWords(swaps: IntArray) =
    "swaps begun=${swaps[0]} shown=${swaps[1]} notShown=${swaps[2]} waitingMs=${swaps[3]} " +
      "window=${swaps[4]} windows=${swaps[5]}"

  private fun leaveStart() {
    val shown = start ?: return
    start = null
    controls.visibility = android.view.View.VISIBLE
    controls.requestFocus()
    shown.leave { (shown.parent as? android.view.ViewGroup)?.removeView(shown) }
    Log.i(TAG, "start screen: gone")
  }

  // Stop on the start screen: the game ends as if the player had quit it (exit code 0),
  // and the launcher gets its screen back. A game that was not responding ends with code
  // 1, so the launcher shows its card with the game's log.
  private fun stopStarting() {
    Log.i(TAG, "start screen: stopped")
    val run = runDir
    val code = if (start?.quiet == true) 1 else 0
    val holder = surface.holder
    val surfaceValid = holder.surface?.isValid == true
    val frame = holder.surfaceFrame
    val surfaceSize = "${frame.width()}x${frame.height()}"
    val renderer = rendererName
    Thread {
      if (run != null) {
        if (code != 0) appendStartDiagnostics(File(run, "game.out"), renderer, surfaceValid, surfaceSize)
        written(File(run, "game.exit"), "$code\n")
      }
      runOnUiThread {
        GameKeep.keep(this, false)
        finishAndRemoveTask()
        Process.killProcess(Process.myPid())
      }
    }.start()
  }

  private fun appendStartDiagnostics(
    out: File,
    renderer: String,
    surfaceValid: Boolean,
    surfaceSize: String,
  ) {
    try {
      val raw = IntArray(FpsMeter.SLICES * 2)
      val filled =
        try {
          GameHost.frames(raw)
        } catch (e: UnsatisfiedLinkError) {
          -1
        }
      var totalFrames = 0
      if (filled > 0) {
        var i = 0
        while (i < filled * 2) {
          totalFrames += raw[i]
          i += 2
        }
      }
      // The whole run, where the half minute above says nothing: whether the game ever
      // drew, had a window, or waits for the screen to take a frame.
      val swaps = IntArray(6)
      val counted =
        try {
          GameHost.swaps(swaps)
        } catch (e: UnsatisfiedLinkError) {
          0
        }
      val sb = StringBuilder()
      sb.append("\n[launcher] start-screen-stop: renderer=").append(renderer)
      sb.append(" surfaceValid=").append(surfaceValid)
      sb.append(" surfaceSize=").append(surfaceSize)
      sb.append(" frames=").append(totalFrames)
      if (counted == 6) {
        sb.append(" begun=").append(swaps[0])
        sb.append(" shown=").append(swaps[1])
        sb.append(" notShown=").append(swaps[2])
        sb.append(" waitingMs=").append(swaps[3])
        sb.append(" window=").append(swaps[4] == 1)
        sb.append(" windows=").append(swaps[5])
      }
      sb.append('\n')
      FileOutputStream(out, true).use { it.write(sb.toString().toByteArray(Charsets.UTF_8)) }
    } catch (e: Exception) {
      Log.w(TAG, "start diagnostics not written: ${e.javaClass.simpleName}")
    }
    // Where the game's own threads stand, after the line above: Android's runtime does not
    // see them, so the game's host prints them onto the same output.
    try {
      if (!GameHost.stacks()) Log.w(TAG, "start diagnostics: no Java stacks came")
    } catch (e: UnsatisfiedLinkError) {
      Log.w(TAG, "start diagnostics: no game host")
    }
  }

  // The launcher learns why from the run's folder; the process then ends.
  private fun fail(game: GameLaunch?, why: String) {
    if (game != null) {
      written(File(game.run, "game.out"), "$why\n")
      written(File(game.run, "game.exit"), "2\n")
    }
    runOnUiThread {
      finish()
      if (game != null) Process.killProcess(Process.myPid())
    }
  }

  private fun written(file: File, text: String) {
    if (!RunFile.now(file, text)) Log.e(TAG, "the run's folder cannot be written")
  }

  // How MobileGlues sends texture updates: as the core asks, unless a debug
  // lab try's file says otherwise.
  private fun uploads(asked: String): String =
    when {
      !BuildConfig.DEBUG -> asked
      File(filesDir, "lab-direct-uploads").isFile -> ""
      File(filesDir, "lab-pitch-uploads").isFile -> "pitch"
      File(filesDir, "lab-batch-uploads").isFile -> "batch"
      else -> asked
    }

  // The driver's work on a thread of its own: as the core asks, unless a debug lab
  // try's files say otherwise: with only its times, the thread is off.
  private fun glThread(asked: Boolean): String {
    val tries =
      listOf("on" to "lab-gl-thread", "times" to "lab-gl-times")
        .filter { (_, file) -> BuildConfig.DEBUG && File(filesDir, file).isFile }
        .map { (word) -> word }
    return if (tries.isEmpty() && asked) "on" else tries.joinToString(",")
  }

  private fun zinkTiles(): Boolean =
    BuildConfig.DEBUG &&
      try {
        File(filesDir, "lab-zink").readText().trim() == "tiles"
      } catch (e: IOException) {
        false
      }

  companion object {
    private const val TAG = "game"
    // One game per process: the game host cannot start a second VM.
    @Volatile private var started = false
  }
}
