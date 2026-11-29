package to.fenek.launcher.files

import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.IOException
import java.util.UUID

@InvokeArg
class MoveReadArgs {
  var launcher: String = ""
}

@InvokeArg
class MoveFillArgs {
  var paths: Array<String> = arrayOf()
}

/**
 * Moving over from another phone launcher (src-tauri/src/mods/import/phone.rs).
 *
 * PojavLauncher, Amethyst, Zalith Launcher 2 and Fold Craft Launcher keep their games in
 * their own app folders, which Android 11 and newer close to every other app. Each of them
 * shows its folder to the system's folder window through a documents provider, so the
 * player can let us read it: the window opens right on that launcher's folder, and the
 * player presses "Use this folder" and "Allow". The access is read only and lasts while
 * the launcher runs: it is never kept (no persisted permission), and nothing in the other
 * launcher's folder is ever changed.
 *
 * The first pass copies into cache/move/<random>/ what tells the builds apart (their
 * version files, settings and mods) and only counts the worlds, screenshots and packs of
 * each game folder; the core reads that copy with the code that reads a computer's
 * folder. The second pass copies the counted folders of the builds the player chose. The
 * game itself, its libraries and assets, programs, logs and the launchers' own accounts
 * are never copied: the launcher installs the game itself and checks it.
 *
 * Names from the other launcher's provider are data: one that could leave the copy's
 * folder (`/`, `..`, a NUL, control or direction characters) is skipped. No capability
 * names this plugin, so only the core reaches it. Nothing here is logged.
 */
@TauriPlugin
class MovePlugin(private val activity: Activity) : Plugin(activity) {
  override fun load(webView: android.webkit.WebView) {
    super.load(webView)
    // An earlier run's copy: the move ends with that run.
    val cache = activity.applicationContext.cacheDir
    Thread { File(cache, MOVE).deleteRecursively() }.start()
  }

  /** The phone launchers installed here, by our word for each. */
  @Command
  fun launchers(invoke: Invoke) {
    val manager = activity.packageManager
    val found = JSArray()
    for (word in LAUNCHERS.map { it.word }.distinct()) {
      if (LAUNCHERS.any { it.word == word && installed(manager, it.pkg) }) found.put(word)
    }
    invoke.resolve(JSObject().put("launchers", found))
  }

  /** The system's folder window on the launcher's folder, then the first pass. */
  @Command
  fun read(invoke: Invoke) {
    val word = invoke.parseArgs(MoveReadArgs::class.java).launcher
    val launcher = byWord(activity.packageManager, word)
    if (launcher == null) {
      invoke.resolve(JSObject().put("problem", "failed"))
      return
    }
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT_TREE)
    intent.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    initialUri(activity.applicationContext, launcher)?.let {
      intent.putExtra(DocumentsContract.EXTRA_INITIAL_URI, it)
    }
    startActivityForResult(invoke, intent, "granted")
  }

  @ActivityCallback
  fun granted(invoke: Invoke, result: ActivityResult) {
    val tree = result.data?.data
    val word = invoke.parseArgs(MoveReadArgs::class.java).launcher
    val launcher = byWord(activity.packageManager, word)
    if (result.resultCode != Activity.RESULT_OK || tree == null || launcher == null) {
      invoke.resolve(JSObject().put("wrong", true))
      return
    }
    // Only that launcher's own folder: another provider is another app's.
    if (tree.authority != launcher.authority) {
      invoke.resolve(JSObject().put("wrong", true))
      return
    }
    Thread {
      try {
        invoke.resolve(firstPass(activity.applicationContext, tree, launcher))
      } catch (_: NoSpace) {
        forgetAll(activity.applicationContext)
        invoke.resolve(JSObject().put("problem", "no_space"))
      } catch (_: Exception) {
        forgetAll(activity.applicationContext)
        invoke.resolve(JSObject().put("problem", "unreadable"))
      }
    }.start()
  }

  /** The second pass: the counted folders the core names, from the first pass's list. */
  @Command
  fun fill(invoke: Invoke) {
    val paths = invoke.parseArgs(MoveFillArgs::class.java).paths.take(MAX_FILL)
    val context = activity.applicationContext
    Thread {
      try {
        for (path in paths) {
          val held = synchronized(lock) { deferred[path] } ?: continue
          val budget = Budget(MAX_FILES, Long.MAX_VALUE)
          val target = File(path)
          target.mkdirs()
          copyTree(context, held.tree, held.document, target, 0, budget, null)
          synchronized(lock) { deferred.remove(path) }
        }
        invoke.resolve(JSObject())
      } catch (_: NoSpace) {
        invoke.resolve(JSObject().put("problem", "no_space"))
      } catch (_: Exception) {
        invoke.resolve(JSObject().put("problem", "unreadable"))
      }
    }.start()
  }

  /** The move is over: the copy and what was counted go. */
  @Command
  fun forget(invoke: Invoke) {
    forgetAll(activity.applicationContext)
    invoke.resolve(JSObject())
  }

  /** A phone launcher: our word, its app, its provider and its folder's document. */
  private class Launcher(
    val word: String,
    val pkg: String,
    val authority: String,
    // Zalith and FCL: the provider's root is the package name, with `android_data`.
    val rootIsPackage: Boolean,
  )

  /** A counted folder of the first pass, copied in the second. */
  private class Held(val tree: Uri, val document: String)

  private class NoSpace : IOException()

  private class TooMany : IOException()

  /** What a pass may still copy. */
  private class Budget(var files: Int, var bytes: Long)

  private fun firstPass(context: Context, tree: Uri, launcher: Launcher): JSObject {
    forgetAll(context)
    val root = DocumentsContract.getTreeDocumentId(tree)
    // The game folder: the window's folder itself, or `.minecraft` under it, under
    // `files`, or under `android_data/files` (Zalith's and FCL's root).
    val home =
      when {
        nameOf(root) == ".minecraft" -> null
        else ->
          listOf(listOf(), listOf("files"), listOf("android_data", "files")).firstNotNullOfOrNull {
            path ->
            val dir = walkTo(context, tree, root, path) ?: return@firstNotNullOfOrNull null
            if (child(context, tree, dir, ".minecraft") != null) dir else null
          }
      }
    val game = if (home == null) root else child(context, tree, home, ".minecraft")
    if (game == null) return JSObject().put("wrong", true)
    val out = File(File(context.cacheDir, MOVE), UUID.randomUUID().toString())
    if (!out.mkdirs()) throw NoSpace()
    val budget = Budget(MAX_FILES, MAX_FIRST)
    val counted = JSArray()
    val gameOut = File(out, ".minecraft")
    copyTree(context, tree, game, gameOut, 0, budget, Counting(counted, ""))
    // PojavLauncher's and Amethyst's modpacks play beside `.minecraft`.
    if (home != null) {
      child(context, tree, home, "custom_instances")?.let {
        copyTree(context, tree, it, File(out, "custom_instances"), 0, budget, Counting(counted, "custom_instances"))
      }
    }
    return JSObject()
      .put("game", gameOut.absolutePath)
      .put("deferred", counted)
      .put("free", context.cacheDir.usableSpace)
  }

  /** The first pass's counting: which folders wait for the second. */
  private class Counting(val list: JSArray, val base: String)

  /**
   * Copies a folder of the provider into `target`, within the budget. With `counting`,
   * the worlds, screenshots and packs of each game folder are only counted.
   */
  private fun copyTree(
    context: Context,
    tree: Uri,
    document: String,
    target: File,
    depth: Int,
    budget: Budget,
    counting: Counting?,
    rel: String = counting?.base ?: "",
  ) {
    if (depth > MAX_DEPTH) return
    target.mkdirs()
    for (entry in children(context, tree, document)) {
      val name = entry.name
      val path = if (rel.isEmpty()) name else "$rel/$name"
      if (entry.dir) {
        if (counting != null && skippedDir(path, name)) continue
        val into = File(target, name)
        if (counting != null && countedDir(path, name)) {
          val (bytes, files) = sizeOf(context, tree, entry.document, depth + 1)
          synchronized(lock) { deferred[into.absolutePath] = Held(tree, entry.document) }
          counting.list.put(
            JSObject().put("path", into.absolutePath).put("bytes", bytes).put("files", files),
          )
          continue
        }
        copyTree(context, tree, entry.document, into, depth + 1, budget, counting, path)
      } else {
        if (counting != null && skippedFile(path, name)) continue
        if (counting != null && entry.size > MAX_FILE_FIRST) continue
        budget.files -= 1
        if (budget.files < 0 || entry.size > budget.bytes) throw TooMany()
        val room = context.cacheDir.usableSpace - SPARE
        if (room < maxOf(entry.size, 0)) throw NoSpace()
        // The provider's size may be missing or wrong, so the copy itself is bounded: by
        // what it said, the budget, a first pass's file cap and the room left.
        val cap = if (counting != null) minOf(budget.bytes, MAX_FILE_FIRST) else budget.bytes
        val known = if (entry.size >= 0) entry.size else Long.MAX_VALUE
        val limit = minOf(known, cap, room)
        val over: IOException =
          when (limit) {
            known -> IOException("more than its size")
            room -> NoSpace()
            else -> TooMany()
          }
        budget.bytes -= copyFile(context, tree, entry.document, File(target, name), limit, over)
      }
    }
  }

  /** Copies one file, at most `limit` bytes (`over` past it); how many it copied. */
  private fun copyFile(
    context: Context,
    tree: Uri,
    document: String,
    target: File,
    limit: Long,
    over: IOException,
  ): Long {
    val uri = DocumentsContract.buildDocumentUriUsingTree(tree, document)
    try {
      val input = context.contentResolver.openInputStream(uri) ?: throw IOException()
      return input.use { FilesPlugin.copyBounded(it, target, limit) }
    } catch (_: FilesPlugin.Companion.TooLarge) {
      target.delete()
      throw over
    } catch (e: IOException) {
      target.delete()
      if ((e.message ?: "").contains("ENOSPC")) throw NoSpace()
      throw e
    }
  }

  /** A counted folder's bytes and files, bounded. */
  private fun sizeOf(context: Context, tree: Uri, document: String, depth: Int): Pair<Long, Long> {
    var bytes = 0L
    var files = 0L
    val stack = ArrayDeque(listOf(document to depth))
    var seen = 0
    while (stack.isNotEmpty()) {
      val (doc, d) = stack.removeLast()
      if (d > MAX_DEPTH) continue
      for (entry in children(context, tree, doc)) {
        seen += 1
        if (seen > MAX_ENTRIES) throw TooMany()
        if (entry.dir) stack.add(entry.document to d + 1)
        else {
          files += 1
          bytes += maxOf(entry.size, 0)
        }
      }
    }
    return bytes to files
  }

  private class Entry(val document: String, val name: String, val dir: Boolean, val size: Long)

  /** A folder's entries whose names are safe to write, at most [MAX_CHILDREN]. */
  private fun children(context: Context, tree: Uri, document: String): List<Entry> {
    val uri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, document)
    val columns =
      arrayOf(
        Document.COLUMN_DOCUMENT_ID,
        Document.COLUMN_DISPLAY_NAME,
        Document.COLUMN_MIME_TYPE,
        Document.COLUMN_SIZE,
      )
    val out = ArrayList<Entry>()
    context.contentResolver.query(uri, columns, null, null, null)?.use { c ->
      while (c.moveToNext() && out.size < MAX_CHILDREN) {
        val id = c.getString(0) ?: continue
        val name = c.getString(1) ?: continue
        if (!safeName(name)) continue
        val dir = c.getString(2) == Document.MIME_TYPE_DIR
        val size = if (c.isNull(3)) -1L else c.getLong(3)
        out.add(Entry(id, name, dir, size))
      }
    }
    return out
  }

  private fun child(context: Context, tree: Uri, document: String, name: String): String? =
    children(context, tree, document).firstOrNull { it.dir && it.name == name }?.document

  private fun walkTo(context: Context, tree: Uri, root: String, path: List<String>): String? {
    var at = root
    for (part in path) at = child(context, tree, at, part) ?: return null
    return at
  }

  companion object {
    const val MOVE = "move"
    private const val SPARE = 64L * 1024 * 1024
    private const val MAX_DEPTH = 16
    private const val MAX_CHILDREN = 4096
    private const val MAX_ENTRIES = 200_000
    private const val MAX_FILES = 50_000
    private const val MAX_FILL = 256
    // The first pass: mods and settings of every build, never a world.
    private const val MAX_FIRST = 8L * 1024 * 1024 * 1024
    private const val MAX_FILE_FIRST = 256L * 1024 * 1024

    private val LAUNCHERS =
      listOf(
        Launcher("pojav", "net.kdt.pojavlaunch", "net.kdt.pojavlaunch.scoped.gamefolder", false),
        // The builds on GitHub's releases are their debug builds: another package and
        // provider, the same folder layout.
        Launcher(
          "pojav",
          "net.kdt.pojavlaunch.debug",
          "net.kdt.pojavlaunch.scoped.gamefolder.debug",
          false,
        ),
        Launcher(
          "amethyst",
          "org.angelauramc.amethyst",
          "org.angelauramc.amethyst.scoped.gamefolder",
          false,
        ),
        Launcher(
          "amethyst",
          "org.angelauramc.amethyst.debug",
          "org.angelauramc.amethyst.scoped.gamefolder.debug",
          false,
        ),
        Launcher(
          "zalith",
          "com.movtery.zalithlauncher.v2",
          "com.movtery.zalithlauncher.v2.document.provider",
          true,
        ),
        Launcher("fcl", "com.tungsten.fcl", "com.tungsten.fcl.document.provider", true),
      )

    private fun installed(manager: PackageManager, pkg: String): Boolean =
      try {
        manager.getPackageInfo(pkg, 0)
        true
      } catch (_: Exception) {
        false
      }

    /** The launcher of our word, its installed build first. */
    private fun byWord(manager: PackageManager, word: String): Launcher? {
      val all = LAUNCHERS.filter { it.word == word }
      return all.firstOrNull { installed(manager, it.pkg) } ?: all.firstOrNull()
    }

    private val lock = Any()
    // The first pass's counted folders, by the copy's path the core will name.
    private val deferred = HashMap<String, Held>()

    private fun forgetAll(context: Context) {
      synchronized(lock) { deferred.clear() }
      File(context.cacheDir, MOVE).deleteRecursively()
    }

    /**
     * Where the window opens: the launcher's root. Zalith's and FCL's root is their package
     * name, opened as a root; Pojav's and Amethyst's is the path of their folder, which is ours with their
     * package in it (Android 10 and newer), or games/PojavLauncher (8 and 9).
     */
    private fun initialUri(context: Context, launcher: Launcher): Uri? {
      // Zalith's and FCL's providers cannot say which root a document is in, so the window
      // opens on their root itself: a document there leaves it where it last was.
      if (launcher.rootIsPackage) {
        return try {
          DocumentsContract.buildRootUri(launcher.authority, launcher.pkg)
        } catch (_: Exception) {
          null
        }
      }
      val document =
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
          val own = context.getExternalFilesDir(null)?.absolutePath ?: return null
          own.replace("/Android/data/${context.packageName}/", "/Android/data/${launcher.pkg}/")
        } else {
          @Suppress("DEPRECATION")
          File(Environment.getExternalStorageDirectory(), "games/PojavLauncher").absolutePath
        }
      return try {
        DocumentsContract.buildDocumentUri(launcher.authority, document)
      } catch (_: Exception) {
        null
      }
    }

    /** The last part of a document id, as the four providers make them. */
    private fun nameOf(document: String) = document.trimEnd('/').substringAfterLast('/')

    /** A name from another app that stays one part of a path. */
    fun safeName(name: String): Boolean =
      name.length in 1..255 &&
        name != "." &&
        name != ".." &&
        name.none { it == '/' || it == '\\' || it == '\u0000' || it.isISOControl() || bidi(it) }

    private fun bidi(c: Char) =
      c == '‎' || c == '‏' || c == '؜' || c in '‪'..'‮' ||
        c in '⁦'..'⁩'

    /** Folders a game folder has that the launcher makes itself or that are not the player's. */
    private val SKIPPED_DIRS =
      setOf(
        "libraries", "assets", "natives", "runtime", "runtimes", "jre", "logs",
        "crash-reports", "cache", ".cache", "webcache", "webcache2", ".fabric", ".mixin.out",
        "debug", "downloads", "authlib-injector", "accounts",
      )

    /** The game folders' own folders that wait for the second pass. */
    private val COUNTED_DIRS = setOf("saves", "screenshots", "resourcepacks", "shaderpacks")

    /** A game folder: `.minecraft`'s root, a build's own, or a Pojav modpack's. */
    private fun gameFolder(parent: String): Boolean {
      if (parent.isEmpty()) return true
      val parts = parent.split('/')
      return parts.size == 2 && (parts[0] == "versions" || parts[0] == "custom_instances")
    }

    fun skippedDir(path: String, name: String): Boolean =
      name in SKIPPED_DIRS || name.contains("account", ignoreCase = true)

    fun countedDir(path: String, name: String): Boolean =
      name in COUNTED_DIRS && gameFolder(path.substringBeforeLast('/', ""))

    /** Files never copied: the game's own jar in a build's folder, logs and sign-ins. */
    fun skippedFile(path: String, name: String): Boolean {
      val lower = name.lowercase()
      val parts = path.split('/')
      if (parts.size == 3 && parts[0] == "versions" && lower.endsWith(".jar")) return true
      return lower.endsWith(".log") ||
        lower.endsWith(".log.gz") ||
        lower.contains("account") ||
        lower.contains("token") ||
        lower.contains("auth") ||
        lower == "usercache.json"
    }
  }
}
