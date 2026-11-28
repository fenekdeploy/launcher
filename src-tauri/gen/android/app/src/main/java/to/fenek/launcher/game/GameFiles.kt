package to.fenek.launcher.game

import android.content.Context
import java.io.File
import java.io.FileOutputStream
import java.io.RandomAccessFile
import java.security.MessageDigest

// The game's Java runtime and LWJGL's jars, as the APK carries them in assets/game
// (stage 3c). The runtime needs its own folder tree (lib/modules beside
// lib/server/libjvm.so), so it is copied once out of the APK into the app's own folder,
// checked against the list the build wrote (assets/game/files.txt: SHA-256, size, path)
// and made read-only. Each start checks every file again (a fraction of a second, and it
// also finds a damaged one); anything that does not match is copied anew.
object GameFiles {
  private const val ASSETS = "game"
  private const val LIST = "$ASSETS/files.txt"
  private const val READY = ".ready"
  private const val LOCK = "game.lock"
  // Paths in the list: plain relative names, no "..", no hidden files.
  private val PATH = Regex("^[A-Za-z0-9_+-][A-Za-z0-9._+-]*(/[A-Za-z0-9_+-][A-Za-z0-9._+-]*)*$")
  private const val MAX_FILES = 4096
  private const val MAX_SIZE = 512L * 1024 * 1024

  class Entry(val sha256: String, val size: Long, val path: String)

  // The folder with the runtime (jre/) and the jars (lwjgl/, check/), or null when this
  // APK carries no game files (a build without the engine).
  fun prepare(context: Context): File? {
    val listBytes =
      try {
        context.assets.open(LIST).use { it.readBytes() }
      } catch (e: java.io.IOException) {
        return null
      }
    val entries = parse(String(listBytes, Charsets.UTF_8))
    val stamp = hex(MessageDigest.getInstance("SHA-256").digest(listBytes)).substring(0, 16)
    val root = File(context.noBackupFilesDir, "game")
    // The game (:game) and the tools (:tool) prepare the same folder, each in a process of
    // its own: a lock on a file beside it lets one check or copy at a time, so neither
    // deletes the copy the other is making. The lock file stays outside the folder that
    // is cleared.
    synchronized(this) {
      RandomAccessFile(File(context.noBackupFilesDir, LOCK), "rw").use { file ->
        file.channel.lock().use { return prepareLocked(context, entries, stamp, root) }
      }
    }
  }

  private fun prepareLocked(context: Context, entries: List<Entry>, stamp: String, root: File): File {
    val folder = File(root, stamp)
    if (File(folder, READY).isFile && entries.all { matches(folder, it) }) {
      return folder
    }
    // Older copies, from earlier versions of the app, and a half-made one go.
    root.listFiles()?.forEach { it.makeWritableTree(); it.deleteRecursively() }
    folder.mkdirs()
    for (entry in entries) copy(context, folder, entry)
    folder.walkBottomUp().forEach { file ->
      if (file.isFile) file.setWritable(false, false)
    }
    File(folder, READY).writeText(stamp)
    return folder
  }

  private fun parse(text: String): List<Entry> {
    val entries = ArrayList<Entry>()
    for (line in text.lineSequence()) {
      if (line.isEmpty()) continue
      val parts = line.split(' ', limit = 3)
      check(parts.size == 3 && parts[0].matches(Regex("^[0-9a-f]{64}$"))) { "bad game file list" }
      val size = parts[1].toLongOrNull()
      check(size != null && size in 0..MAX_SIZE && PATH.matches(parts[2])) { "bad game file list" }
      entries.add(Entry(parts[0], size, parts[2]))
    }
    check(entries.size in 1..MAX_FILES) { "bad game file list" }
    return entries
  }

  private fun copy(context: Context, folder: File, entry: Entry) {
    val target = File(folder, entry.path)
    check(target.canonicalPath.startsWith(folder.canonicalPath + File.separator)) { "bad game file path" }
    target.parentFile?.mkdirs()
    val digest = MessageDigest.getInstance("SHA-256")
    var size = 0L
    context.assets.open("$ASSETS/${entry.path}").use { input ->
      FileOutputStream(target).use { output ->
        val buffer = ByteArray(1 shl 16)
        while (true) {
          val read = input.read(buffer)
          if (read < 0) break
          size += read
          check(size <= entry.size) { "a game file is larger than listed" }
          digest.update(buffer, 0, read)
          output.write(buffer, 0, read)
        }
      }
    }
    check(size == entry.size && hex(digest.digest()) == entry.sha256) { "a game file does not match its list" }
  }

  private fun matches(folder: File, entry: Entry): Boolean {
    val file = File(folder, entry.path)
    if (!file.isFile || file.length() != entry.size) return false
    val digest = MessageDigest.getInstance("SHA-256")
    file.inputStream().use { input ->
      val buffer = ByteArray(1 shl 16)
      while (true) {
        val read = input.read(buffer)
        if (read < 0) break
        digest.update(buffer, 0, read)
      }
    }
    return hex(digest.digest()) == entry.sha256
  }

  private fun File.makeWritableTree() {
    walkTopDown().forEach { it.setWritable(true, true) }
  }

  private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
