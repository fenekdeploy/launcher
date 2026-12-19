package to.fenek.launcher.game

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Paint
import android.os.Handler
import android.os.Looper
import android.text.format.DateUtils
import android.text.format.Formatter
import android.util.Log
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.view.WindowManager
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.PopupWindow
import androidx.core.content.FileProvider
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.nio.file.Files
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream
import org.json.JSONObject

// The windows over the game for a folder the game opens, and for a web link under
// parental safe chat ( the owner approved the mockups
// 2026-12-18, /mnt/project-files/phone-game-links/mockups): packs, shaders and mods
// (the catalog, a file from the phone, the launcher), a world (a copy, send it), the
// world copies (bring one back), a screenshot (share it) and the kids-mode link (a QR
// code for a parent). What needs the launcher's checks or screens goes to the launcher
// (GamePlugin.ACTION_SCREEN); the rest is done here, inside the game's own folder.
class GameLinkSheet(private val activity: Activity) {
  var words = LinkWords()
  var gameDir: File? = null
  // The game's facts line ("Minecraft 1.21.4 · Fabric 0.16.14") and whether it is an
  // LWJGL 2 game, whose pack screen shows a new pack only once reopened.
  var facts = ""
  var oldGame = false

  // A file the player went to add in the launcher: the folder and what was in it, for
  // the note on the way back.
  private var adding: Pair<File, Set<String>>? = null
  private val main = Handler(Looper.getMainLooper())
  private var shown: GameWindow? = null
  private var popup: PopupWindow? = null
  // One job at a time (a copy, a send, a restore): two at once would share the share
  // folder or pick the same new world's name.
  private val jobs: ExecutorService = Executors.newSingleThreadExecutor()
  // The game screen is gone: nothing more is shown over it.
  @Volatile private var closed = false

  /** A folder (or a file in it) of the game's own, as GameLinks read it. */
  fun folder(file: File) {
    val game = gameDir ?: return
    val place =
      Place.of(file, game) ?: run {
        Log.i(TAG, "link: folder, no window for it")
        return
      }
    when (place.kind) {
      "resourcepacks", "shaderpacks", "mods" -> packs(place.kind, File(game, place.kind))
      "world" -> world(place.file)
      "backups" -> copies(File(game, "backups"))
      "screenshot" -> screenshot(place.file)
      "screenshots" -> toLauncher("gallery")
      "saves" -> toLauncher("worlds")
    }
  }

  /** A web link while parental safe chat is on: a parent opens it on their own phone. */
  fun safeLink(link: String, host: String) {
    val window = window(words["safeTitle"], help = null)
    val row = GameUi.row(activity, 16f)
    row.addView(picture("lock", 56f, GameUi.WARN))
    val say = GameUi.column(activity, 4f)
    say.addView(GameUi.text(activity, words["safeText"], 15f))
    say.addView(GameUi.text(activity, host, 13f, GameUi.MUTED))
    row.addView(say, GameUi.weighted())
    window.body.addView(row)
    val ok = GameButton(activity, words["ok"], null, ok = true)
    ok.setOnClickListener { window.dismiss() }
    val code = QrCode.encode(link.toByteArray(Charsets.UTF_8))
    window.footStart.addView(ok, GameUi.weighted())
    if (code != null) {
      val qr = GameButton(activity, words["qr"], "qr")
      qr.setOnClickListener {
        window.body.removeAllViews()
        window.footStart.removeAllViews()
        val shownRow = GameUi.row(activity, 16f)
        shownRow.addView(QrView(activity, code), LinearLayout.LayoutParams(GameUi.px(activity, 140f), GameUi.px(activity, 140f)))
        val text = GameUi.column(activity, 6f)
        text.addView(GameUi.text(activity, words["qrText"], 15f))
        text.addView(GameUi.text(activity, host, 13f, GameUi.MUTED))
        shownRow.addView(text, GameUi.weighted())
        window.body.addView(shownRow)
      }
      window.footStart.addView(qr, GameUi.weighted())
    }
    show(window)
  }

  // Packs, shaders or mods: the catalog first, a file from the phone, the launcher.
  private fun packs(kind: String, dir: File) {
    val title = words[mapOf("resourcepacks" to "packs", "shaderpacks" to "shaders", "mods" to "mods")[kind] ?: "packs"]
    val own = (dir.list() ?: emptyArray()).count { !it.startsWith(".") }
    val version = facts.substringBefore(" · ").ifBlank { facts }
    val countWord = if (own == 0) words["ownNone"] else words["own"].replace("{count}", own.toString())
    val helpLines =
      listOf(
        "catalog" to words[if (kind == "mods") "helpModsCatalog" else "helpCatalog"].replace("{version}", version),
        "phone" to words["helpPhone"],
        "launcher" to words[if (kind == "mods") "helpRestart" else if (oldGame) "helpOldGame" else "helpAppears"],
      )
    val window = window(title, helpLines)
    window.body.addView(factsLine(listOf(countWord, version)))
    val tiles = GameUi.row(activity, 10f)
    val folder = kind.removeSuffix("s")
    tiles.addView(tile(words["catalog"], "catalog", ok = true) { window.dismiss(); toLauncher("catalog-$kind") }, GameUi.weighted())
    tiles.addView(
      tile(words["fromPhone"], "phone") {
        window.dismiss()
        adding = dir to namesIn(dir)
        toLauncher("add-$kind")
      },
      GameUi.weighted(),
    )
    tiles.addView(tile(words["inLauncher"], "launcher") { window.dismiss(); toLauncher("files-$kind") }, GameUi.weighted())
    window.body.addView(tiles)
    Log.i(TAG, "link: window $folder")
    show(window)
  }

  // A world of saves/: its size and when it was played; a copy, sending it, the launcher.
  private fun world(dir: File) {
    val window =
      window(
        dir.name,
        listOf("copy" to words["helpSaveCopy"], "share" to words["helpSend"]),
      )
    val factsView = factsLine(listOf("…"))
    window.body.addView(factsView)
    Thread {
      try {
        val size = sizeOf(dir)
        val played = File(dir, "level.dat").lastModified()
        val line =
          words["worldFacts"]
            .replace("{size}", Formatter.formatShortFileSize(activity, size))
            .replace("{when}", DateUtils.getRelativeTimeSpanString(played, System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString())
        main.post { if (!closed) factsView.text = line }
      } catch (e: Exception) {
        Log.w(TAG, "link: world facts not read, ${e.javaClass.simpleName}")
      }
    }.start()
    val tiles = GameUi.row(activity, 10f)
    tiles.addView(
      tile(words["saveCopy"], "copy", ok = true) {
        window.dismiss()
        work {
          val backups = File(gameDir, "backups").apply { mkdirs() }
          val stamp = SimpleDateFormat("yyyy-MM-dd_HH-mm-ss", Locale.ROOT).format(Date())
          zipWorld(dir, File(backups, "${stamp}_${dir.name}.zip"))
          words["copySaved"]
        }
      },
      GameUi.weighted(),
    )
    tiles.addView(
      tile(words["sendFriend"], "share") {
        window.dismiss()
        work {
          val out = shareFile("${dir.name}.zip")
          zipWorld(dir, out)
          main.post { if (showable()) send(out, "application/zip") }
          null
        }
      },
      GameUi.weighted(),
    )
    tiles.addView(tile(words["inLauncher"], "launcher") { window.dismiss(); toLauncher("worlds") }, GameUi.weighted())
    window.body.addView(tiles)
    Log.i(TAG, "link: window world")
    show(window)
  }

  // Minecraft's own copies (backups/*.zip): the newest few, each brought back as a new world.
  private fun copies(dir: File) {
    val zips = (dir.listFiles() ?: emptyArray()).filter { it.isFile && it.name.endsWith(".zip") }.sortedByDescending { it.lastModified() }
    val window = window(words["copies"], listOf("restore" to words["helpRestore"]))
    val total = zips.sumOf { it.length() }
    window.body.addView(
      factsLine(
        if (zips.isEmpty()) listOf(words["copiesNone"])
        else listOf(words["copiesFacts"].replace("{count}", zips.size.toString()).replace("{size}", Formatter.formatShortFileSize(activity, total))),
      ),
    )
    for (zip in zips.take(SHOWN_COPIES)) {
      val row = GameUi.row(activity, 12f)
      row.background = BlockDrawable(GameUi.dp(activity, 1f), BlockDrawable.CHOICE)
      row.setPaddingRelative(GameUi.px(activity, 10f), GameUi.px(activity, 6f), GameUi.px(activity, 8f), GameUi.px(activity, 6f))
      row.addView(picture("copy", 28f, GameUi.MUTED))
      val say = GameUi.column(activity, 2f)
      say.addView(GameUi.text(activity, worldNameOf(zip), 15f, bold = true).apply { maxLines = 1 })
      val line =
        DateUtils.getRelativeTimeSpanString(zip.lastModified(), System.currentTimeMillis(), DateUtils.MINUTE_IN_MILLIS).toString() +
          " · " + Formatter.formatShortFileSize(activity, zip.length())
      say.addView(GameUi.text(activity, line, 12.5f, GameUi.MUTED))
      row.addView(say, GameUi.weighted())
      val back = GameButton(activity, words["restore"], "restore")
      back.setOnClickListener {
        window.dismiss()
        work {
          val name = restore(zip, File(gameDir, "saves"))
          words["restored"].replace("{name}", name)
        }
      }
      row.addView(back)
      window.body.addView(row)
    }
    val all = GameButton(activity, words["allCopies"], "launcher")
    all.setOnClickListener { window.dismiss(); toLauncher("worlds") }
    window.footStart.addView(all, GameUi.weighted())
    Log.i(TAG, "link: window copies")
    show(window)
  }

  // A screenshot: the picture, when and how big; share it, or all of them in the launcher.
  private fun screenshot(file: File) {
    val window = window(words["screenshot"], help = null)
    val row = GameUi.row(activity, 14f)
    val image = ImageView(activity)
    image.scaleType = ImageView.ScaleType.CENTER_CROP
    row.addView(image, LinearLayout.LayoutParams(GameUi.px(activity, 188f), GameUi.px(activity, 85f)))
    val say = GameUi.column(activity, 4f)
    val stamp = SimpleDateFormat("d MMMM, HH:mm", Locale.getDefault()).format(Date(file.lastModified()))
    say.addView(GameUi.text(activity, stamp, 15f, bold = true))
    val size = GameUi.text(activity, Formatter.formatShortFileSize(activity, file.length()), 13f, GameUi.MUTED)
    say.addView(size)
    row.addView(say, GameUi.weighted())
    window.body.addView(row)
    Thread {
      val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
      BitmapFactory.decodeFile(file.path, bounds)
      val sample = BitmapFactory.Options().apply { inSampleSize = maxOf(1, bounds.outWidth / 400) }
      val bitmap = if (bounds.outWidth in 1..MAX_SIDE && bounds.outHeight in 1..MAX_SIDE) BitmapFactory.decodeFile(file.path, sample) else null
      main.post {
        if (closed) return@post
        if (bitmap != null) image.setImageBitmap(bitmap)
        if (bounds.outWidth > 0) size.text = "${bounds.outWidth} × ${bounds.outHeight} · ${Formatter.formatShortFileSize(activity, file.length())}"
      }
    }.start()
    val share = GameButton(activity, words["share"], "share", ok = true)
    share.setOnClickListener {
      window.dismiss()
      work {
        val out = shareFile(file.name)
        file.copyTo(out, overwrite = true)
        main.post { if (showable()) send(out, "image/png") }
        null
      }
    }
    val all = GameButton(activity, words["allShots"], "pictures")
    all.setOnClickListener { window.dismiss(); toLauncher("gallery") }
    window.footStart.addView(share, GameUi.weighted())
    window.footStart.addView(all, GameUi.weighted())
    Log.i(TAG, "link: window screenshot")
    show(window)
  }

  /** On the game screen's return: a note when the folder the player added to has a new file. */
  fun back() {
    val (dir, before) = adding ?: return
    adding = null
    val added = (dir.list() ?: emptyArray()).filter { it !in before && !it.startsWith(".") }
    if (added.isNotEmpty()) note(words["added"].replace("{name}", added.first()))
  }

  private fun namesIn(dir: File): Set<String> = (dir.list() ?: emptyArray()).toSet()

  private fun window(title: String, help: List<Pair<String, String>>?): GameWindow {
    popup?.dismiss()
    popup = null
    shown?.dismiss()
    shown = null
    val window = GameWindow(activity, title)
    window.narrow = false
    if (help != null) {
      val button = GameButton(activity, null, "help")
      button.contentDescription = words["help"]
      button.setOnClickListener { helpPopup(button, help) }
      window.head.addView(button)
    }
    window.close.contentDescription = words["close"]
    return window
  }

  private fun show(window: GameWindow) {
    if (!showable()) return
    try {
      window.show()
      shown = window
    } catch (e: WindowManager.BadTokenException) {
      Log.w(TAG, "link: window not shown, the screen is gone")
    }
  }

  /** The game screen ends: its windows close with it, and no job's note comes after. */
  fun close() {
    closed = true
    main.removeCallbacksAndMessages(null)
    popup?.dismiss()
    popup = null
    shown?.dismiss()
    shown = null
    jobs.shutdown()
  }

  private fun showable(): Boolean = !closed && !activity.isFinishing && !activity.isDestroyed

  // The lines of a window's "?" under it, closed by a touch anywhere.
  private fun helpPopup(anchor: View, lines: List<Pair<String, String>>) {
    val box = GameUi.column(activity, 10f)
    box.background = BlockDrawable(GameUi.dp(activity, 1f), BlockDrawable.WINDOW)
    box.setPaddingRelative(GameUi.px(activity, 14f), GameUi.px(activity, 12f), GameUi.px(activity, 14f), GameUi.px(activity, 14f))
    for ((icon, line) in lines) {
      val row = GameUi.row(activity, 10f)
      row.gravity = Gravity.TOP
      row.addView(picture(icon, 20f, if (icon == "catalog") GameUi.ACCENT else GameUi.TEXT))
      row.addView(GameUi.text(activity, line, 13.5f), GameUi.weighted())
      box.addView(row)
    }
    val width = GameUi.px(activity, 330f)
    if (!showable()) return
    this.popup?.dismiss()
    val popup = PopupWindow(box, width, ViewGroup.LayoutParams.WRAP_CONTENT, true)
    popup.isOutsideTouchable = true
    popup.elevation = GameUi.dp(activity, 8f)
    popup.setOnDismissListener { if (this.popup === popup) this.popup = null }
    try {
      popup.showAsDropDown(anchor, anchor.width - width, GameUi.px(activity, 6f))
      this.popup = popup
    } catch (e: WindowManager.BadTokenException) {
      Log.w(TAG, "link: help not shown, the screen is gone")
    }
  }

  private fun factsLine(parts: List<String>) = GameUi.text(activity, parts.filter { it.isNotBlank() }.joinToString(" · "), 13f, GameUi.MUTED)

  private fun tile(word: String, icon: String, ok: Boolean = false, act: () -> Unit): GameButton =
    GameButton(activity, word, icon, ok = ok, over = true).apply { setOnClickListener { act() } }

  private fun picture(icon: String, size: Float, color: Int): View =
    ImageView(activity).apply { setImageDrawable(IconDrawable(TouchIcons.path(icon), IconDrawable.cellFor(activity, size), color)) }

  // Work off the screen's thread, one job after another, then its note.
  private fun work(job: () -> String?) {
    if (closed) return
    try {
      jobs.execute {
        val said =
          try {
            job()
          } catch (e: Exception) {
            Log.w(TAG, "link: window work failed, ${e.javaClass.simpleName}")
            null
          }
        if (said != null) main.post { note(said) }
      }
    } catch (e: java.util.concurrent.RejectedExecutionException) {
      Log.w(TAG, "link: window work after the screen closed")
    }
  }

  // A short note over the game for a few seconds.
  fun note(word: String) {
    if (!showable()) return
    val root = activity.findViewById<ViewGroup>(android.R.id.content) ?: return
    val view = GameUi.text(activity, word, 14f)
    view.background = BlockDrawable(GameUi.dp(activity, 1f), BlockDrawable.WINDOW)
    view.setPaddingRelative(GameUi.px(activity, 14f), GameUi.px(activity, 9f), GameUi.px(activity, 14f), GameUi.px(activity, 11f))
    root.addView(
      view,
      FrameLayout.LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT, Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply {
        bottomMargin = GameUi.px(activity, 14f)
      },
    )
    main.postDelayed({ root.removeView(view) }, NOTE_MS)
  }

  private fun toLauncher(screen: String) {
    Log.i(TAG, "link: to the launcher, $screen")
    GameWorld.toLauncher(activity, screen)
  }

  // A file in a folder of its own in the cache's share folder (the app's FileProvider
  // hands out only the cache). Earlier shares stay for a while: the app the player sent one
  // to may still be reading it.
  private fun shareFile(name: String): File {
    val dir = File(activity.cacheDir, "share").apply { mkdirs() }
    val now = System.currentTimeMillis()
    (dir.listFiles() ?: emptyArray()).filter { now - it.lastModified() > SHARE_KEEP_MS }.forEach { it.deleteRecursively() }
    var stamp = now
    while (File(dir, stamp.toString()).exists()) stamp++
    val own = File(dir, stamp.toString()).apply { mkdirs() }
    return File(own, safeName(name))
  }

  private fun send(file: File, type: String) {
    try {
      val uri = FileProvider.getUriForFile(activity, "${activity.packageName}.fileprovider", file)
      val intent = Intent(Intent.ACTION_SEND).setType(type).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      activity.startActivity(Intent.createChooser(intent, null))
    } catch (e: Exception) {
      Log.w(TAG, "link: share failed, ${e.javaClass.simpleName}")
    }
  }

  // A world as Minecraft zips its own copies: the world's folder inside, without its lock.
  private fun zipWorld(dir: File, out: File) {
    val base = dir.canonicalFile
    val part = File(out.path + ".part")
    try {
      ZipOutputStream(FileOutputStream(part)).use { zip ->
        worldFiles(base).filter { it.name != "session.lock" }.forEach { file ->
          zip.putNextEntry(ZipEntry(base.name + "/" + file.relativeTo(base).invariantSeparatorsPath))
          FileInputStream(file).use { it.copyTo(zip) }
          zip.closeEntry()
        }
      }
      if (!part.renameTo(out)) throw IOException("rename")
    } finally {
      part.delete()
    }
  }

  private fun sizeOf(dir: File): Long = worldFiles(dir.canonicalFile).sumOf { it.length() }

  // The world's name in a copy: Minecraft names them <time>_<world>.zip.
  private fun worldNameOf(zip: File): String = zip.name.removeSuffix(".zip").let { n -> COPY_NAME.matchEntire(n)?.groupValues?.get(1) ?: n }

  companion object {
    private const val TAG = "game"
    private const val SHOWN_COPIES = 3
    private const val NOTE_MS = 4_000L
    private const val SHARE_KEEP_MS = 60 * 60 * 1000L
    private const val MAX_SIDE = 8192
    private val COPY_NAME = Regex("^\\d{4}-\\d{2}-\\d{2}_\\d{2}-\\d{2}-\\d{2}_(.+)$")
    // A copy brought back is at most this much unpacked, in at most this many files.
    const val MOST_BYTES = 4L * 1024 * 1024 * 1024
    const val MOST_FILES = 200_000

    /**
     * The world's own files under `base` (a canonical folder): never a link, to a file or
     * a folder, so a world neither hands out a file from elsewhere in the app nor walks a
     * loop of links.
     */
    fun worldFiles(base: File): Sequence<File> =
      base
        .walkTopDown()
        .onEnter { it == base || !Files.isSymbolicLink(it.toPath()) }
        .filter { it.isFile && !Files.isSymbolicLink(it.toPath()) && inside(it, base) }

    private fun inside(file: File, base: File): Boolean =
      try {
        file.canonicalFile.path.startsWith(base.path + File.separator)
      } catch (e: IOException) {
        false
      }

    fun safeName(name: String): String =
      name.map { if (it.isLetterOrDigit() || it in " ._-()") it else '_' }.joinToString("").trim().trimStart('.').take(80).ifEmpty { "world" }

    /**
     * Brings a copy back as a new world in `saves`: the zip's one top folder (or its
     * files) unpacked under a name no world has, never outside it. The world's name.
     */
    fun restore(zip: File, saves: File): String {
      saves.mkdirs()
      val wanted = safeName(COPY_NAME.matchEntire(zip.name.removeSuffix(".zip"))?.groupValues?.get(1) ?: zip.name.removeSuffix(".zip"))
      var name = wanted
      var n = 2
      while (File(saves, name).exists()) name = "$wanted ($n)".also { n++ }
      val target = File(saves, name).canonicalFile
      val part = File(saves, ".$name.part").canonicalFile
      part.deleteRecursively()
      try {
        ZipInputStream(FileInputStream(zip)).use { input ->
          var top: String? = null
          var bytes = 0L
          var files = 0
          while (true) {
            val entry = input.nextEntry ?: break
            val path = entry.name.replace('\\', '/')
            if (path.startsWith("/") || path.split('/').any { it == ".." }) throw IOException("outside")
            val first = path.substringBefore('/')
            if (top == null) top = if (path.contains('/')) first else ""
            val inside = if (top!!.isNotEmpty() && path.startsWith("$top/")) path.removePrefix("$top/") else path
            if (inside.isEmpty()) continue
            val out = File(part, inside).canonicalFile
            if (!out.path.startsWith(part.path + File.separator)) throw IOException("outside")
            if (entry.isDirectory) {
              out.mkdirs()
              continue
            }
            if (++files > MOST_FILES) throw IOException("too many")
            out.parentFile?.mkdirs()
            FileOutputStream(out).use { output ->
              val buffer = ByteArray(64 * 1024)
              while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                bytes += read
                if (bytes > MOST_BYTES) throw IOException("too big")
                output.write(buffer, 0, read)
              }
            }
          }
        }
        if (!File(part, "level.dat").isFile) throw IOException("not a world")
        if (!part.renameTo(target)) throw IOException("rename")
      } finally {
        part.deleteRecursively()
      }
      return name
    }
  }
}

// Where a folder link points, in the game's folder: a kind the windows know.
internal class Place(val kind: String, val file: File) {
  companion object {
    fun of(file: File, game: File): Place? {
      val root = try {
        game.canonicalFile
      } catch (e: IOException) {
        return null
      }
      val path = file.relativeTo(root).invariantSeparatorsPath
      if (path.startsWith("..")) return null
      val parts = path.split('/').filter { it.isNotEmpty() }
      return when {
        parts.size == 1 && parts[0] in setOf("resourcepacks", "shaderpacks", "mods", "backups", "screenshots", "saves") -> Place(parts[0], file)
        parts.size == 2 && parts[0] == "saves" && File(file, "level.dat").isFile -> Place("world", file)
        parts.size == 2 && parts[0] == "screenshots" && file.isFile && file.name.endsWith(".png") -> Place("screenshot", file)
        else -> null
      }
    }
  }
}

// A QR code drawn black on white, with its quiet edge.
internal class QrView(context: Context, private val code: QrCode) : View(context) {
  private val paint = Paint().apply { color = Color.BLACK }

  override fun onDraw(canvas: Canvas) {
    canvas.drawColor(Color.WHITE)
    val cells = code.size() + 8
    val cell = minOf(width, height).toFloat() / cells
    for (y in 0 until code.size()) {
      for (x in 0 until code.size()) {
        if (code.dark(x, y)) canvas.drawRect((x + 4) * cell, (y + 4) * cell, (x + 5) * cell, (y + 5) * cell, paint)
      }
    }
  }
}

// The link windows' words in the launcher's language (phone.rs, LinkWords), each checked
// as TouchWords' are; the source language's for any missing or not right.
class LinkWords(private val words: Map<String, String> = emptyMap()) {
  operator fun get(key: String): String = words[key] ?: ENGLISH[key] ?: key

  companion object {
    private const val MAX = 200

    fun from(json: JSONObject?): LinkWords {
      if (json == null) return LinkWords()
      val taken = HashMap<String, String>()
      for (key in ENGLISH.keys) {
        val word = json.optString(key, "")
        if (word.isNotBlank() && word.length <= MAX && word.none { it < ' ' }) taken[key] = word
      }
      return LinkWords(taken)
    }

    // As ui.native.phoneLinks in src/locales/messages/en.json.
    val ENGLISH =
      mapOf(
        "packs" to "Resource packs",
        "shaders" to "Shaders",
        "mods" to "Mods",
        "datapacks" to "Data packs",
        "own" to "Your own: {count}",
        "ownNone" to "None of your own yet",
        "catalog" to "Find in catalog",
        "fromPhone" to "Add from phone",
        "inLauncher" to "Open in launcher",
        "added" to "Added and checked: {name}",
        "helpCatalog" to "Catalog: packs for {version} that Fenek has already checked.",
        "helpPhone" to "From your phone: pick a file, say from Downloads. Fenek checks it first.",
        "helpAppears" to "A new one shows up in the game's list right away, no restart needed.",
        "helpOldGame" to "A new one shows up once you reopen this screen.",
        "helpRestart" to "New mods start working after you restart the game.",
        "helpModsCatalog" to "Catalog: mods for {version} that Fenek has already checked.",
        "saveCopy" to "Save a copy",
        "copySaved" to "Copy saved",
        "sendFriend" to "Send to a friend",
        "worldFacts" to "{size} · played {when}",
        "helpSaveCopy" to "The copy goes to World copies, and you can bring it back any time.",
        "helpSend" to "Your friend gets the world as one file to open in Fenek or Minecraft.",
        "copies" to "World copies",
        "copiesFacts" to "Copies: {count} · {size}",
        "copiesNone" to "No copies yet",
        "restore" to "Restore",
        "restored" to "Restored as a new world: {name}",
        "allCopies" to "All copies in the launcher",
        "helpRestore" to "“Restore” turns the copy into a separate world, so nothing gets overwritten.",
        "screenshot" to "Screenshot",
        "share" to "Share",
        "allShots" to "All screenshots",
        "safeTitle" to "Ask a grown-up to open this link",
        "safeText" to "Kids mode doesn't open links from the game.",
        "ok" to "Got it",
        "qr" to "QR for a parent",
        "qrText" to "Ask a parent to scan this code with their phone to open the link.",
        "noBrowser" to "There's no browser on this phone to open the link.",
        "help" to "Help",
        "close" to "Close",
      )
  }
}
