package to.fenek.launcher.files

import android.content.Context
import android.database.Cursor
import android.database.MatrixCursor
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.DocumentsContract
import android.provider.DocumentsContract.Document
import android.provider.DocumentsContract.Root
import android.provider.DocumentsProvider
import android.webkit.MimeTypeMap
import java.io.File
import java.io.FileNotFoundException
import org.json.JSONObject
import to.fenek.launcher.R

/**
 * Storage Access Framework (SAF) DocumentsProvider exposing only each installation's
 * `game/` folder and each local world's `server/world/` save folder to Android's system
 * Files app and third-party SAF file managers (ZArchiver, MT Manager, Total Commander).
 *
 * Protected in AndroidManifest.xml by `android.permission.MANAGE_DOCUMENTS`.
 * Internal launcher account, settings, cache, and metadata files are never reachable,
 * and symlinks are never traversed. Nothing here is logged.
 */
class LauncherDocumentsProvider : DocumentsProvider() {
  override fun onCreate(): Boolean = true

  override fun queryRoots(projection: Array<out String>?): Cursor {
    val ctx = context ?: return MatrixCursor(projection ?: DEFAULT_ROOT_PROJECTION)
    val result = MatrixCursor(projection ?: DEFAULT_ROOT_PROJECTION)
    val label = ctx.applicationInfo.loadLabel(ctx.packageManager).toString().ifBlank { "Fenek Launcher" }
    val rootDir = dataRoot(ctx)
    result.newRow().apply {
      add(Root.COLUMN_ROOT_ID, ROOT_ID)
      add(Root.COLUMN_DOCUMENT_ID, ROOT_DOC_ID)
      add(Root.COLUMN_TITLE, label)
      add(
        Root.COLUMN_FLAGS,
        Root.FLAG_LOCAL_ONLY or Root.FLAG_SUPPORTS_CREATE or Root.FLAG_SUPPORTS_IS_CHILD,
      )
      add(Root.COLUMN_ICON, R.mipmap.ic_launcher)
      add(Root.COLUMN_AVAILABLE_BYTES, rootDir.usableSpace)
    }
    return result
  }

  override fun queryDocument(documentId: String, projection: Array<out String>?): Cursor {
    val ctx = context ?: throw FileNotFoundException()
    val result = MatrixCursor(projection ?: DEFAULT_DOCUMENT_PROJECTION)
    if (documentId == ROOT_DOC_ID) {
      val label = ctx.applicationInfo.loadLabel(ctx.packageManager).toString().ifBlank { "Fenek Launcher" }
      result.newRow().apply {
        add(Document.COLUMN_DOCUMENT_ID, ROOT_DOC_ID)
        add(Document.COLUMN_DISPLAY_NAME, label)
        add(Document.COLUMN_MIME_TYPE, Document.MIME_TYPE_DIR)
        add(Document.COLUMN_FLAGS, 0)
        add(Document.COLUMN_LAST_MODIFIED, dataRoot(ctx).lastModified())
        add(Document.COLUMN_SIZE, null)
      }
      return result
    }
    val entry = resolveDocument(ctx, documentId) ?: throw FileNotFoundException()
    includeEntry(result, entry)
    return result
  }

  override fun queryChildDocuments(
    parentDocumentId: String,
    projection: Array<out String>?,
    sortOrder: String?,
  ): Cursor {
    val ctx = context ?: throw FileNotFoundException()
    val result = MatrixCursor(projection ?: DEFAULT_DOCUMENT_PROJECTION)
    if (parentDocumentId == ROOT_DOC_ID) {
      for (entry in listVirtualEntries(ctx)) {
        includeEntry(result, entry)
      }
      return result
    }
    val parent = resolveDocument(ctx, parentDocumentId) ?: throw FileNotFoundException()
    if (!parent.file.isDirectory) return result
    val parentCanon = parent.file.canonicalFile
    val children = parent.file.listFiles() ?: return result
    children
      .sortedWith(compareBy<File>({ !it.isDirectory }, { it.name.lowercase() }))
      .forEach { child ->
        if (!isSafeChild(parentCanon, child)) return@forEach
        val childDocId = "${parent.docId}/${child.name}"
        includeEntry(
          result,
          Resolved(
            docId = childDocId,
            file = child,
            displayName = child.name,
            virtualRoot = false,
          ),
        )
      }
    return result
  }

  override fun isChildDocument(parentDocumentId: String, documentId: String): Boolean {
    val ctx = context ?: return false
    if (parentDocumentId == documentId) return resolveOrRoot(ctx, documentId)
    if (parentDocumentId == ROOT_DOC_ID) {
      return resolveDocument(ctx, documentId) != null
    }
    if (!documentId.startsWith("$parentDocumentId/")) return false
    return resolveDocument(ctx, parentDocumentId) != null && resolveDocument(ctx, documentId) != null
  }

  override fun findDocumentPath(
    parentDocumentId: String?,
    childDocumentId: String,
  ): DocumentsContract.Path {
    val ctx = context ?: throw FileNotFoundException()
    if (!resolveOrRoot(ctx, childDocumentId)) throw FileNotFoundException()
    val fullPath = mutableListOf(ROOT_DOC_ID)
    if (childDocumentId != ROOT_DOC_ID) {
      val parts = childDocumentId.split('/')
      if (parts.size < 2) throw FileNotFoundException()
      var current = "${parts[0]}/${parts[1]}"
      fullPath.add(current)
      for (i in 2 until parts.size) {
        current = "$current/${parts[i]}"
        fullPath.add(current)
      }
    }
    if (parentDocumentId == null) {
      return DocumentsContract.Path(ROOT_ID, fullPath)
    }
    val idx = fullPath.indexOf(parentDocumentId)
    if (idx < 0) throw FileNotFoundException()
    return DocumentsContract.Path(null, fullPath.subList(idx, fullPath.size))
  }

  override fun openDocument(
    documentId: String,
    mode: String,
    signal: CancellationSignal?,
  ): ParcelFileDescriptor {
    val ctx = context ?: throw FileNotFoundException()
    val entry = resolveDocument(ctx, documentId) ?: throw FileNotFoundException()
    if (entry.virtualRoot || entry.file.isDirectory) throw FileNotFoundException()
    val parsedMode = ParcelFileDescriptor.parseMode(mode)
    return ParcelFileDescriptor.open(entry.file, parsedMode)
  }

  override fun createDocument(
    parentDocumentId: String,
    mimeType: String,
    displayName: String,
  ): String {
    val ctx = context ?: throw FileNotFoundException()
    if (parentDocumentId == ROOT_DOC_ID) throw FileNotFoundException()
    val parent = resolveDocument(ctx, parentDocumentId) ?: throw FileNotFoundException()
    if (!parent.file.isDirectory) throw FileNotFoundException()
    val parentCanon = parent.file.canonicalFile
    val clean = FilesPlugin.cleanName(displayName)
    val target = uniqueChild(parentCanon, clean) ?: throw FileNotFoundException()
    val created =
      if (mimeType == Document.MIME_TYPE_DIR) {
        target.mkdir()
      } else {
        target.createNewFile()
      }
    if (!created || !isSafeChild(parentCanon, target)) throw FileNotFoundException()
    notifyParentChanged(ctx, parentDocumentId)
    return "${parent.docId}/${target.name}"
  }

  override fun deleteDocument(documentId: String) {
    val ctx = context ?: throw FileNotFoundException()
    val entry = resolveDocument(ctx, documentId) ?: throw FileNotFoundException()
    if (entry.virtualRoot) throw FileNotFoundException()
    if (!deleteWithoutFollowingLinks(entry.file)) throw FileNotFoundException()
    val parentId = documentId.substringBeforeLast('/', ROOT_DOC_ID)
    notifyParentChanged(ctx, parentId)
  }

  override fun removeDocument(documentId: String, parentDocumentId: String) {
    deleteDocument(documentId)
  }

  override fun renameDocument(documentId: String, displayName: String): String {
    val ctx = context ?: throw FileNotFoundException()
    val entry = resolveDocument(ctx, documentId) ?: throw FileNotFoundException()
    if (entry.virtualRoot) throw FileNotFoundException()
    val parent = entry.file.parentFile ?: throw FileNotFoundException()
    val parentCanon = parent.canonicalFile
    val clean = FilesPlugin.cleanName(displayName)
    val target = File(parentCanon, clean)
    if (target.exists() || !entry.file.renameTo(target) || !isSafeChild(parentCanon, target)) {
      throw FileNotFoundException()
    }
    val parentId = documentId.substringBeforeLast('/', ROOT_DOC_ID)
    notifyParentChanged(ctx, parentId)
    return "$parentId/${target.name}"
  }

  private fun includeEntry(cursor: MatrixCursor, entry: Resolved) {
    val file = entry.file
    val isDir = file.isDirectory
    val mime = if (isDir) Document.MIME_TYPE_DIR else mimeTypeOf(file.name)
    var flags = 0
    if (isDir) {
      flags = flags or Document.FLAG_DIR_SUPPORTS_CREATE
      if (!entry.virtualRoot) {
        flags = flags or Document.FLAG_SUPPORTS_DELETE or Document.FLAG_SUPPORTS_RENAME
      }
    } else {
      flags =
        flags or Document.FLAG_SUPPORTS_WRITE or Document.FLAG_SUPPORTS_DELETE or
          Document.FLAG_SUPPORTS_RENAME
    }
    cursor.newRow().apply {
      add(Document.COLUMN_DOCUMENT_ID, entry.docId)
      add(Document.COLUMN_DISPLAY_NAME, entry.displayName)
      add(Document.COLUMN_MIME_TYPE, mime)
      add(Document.COLUMN_FLAGS, flags)
      add(Document.COLUMN_LAST_MODIFIED, file.lastModified())
      add(Document.COLUMN_SIZE, if (isDir) null else file.length())
    }
  }

  private fun notifyParentChanged(ctx: Context, parentDocumentId: String) {
    val uri = DocumentsContract.buildChildDocumentsUri(authority(ctx), parentDocumentId)
    ctx.contentResolver.notifyChange(uri, null)
  }

  private data class Resolved(
    val docId: String,
    val file: File,
    val displayName: String,
    val virtualRoot: Boolean,
  )

  companion object {
    private const val ROOT_ID = "fenek-games"
    const val ROOT_DOC_ID = "root"
    private const val PREFIX_INSTANCE = "i"
    private const val PREFIX_WORLD = "w"
    private const val MAX_META_BYTES = 64 * 1024
    private const val MAX_COLLISIONS = 1000

    private val UUID_RE =
      Regex("^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$")

    private val DEFAULT_ROOT_PROJECTION =
      arrayOf(
        Root.COLUMN_ROOT_ID,
        Root.COLUMN_DOCUMENT_ID,
        Root.COLUMN_TITLE,
        Root.COLUMN_FLAGS,
        Root.COLUMN_ICON,
        Root.COLUMN_AVAILABLE_BYTES,
      )

    private val DEFAULT_DOCUMENT_PROJECTION =
      arrayOf(
        Document.COLUMN_DOCUMENT_ID,
        Document.COLUMN_MIME_TYPE,
        Document.COLUMN_DISPLAY_NAME,
        Document.COLUMN_LAST_MODIFIED,
        Document.COLUMN_FLAGS,
        Document.COLUMN_SIZE,
      )

    fun authority(context: Context): String = "${context.packageName}.documents"

    /**
     * Converts an absolute path inside `<dataRoot>/instances/<uuid>/game` or
     * `<dataRoot>/worlds/<uuid>/server/world` into its SAF `documentId`, or `null` if
     * the path is outside exposed game folders or traverses a symlink.
     */
    fun documentIdForPath(context: Context, path: String): String? {
      if (path.isEmpty()) return null
      val root = dataRoot(context)
      val candidate =
        try {
          File(path).canonicalFile
        } catch (_: Exception) {
          return null
        }
      if (!candidate.exists()) return null

      matchBase(File(root, "instances"), "game", PREFIX_INSTANCE, candidate)?.let { return it }
      matchBase(File(root, "worlds"), "server/world", PREFIX_WORLD, candidate)?.let { return it }
      return null
    }

    private fun matchBase(
      container: File,
      subpath: String,
      prefix: String,
      targetCanon: File,
    ): String? {
      if (!container.isDirectory) return null
      val containerCanon =
        try {
          container.canonicalFile
        } catch (_: Exception) {
          return null
        }
      val prefixPath = containerCanon.path + File.separator
      if (!targetCanon.path.startsWith(prefixPath)) return null
      val rest = targetCanon.path.substring(prefixPath.length)
      val uuid = rest.substringBefore(File.separatorChar)
      if (!UUID_RE.matches(uuid)) return null
      val base = safeSubdir(File(containerCanon, uuid), subpath) ?: return null
      val baseCanon = base.canonicalFile
      if (targetCanon == baseCanon) return "$prefix/$uuid"
      val basePrefix = baseCanon.path + File.separator
      if (!targetCanon.path.startsWith(basePrefix)) return null
      val relParts = targetCanon.path.substring(basePrefix.length).split(File.separatorChar)
      var cur = baseCanon
      for (seg in relParts) {
        if (!isSafeSegment(seg)) return null
        val next = File(cur, seg)
        if (!isSafeChild(cur, next)) return null
        cur = next.canonicalFile
      }
      return "$prefix/$uuid/${relParts.joinToString("/")}"
    }

    private fun dataRoot(context: Context): File =
      File(context.applicationInfo.dataDir).canonicalFile

    private fun resolveOrRoot(context: Context, documentId: String): Boolean =
      documentId == ROOT_DOC_ID || resolveDocument(context, documentId) != null

    private fun resolveDocument(context: Context, documentId: String): Resolved? {
      val parts = documentId.split('/')
      if (parts.size < 2) return null
      val kind = parts[0]
      val uuid = parts[1]
      if (!UUID_RE.matches(uuid)) return null
      val root = dataRoot(context)
      val (base, displayName) =
        when (kind) {
          PREFIX_INSTANCE -> {
            val instDir = File(File(root, "instances"), uuid)
            if (!isSafeChild(File(root, "instances").canonicalFile, instDir)) return null
            val game = safeSubdir(instDir.canonicalFile, "game") ?: return null
            val name = readJsonField(File(instDir, "instance.json"), "displayName") ?: uuid
            Pair(game, name)
          }
          PREFIX_WORLD -> {
            val worldDir = File(File(root, "worlds"), uuid)
            if (!isSafeChild(File(root, "worlds").canonicalFile, worldDir)) return null
            val save = safeSubdir(worldDir.canonicalFile, "server/world") ?: return null
            val name = readJsonField(File(worldDir, "world.json"), "name") ?: uuid
            Pair(save, name)
          }
          else -> return null
        }

      if (parts.size == 2) {
        return Resolved(
          docId = "$kind/$uuid",
          file = base,
          displayName = displayName,
          virtualRoot = true,
        )
      }
      var cur = base.canonicalFile
      for (i in 2 until parts.size) {
        val seg = parts[i]
        if (!isSafeSegment(seg)) return null
        val next = File(cur, seg)
        if (!next.exists() || !isSafeChild(cur, next)) return null
        cur = next.canonicalFile
      }
      return Resolved(
        docId = documentId,
        file = cur,
        displayName = cur.name,
        virtualRoot = false,
      )
    }

    private fun listVirtualEntries(context: Context): List<Resolved> {
      val root = dataRoot(context)
      val entries = mutableListOf<Resolved>()
      val seenNames = HashMap<String, Int>()

      fun uniqueName(baseName: String): String {
        val clean = baseName.trim().ifEmpty { "Minecraft" }
        val count = seenNames.getOrDefault(clean.lowercase(), 0) + 1
        seenNames[clean.lowercase()] = count
        return if (count == 1) clean else "$clean ($count)"
      }

      val instancesDir = File(root, "instances")
      if (instancesDir.isDirectory) {
        val instancesCanon = instancesDir.canonicalFile
        val raw = mutableListOf<Triple<String, File, String>>()
        instancesDir.listFiles()?.forEach { dir ->
          if (!UUID_RE.matches(dir.name) || !dir.isDirectory) return@forEach
          if (!isSafeChild(instancesCanon, dir)) return@forEach
          val game = safeSubdir(dir.canonicalFile, "game") ?: return@forEach
          val name = readJsonField(File(dir, "instance.json"), "displayName") ?: dir.name
          raw.add(Triple(dir.name, game, name))
        }
        raw.sortBy { it.third.lowercase() }
        for ((uuid, game, name) in raw) {
          entries.add(
            Resolved(
              docId = "$PREFIX_INSTANCE/$uuid",
              file = game,
              displayName = uniqueName(name),
              virtualRoot = true,
            ),
          )
        }
      }

      val worldsDir = File(root, "worlds")
      if (worldsDir.isDirectory) {
        val worldsCanon = worldsDir.canonicalFile
        val raw = mutableListOf<Triple<String, File, String>>()
        worldsDir.listFiles()?.forEach { dir ->
          if (!UUID_RE.matches(dir.name) || !dir.isDirectory) return@forEach
          if (!isSafeChild(worldsCanon, dir)) return@forEach
          val save = safeSubdir(dir.canonicalFile, "server/world") ?: return@forEach
          val name = readJsonField(File(dir, "world.json"), "name") ?: dir.name
          raw.add(Triple(dir.name, save, name))
        }
        raw.sortBy { it.third.lowercase() }
        for ((uuid, save, name) in raw) {
          entries.add(
            Resolved(
              docId = "$PREFIX_WORLD/$uuid",
              file = save,
              displayName = uniqueName(name),
              virtualRoot = true,
            ),
          )
        }
      }

      return entries
    }

    private fun safeSubdir(parentCanon: File, subpath: String): File? {
      var cur = parentCanon
      for (seg in subpath.split('/')) {
        if (!isSafeSegment(seg)) return null
        val next = File(cur, seg)
        if (!next.isDirectory || !isSafeChild(cur, next)) return null
        cur = next.canonicalFile
      }
      return cur
    }

    private fun isSafeSegment(seg: String): Boolean =
      seg.isNotEmpty() && seg != "." && seg != ".." && !seg.contains('/') &&
        !seg.contains('\\') && !seg.contains('\u0000')

    /** Verifies `child` is a direct non-symlink child of canonical `parentCanon`. */
    private fun isSafeChild(parentCanon: File, child: File): Boolean =
      try {
        val expected = File(parentCanon, child.name)
        child.canonicalFile == expected &&
          child.canonicalFile.path.startsWith(parentCanon.path + File.separator)
      } catch (_: Exception) {
        false
      }

    private fun readJsonField(file: File, field: String): String? {
      if (!file.isFile || file.length() > MAX_META_BYTES) return null
      return try {
        val obj = JSONObject(file.readText(Charsets.UTF_8))
        obj.optString(field, "").trim().takeIf { it.isNotEmpty() }
      } catch (_: Exception) {
        null
      }
    }

    private fun uniqueChild(parentCanon: File, name: String): File? {
      val direct = File(parentCanon, name)
      if (!direct.exists()) return direct
      val dot = name.lastIndexOf('.')
      val hasExt = dot > 0 && name.length - dot - 1 in 1..16
      val stem = if (hasExt) name.substring(0, dot) else name
      val ext = if (hasExt) name.substring(dot) else ""
      for (i in 1..MAX_COLLISIONS) {
        val candidate = File(parentCanon, "$stem ($i)$ext")
        if (!candidate.exists()) return candidate
      }
      return null
    }

    private fun deleteWithoutFollowingLinks(target: File): Boolean {
      val parentCanon = target.parentFile?.canonicalFile ?: return false
      if (!isSafeChild(parentCanon, target)) return false
      if (target.isDirectory) {
        val targetCanon = target.canonicalFile
        target.listFiles()?.forEach { child ->
          if (isSafeChild(targetCanon, child)) {
            if (!deleteWithoutFollowingLinks(child)) return false
          } else {
            // Remove symlink itself without recursing into its target.
            if (!child.delete()) return false
          }
        }
      }
      return target.delete()
    }

    private fun mimeTypeOf(name: String): String {
      val ext = name.substringAfterLast('.', "").lowercase()
      if (ext.isEmpty()) return "application/octet-stream"
      return when (ext) {
        "jar" -> "application/java-archive"
        "json", "mcmeta" -> "application/json"
        "toml", "properties", "cfg", "txt", "log", "yml", "yaml" -> "text/plain"
        "zip", "mrpack" -> "application/zip"
        "png" -> "image/png"
        "jpg", "jpeg" -> "image/jpeg"
        "gz" -> "application/gzip"
        else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
      }
    }
  }
}
