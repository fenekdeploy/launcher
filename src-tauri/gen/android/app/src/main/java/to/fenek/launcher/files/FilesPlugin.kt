package to.fenek.launcher.files

import android.app.Activity
import to.fenek.launcher.MainActivity
import android.content.Context
import android.content.Intent
import android.content.pm.ApplicationInfo
import android.net.Uri
import android.provider.DocumentsContract
import android.provider.OpenableColumns
import androidx.activity.result.ActivityResult
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.util.UUID
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

@InvokeArg
class PickArgs {
  var title: String = ""
  // Media types the dialog shows; `*/*` for any file.
  var types: Array<String> = arrayOf("*/*")
  // The most bytes the core takes for this pick.
  var limit: Long = 0
}

@InvokeArg
class SaveArgs {
  var title: String = ""
  var name: String = "file"
  var type: String = "application/octet-stream"
}

@InvokeArg
class FillArgs {
  var document: Int = 0
  var path: String = ""
}

@InvokeArg
class ForgetArgs {
  var document: Int = 0
}

@InvokeArg
class PlaceArgs {
  var name: String = "file"
}

@InvokeArg
class ShareTextArgs {
  var text: String = ""
}

@InvokeArg
class ShareArgs {
  var path: String = ""
  var type: String = "application/octet-stream"
}

@InvokeArg
class GalleryArgs {
  // A screenshot in the app's own storage (the core resolved and checked it).
  var path: String = ""
  var name: String = "screenshot.png"
}

@InvokeArg
class AllocateArgs {
  // The bytes an install needs on the launcher's storage.
  var bytes: Long = 0
}

@InvokeArg
class OpenFolderArgs {
  // A game or world folder in the app's own storage (the core resolved and checked it).
  var path: String = ""
}

// The launcher's file picks and saves on a phone (src-tauri/src/file_dialog.rs).
// Android's dialog gives the address of another app's document (content://), which the
// core cannot open as a path. A pick is copied here into the app's cache,
// cache/picked/<random>/<clean name>, within the core's size limit, and the core reads the
// copy as it reads a file on a computer, with the same checks; it removes the copy after.
// A save is written by the core into cache/saving/<random>/ first, then copied here into
// the document the player made in the dialog, which the core knows only by a number of
// this plugin's: the core never hands over an address to write to. No capability names
// this plugin, so only the core reaches it. Nothing here is logged, and an answer says
// only its kind.
@TauriPlugin
class FilesPlugin(private val activity: Activity) : Plugin(activity) {
  // The documents the save dialog made and the core has not filled yet.
  private val documents = ConcurrentHashMap<Int, Uri>()
  private val numbers = AtomicInteger(1)

  override fun load(webView: android.webkit.WebView) {
    super.load(webView)
    // What an earlier run left: picks and saves end with that run.
    val cache = activity.applicationContext.cacheDir
    Thread {
      File(cache, PICKED).deleteRecursively()
      File(cache, SAVING).deleteRecursively()
      sweepShared(activity.applicationContext)
      // A file opened from another app waits for the page a while: older copies go (one
      // being copied now, or waiting, is younger).
      val old = System.currentTimeMillis() - SHARED_FOR_MS
      val waiting = synchronized(lock) { opened?.first }
      File(cache, OPENED).listFiles()?.forEach { dir ->
        val kept = waiting != null && waiting.startsWith(dir.absolutePath + File.separator)
        if (!kept && dir.lastModified() < old) dir.deleteRecursively()
      }
    }.start()
  }

  @Command
  fun pick(invoke: Invoke) {
    val args = invoke.parseArgs(PickArgs::class.java)
    val types = args.types.filter { TYPE.matches(it) }.take(8).ifEmpty { listOf("*/*") }
    val intent = Intent(Intent.ACTION_OPEN_DOCUMENT)
    intent.addCategory(Intent.CATEGORY_OPENABLE)
    intent.type = if (types.size == 1) types[0] else "*/*"
    if (types.size > 1) intent.putExtra(Intent.EXTRA_MIME_TYPES, types.toTypedArray())
    intent.putExtra(Intent.EXTRA_ALLOW_MULTIPLE, false)
    startActivityForResult(invoke, intent, "picked")
  }

  @ActivityCallback
  fun picked(invoke: Invoke, result: ActivityResult) {
    val uri = result.data?.data
    if (result.resultCode != Activity.RESULT_OK || uri == null) {
      invoke.resolve(JSObject())
      return
    }
    val limit = invoke.parseArgs(PickArgs::class.java).limit
    // A large file is not copied on the screen's thread.
    Thread {
      try {
        invoke.resolve(copyIn(activity.applicationContext, uri, limit))
      } catch (_: Exception) {
        invoke.resolve(JSObject().put("problem", "unreadable"))
      }
    }.start()
  }

  @Command
  fun save(invoke: Invoke) {
    val args = invoke.parseArgs(SaveArgs::class.java)
    val intent = Intent(Intent.ACTION_CREATE_DOCUMENT)
    intent.addCategory(Intent.CATEGORY_OPENABLE)
    intent.type = if (TYPE.matches(args.type)) args.type else "application/octet-stream"
    intent.putExtra(Intent.EXTRA_TITLE, cleanName(args.name))
    startActivityForResult(invoke, intent, "saved")
  }

  @ActivityCallback
  fun saved(invoke: Invoke, result: ActivityResult) {
    val uri = result.data?.data
    if (result.resultCode != Activity.RESULT_OK || uri == null) {
      invoke.resolve(JSObject())
      return
    }
    val context = activity.applicationContext
    val number = numbers.getAndIncrement()
    documents[number] = uri
    val folder = File(File(context.cacheDir, SAVING), UUID.randomUUID().toString())
    if (!folder.mkdirs()) {
      forgetDocument(context, number)
      invoke.resolve(JSObject().put("problem", "no_space"))
      return
    }
    val name = cleanName(displayName(context, uri) ?: invoke.parseArgs(SaveArgs::class.java).name)
    invoke.resolve(
      JSObject()
        .put("document", number)
        .put("path", File(folder, name).absolutePath)
        .put("name", name),
    )
  }

  @Command
  fun fill(invoke: Invoke) {
    val args = invoke.parseArgs(FillArgs::class.java)
    val context = activity.applicationContext
    val uri = documents.remove(args.document)
    val file = ownFile(context, args.path, SAVING)
    if (uri == null || file == null) {
      if (uri != null) deleteDocument(context, uri)
      invoke.resolve(JSObject().put("problem", "failed"))
      return
    }
    Thread {
      try {
        // "wt" empties a document that had bytes; some cloud providers (Drive, OneDrive)
        // take only "w", which is the same for the new, empty one the picker made.
        val out =
          try {
            context.contentResolver.openOutputStream(uri, "wt")
          } catch (e: Exception) {
            if (e !is IllegalArgumentException && e !is UnsupportedOperationException && e !is java.io.FileNotFoundException) throw e
            context.contentResolver.openOutputStream(uri, "w")
          } ?: throw IOException()
        out.use { sink -> file.inputStream().use { it.copyTo(sink, BUFFER) } }
        invoke.resolve(JSObject())
      } catch (e: IOException) {
        deleteDocument(context, uri)
        invoke.resolve(JSObject().put("problem", if (full(e)) "no_space" else "unreadable"))
      } catch (_: Exception) {
        deleteDocument(context, uri)
        invoke.resolve(JSObject().put("problem", "unreadable"))
      } finally {
        file.parentFile?.deleteRecursively()
      }
    }.start()
  }

  @Command
  fun forget(invoke: Invoke) {
    val args = invoke.parseArgs(ForgetArgs::class.java)
    forgetDocument(activity.applicationContext, args.document)
    invoke.resolve(JSObject())
  }

  // ---------------------------------------------------------------- room

  /**
   * Asks Android to make `bytes` free on the launcher's own storage: it clears other
   * apps' caches that it may clear, and nothing else. Answers whether that much is free
   * now and how much is.
   */
  @Command
  fun allocate(invoke: Invoke) {
    val args = invoke.parseArgs(AllocateArgs::class.java)
    val context = activity.applicationContext
    Thread {
      val files = context.filesDir
      val answer = JSObject()
      try {
        val storage = context.getSystemService(android.os.storage.StorageManager::class.java)
        val uuid = storage.getUuidForPath(files)
        val wanted = args.bytes.coerceIn(0L, MAX_ALLOCATE)
        if (wanted > 0 && storage.getAllocatableBytes(uuid) >= wanted) {
          storage.allocateBytes(uuid, wanted)
          answer.put("made", true)
        } else {
          answer.put("made", false)
        }
      } catch (_: Exception) {
        answer.put("made", false)
      }
      answer.put("free", files.usableSpace)
      invoke.resolve(answer)
    }.start()
  }

  /** Android's own screen for freeing storage ("Free up space"), else its storage settings. */
  @Command
  fun storage(invoke: Invoke) {
    val screens =
      listOf(
        Intent(android.os.storage.StorageManager.ACTION_MANAGE_STORAGE),
        Intent(android.provider.Settings.ACTION_INTERNAL_STORAGE_SETTINGS),
      )
    activity.runOnUiThread {
      val opened =
        screens.any { screen ->
          try {
            screen.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            MainActivity.screen(activity).startActivity(screen)
            true
          } catch (_: Exception) {
            false
          }
        }
      invoke.resolve(JSObject().put("opened", opened))
    }
  }

  // ---------------------------------------------------------------- share and Gallery

  /** Where the core writes a file to share: cache/share/<random>/<clean name>. */
  @Command
  fun place(invoke: Invoke) {
    val args = invoke.parseArgs(PlaceArgs::class.java)
    val context = activity.applicationContext
    sweepShared(context)
    val folder = File(File(context.cacheDir, SHARE), UUID.randomUUID().toString())
    if (!folder.mkdirs()) {
      invoke.resolve(JSObject().put("problem", "no_space"))
      return
    }
    val name = cleanName(args.name)
    invoke.resolve(JSObject().put("path", File(folder, name).absolutePath).put("name", name))
  }

  /**
   * Android's share sheet for a file the core wrote in cache/share: other apps get a
   * FileProvider address for that one file, read only.
   */
  @Command
  fun share(invoke: Invoke) {
    val args = invoke.parseArgs(ShareArgs::class.java)
    val context = activity.applicationContext
    val file = ownFile(context, args.path, SHARE)
    if (file == null) {
      invoke.resolve(JSObject().put("problem", "failed"))
      return
    }
    try {
      val uri =
        androidx.core.content.FileProvider.getUriForFile(
          context,
          "${context.packageName}.fileprovider",
          file,
        )
      val send = Intent(Intent.ACTION_SEND)
      send.type = if (TYPE.matches(args.type)) args.type else "application/octet-stream"
      send.putExtra(Intent.EXTRA_STREAM, uri)
      send.clipData = android.content.ClipData.newRawUri(file.name, uri)
      send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      val chooser = Intent.createChooser(send, null)
      chooser.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
      openShare(chooser)
      invoke.resolve(JSObject())
    } catch (_: Exception) {
      invoke.resolve(JSObject().put("problem", "failed"))
    }
  }

  /** Android's share sheet for a few words of the core's: an invite to a friend. */
  @Command
  fun shareText(invoke: Invoke) {
    val args = invoke.parseArgs(ShareTextArgs::class.java)
    val send = Intent(Intent.ACTION_SEND)
    send.type = "text/plain"
    send.putExtra(Intent.EXTRA_TEXT, args.text)
    openShare(Intent.createChooser(send, null))
    invoke.resolve(JSObject())
  }

  // Started on the UI thread after the answer: a failure there would end the app.
  private fun openShare(chooser: Intent) {
    activity.runOnUiThread {
      try {
        MainActivity.screen(activity).startActivity(chooser)
      } catch (_: Exception) {
        // Nothing on the phone shares (a work profile, a kiosk): nothing opens.
      }
    }
  }

  /**
   * A screenshot into the phone's Gallery, Pictures/<app name>, through MediaStore with no
   * permission (Android 10 and newer). Android 8 and 9 would need the storage permission:
   * there the answer says to share it instead.
   */
  @Command
  fun gallery(invoke: Invoke) {
    val args = invoke.parseArgs(GalleryArgs::class.java)
    val context = activity.applicationContext
    if (android.os.Build.VERSION.SDK_INT < android.os.Build.VERSION_CODES.Q) {
      invoke.resolve(JSObject().put("share", true))
      return
    }
    val file = appFile(context, args.path)
    if (file == null || !file.name.endsWith(".png", ignoreCase = true)) {
      invoke.resolve(JSObject().put("problem", "failed"))
      return
    }
    Thread {
      val resolver = context.contentResolver
      val label = context.applicationInfo.loadLabel(context.packageManager).toString()
      val values =
        android.content.ContentValues().apply {
          put(android.provider.MediaStore.MediaColumns.DISPLAY_NAME, cleanName(args.name))
          put(android.provider.MediaStore.MediaColumns.MIME_TYPE, "image/png")
          put(
            android.provider.MediaStore.MediaColumns.RELATIVE_PATH,
            "${android.os.Environment.DIRECTORY_PICTURES}/${cleanName(label)}",
          )
          put(android.provider.MediaStore.MediaColumns.IS_PENDING, 1)
        }
      val images =
        android.provider.MediaStore.Images.Media.getContentUri(
          android.provider.MediaStore.VOLUME_EXTERNAL_PRIMARY,
        )
      var uri: Uri? = null
      try {
        uri = resolver.insert(images, values) ?: throw IOException()
        val out = resolver.openOutputStream(uri) ?: throw IOException()
        out.use { sink -> file.inputStream().use { it.copyTo(sink, BUFFER) } }
        values.clear()
        values.put(android.provider.MediaStore.MediaColumns.IS_PENDING, 0)
        resolver.update(uri, values, null, null)
        invoke.resolve(JSObject().put("saved", true))
      } catch (e: Exception) {
        uri?.let {
          try {
            resolver.delete(it, null, null)
          } catch (_: Exception) {
            // Nothing more to undo.
          }
        }
        val word = if (e is IOException && full(e)) "no_space" else "unreadable"
        invoke.resolve(JSObject().put("problem", word))
      }
    }.start()
  }

  /**
   * The file another app opened in the launcher last (OpenActivity), once: its copy's
   * path, or the problem's word when it could not be copied.
   */
  @Command
  fun opened(invoke: Invoke) {
    val (path, problem) = takeOpened()
    val answer = JSObject()
    if (path != null) answer.put("path", path)
    if (problem != null) answer.put("problem", problem)
    invoke.resolve(answer)
  }

  /**
   * Opens an exposed game or world folder in Android's system file manager via our SAF
   * DocumentsProvider: the phone's own file manager for folders first (a system app, as
   * on firmware with its own), then Google/AOSP DocumentsUI. The folder's rights go
   * only to such a system app, named by package, never to whatever app claims folders;
   * if none takes it, returns `status = "fallback"` so the UI can show the guided
   * bottom-sheet instead of a raw error.
   */
  @Command
  fun openFolder(invoke: Invoke) {
    val args = invoke.parseArgs(OpenFolderArgs::class.java)
    val context = activity.applicationContext
    val docId = LauncherDocumentsProvider.documentIdForPath(context, args.path)
    if (docId == null) {
      invoke.resolve(JSObject().put("status", "unavailable"))
      return
    }
    val docUri = DocumentsContract.buildDocumentUri(LauncherDocumentsProvider.authority(context), docId)
    val baseFlags =
      Intent.FLAG_GRANT_READ_URI_PERMISSION or
        Intent.FLAG_GRANT_WRITE_URI_PERMISSION or
        Intent.FLAG_ACTIVITY_NEW_TASK

    fun buildIntent(pkg: String): Intent =
      Intent(Intent.ACTION_VIEW).apply {
        setDataAndType(docUri, DocumentsContract.Document.MIME_TYPE_DIR)
        addFlags(baseFlags)
        setPackage(pkg)
      }

    /** The app that opens folders by default, when it came with the system. */
    fun systemFolderApp(): String? {
      val probe =
        Intent(Intent.ACTION_VIEW).apply {
          setDataAndType(docUri, DocumentsContract.Document.MIME_TYPE_DIR)
        }
      val info = context.packageManager.resolveActivity(probe, 0)?.activityInfo ?: return null
      val system =
        ApplicationInfo.FLAG_SYSTEM or ApplicationInfo.FLAG_UPDATED_SYSTEM_APP
      if (info.applicationInfo.flags and system == 0) return null
      // The chooser, or this launcher itself: no file manager.
      if (info.packageName == "android" || info.packageName == context.packageName) return null
      return info.packageName
    }

    activity.runOnUiThread {
      val candidates =
        listOfNotNull(systemFolderApp(), "com.google.android.documentsui", "com.android.documentsui")
          .distinct()
          .map(::buildIntent)
      for (intent in candidates) {
        try {
          MainActivity.screen(activity).startActivity(intent)
          invoke.resolve(JSObject().put("status", "opened"))
          return@runOnUiThread
        } catch (_: Exception) {
          // Try next file manager candidate.
        }
      }
      invoke.resolve(JSObject().put("status", "fallback"))
    }
  }

  private fun forgetDocument(context: Context, number: Int) {
    val uri = documents.remove(number) ?: return
    deleteDocument(context, uri)
  }

  companion object {
    const val PICKED = "picked"
    const val SAVING = "saving"
    const val SHARE = "share"
    const val OPENED = "opened"
    // How long a shared copy stays for the app it went to (the design's hour).
    private const val SHARED_FOR_MS = 60L * 60 * 1000
    private const val BUFFER = 64 * 1024
    // At most this much is asked of Android at once: more than any install.
    private const val MAX_ALLOCATE = 64L * 1024 * 1024 * 1024
    // Room the phone keeps beyond a copy, so that a pick never fills it.
    private const val SPARE = 64L * 1024 * 1024
    private val TYPE = Regex("^[a-z*]{1,20}/[a-z0-9.+*-]{1,60}$")

    /** A file's name from another app, as data only (file_dialog.rs `clean_name`). */
    fun cleanName(name: String): String {
      val last = name.substringAfterLast('/').substringAfterLast('\\')
      var kept =
        last
          .filter { c -> !c.isISOControl() && !direction(c) && c !in ":*?\"<>|" }
          // Leading dots and blanks go together: ". .." would otherwise leave "..".
          .trimStart { it == '.' || it.isWhitespace() }
          .trim()
      // Characters and bytes both: a name holds at most 255 bytes on the phone's disk.
      if (kept.codePointCount(0, kept.length) > 120 || utf8(kept) > 240) {
        val dot = kept.lastIndexOf('.')
        val ext = if (dot > 0 && kept.length - dot - 1 in 1..16) kept.substring(dot) else ""
        val stem = if (ext.isEmpty()) kept else kept.substring(0, dot)
        kept = takeFitting(stem, 120 - ext.codePointCount(0, ext.length), 240 - utf8(ext)) + ext
      }
      return kept.ifEmpty { "file" }
    }

    private fun utf8(text: String) = text.toByteArray(Charsets.UTF_8).size

    /** The longest start of `text` within `count` characters and `bytes` UTF-8 bytes. */
    private fun takeFitting(text: String, count: Int, bytes: Int): String {
      var end = 0
      var chars = 0
      var used = 0
      while (end < text.length && chars < count) {
        val point = text.codePointAt(end)
        val size = String(Character.toChars(point)).toByteArray(Charsets.UTF_8).size
        if (used + size > bytes) break
        used += size
        chars += 1
        end += Character.charCount(point)
      }
      return text.substring(0, end)
    }

    private fun direction(c: Char) =
      c == '‎' || c == '‏' || c == '؜' || c in '‪'..'‮' ||
        c in '⁦'..'⁩'

    /** The document's name as its app gives it, or null. */
    fun displayName(context: Context, uri: Uri): String? =
      try {
        context.contentResolver
          .query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)
          ?.use { if (it.moveToFirst() && !it.isNull(0)) it.getString(0) else null }
      } catch (_: Exception) {
        null
      }

    /** The document's size as its app gives it, or -1. */
    private fun sizeOf(context: Context, uri: Uri): Long =
      try {
        context.contentResolver
          .query(uri, arrayOf(OpenableColumns.SIZE), null, null, null)
          ?.use { if (it.moveToFirst() && !it.isNull(0)) it.getLong(0) else -1L } ?: -1L
      } catch (_: Exception) {
        -1L
      }

    /**
     * Copies a document into cache/<folder>/<random>/<clean name>, at most `limit` bytes:
     * the answer for the core, with the copy's path or a problem's word.
     */
    fun copyIn(
      context: Context,
      uri: Uri,
      limit: Long,
      folder: String = PICKED,
      onProgress: ((copied: Long, total: Long) -> Unit)? = null,
    ): JSObject {
      val size = sizeOf(context, uri)
      if (limit > 0 && size > limit) return JSObject().put("problem", "too_large")
      val cache = context.cacheDir
      if (size >= 0 && cache.usableSpace < size + SPARE) {
        return JSObject().put("problem", "no_space")
      }
      val dir = File(File(cache, folder), UUID.randomUUID().toString())
      if (!dir.mkdirs()) return JSObject().put("problem", "no_space")
      val target = File(dir, cleanName(displayName(context, uri) ?: "file"))
      try {
        // Inside the try: a progress callback that stops the copy also removes the folder.
        onProgress?.invoke(0L, size)
        val input = context.contentResolver.openInputStream(uri) ?: throw IOException()
        input.use {
          copyBounded(
            it,
            target,
            if (limit > 0) limit else Long.MAX_VALUE,
            size,
            onProgress,
            room = cache,
          )
        }
      } catch (_: NoRoom) {
        dir.deleteRecursively()
        return JSObject().put("problem", "no_space")
      } catch (_: TooLarge) {
        dir.deleteRecursively()
        return JSObject().put("problem", "too_large")
      } catch (e: IOException) {
        dir.deleteRecursively()
        return JSObject().put("problem", if (full(e)) "no_space" else "unreadable")
      } catch (_: SecurityException) {
        dir.deleteRecursively()
        return JSObject().put("problem", "unreadable")
      }
      return JSObject().put("path", target.absolutePath).put("name", target.name)
    }

    internal class TooLarge : IOException()

    internal class NoRoom : IOException()

    private const val PROGRESS_STEP = 256L * 1024
    // How often a copy into `room` looks at the free space again.
    private const val ROOM_STEP = 16L * 1024 * 1024

    /**
     * Copies at most `limit` bytes, refusing more; how many it copied. With `room`, it also
     * stops once that folder's disk has less than SPARE left, since a document's app may give
     * no size, or a wrong one, before the copy.
     */
    internal fun copyBounded(
      input: InputStream,
      target: File,
      limit: Long,
      totalHint: Long = -1L,
      onProgress: ((copied: Long, total: Long) -> Unit)? = null,
      room: File? = null,
    ): Long {
      target.outputStream().use { out ->
        val buffer = ByteArray(BUFFER)
        var total = 0L
        var reported = 0L
        var checked = 0L
        while (true) {
          val read = input.read(buffer)
          if (read < 0) break
          total += read
          if (total > limit) throw TooLarge()
          if (room != null && total - checked >= ROOM_STEP) {
            checked = total
            if (room.usableSpace < SPARE) throw NoRoom()
          }
          out.write(buffer, 0, read)
          if (onProgress != null && total - reported >= PROGRESS_STEP) {
            reported = total
            onProgress(total, totalHint)
          }
        }
        if (onProgress != null && total != reported) onProgress(total, totalHint)
        return total
      }
    }

    /** Whether the phone ran out of room. */
    private fun full(e: IOException) =
      (e.message ?: "").contains("ENOSPC") || (e.cause?.message ?: "").contains("ENOSPC")

    /** A path the core names, only when it is a file of cache/<folder>/<random>/. */
    fun ownFile(context: Context, path: String, folder: String): File? {
      val root = File(context.cacheDir, folder).canonicalFile
      val file = File(path).canonicalFile
      val parent = file.parentFile ?: return null
      return if (parent.parentFile == root && file.isFile) file else null
    }

    private val lock = Any()
    // The last file opened from another app and not yet taken: its path, or a problem.
    private var opened: Pair<String?, String?>? = null

    /** OpenActivity's copy (or its problem) for the page to take. */
    fun noteOpened(path: String?, problem: String?) {
      val copy = path?.takeIf { it.isNotEmpty() }
      synchronized(lock) {
        // An older copy nobody took goes: only the newest open counts.
        opened?.first?.let { File(it).parentFile?.deleteRecursively() }
        val word = problem?.takeIf { it.isNotEmpty() } ?: "unreadable"
        opened = Pair(copy, if (copy == null) word else null)
      }
    }

    private fun takeOpened(): Pair<String?, String?> =
      synchronized(lock) {
        val taken = opened ?: Pair(null, null)
        opened = null
        taken
      }

    /** Shared copies older than an hour go. */
    fun sweepShared(context: Context) {
      val root = File(context.cacheDir, SHARE)
      val old = System.currentTimeMillis() - SHARED_FOR_MS
      root.listFiles()?.forEach { if (it.lastModified() < old) it.deleteRecursively() }
    }

    /** A file of the app's own storage, never a link out of it. */
    fun appFile(context: Context, path: String): File? {
      val root = File(context.applicationInfo.dataDir).canonicalFile
      val file = File(path).canonicalFile
      return if (file.isFile && file.path.startsWith(root.path + File.separator)) file else null
    }

    private fun deleteDocument(context: Context, uri: Uri) {
      try {
        DocumentsContract.deleteDocument(context.contentResolver, uri)
      } catch (_: Exception) {
        // The document's app does not delete; an empty file stays where the player chose.
      }
    }
  }
}
