package to.fenek.launcher.game

import android.content.Context
import android.os.SystemClock
import android.util.Log
import java.io.File
import java.io.RandomAccessFile
import java.security.MessageDigest
import java.util.zip.ZipFile
import org.json.JSONArray
import org.json.JSONObject
import to.fenek.launcher.BuildConfig

/**
 * Java's class cache for the game (class data sharing):
 * a weak phone spends much of a game's start reading, checking and laying out the same
 * classes every time. The first game of an installation on a Java and classpath writes
 * the list of classes it loaded; once it has ended, the `:tool` process (ToolService)
 * turns the list into an archive with the game's own Java, on a background priority; every later game maps that archive instead of loading the classes again.
 *
 * Java checks an archive against its own build and every jar's size and time before it
 * maps it, and runs without one it does not take. The folder of an archive is named by
 * the Java, the classpath and its jars' sizes and times, so a new Java or a changed jar
 * makes a new one; the oldest go past [KEEP].
 */
object GameCds {
  private const val TAG = "game"
  // Launchers up to 1.3.0 kept theirs in [OLD_DIR]; those end the game on Java 17
  // ([versioned]), so they go, and the compat agent turns them off there
  // (`OldClassCache.java`), which knows that folder alone.
  private const val DIR = "class-cache"
  private const val OLD_DIR = "cds"
  private const val PENDING = "pending"
  private const val DUMPING = "dumping"
  private const val GAME_STARTS = "game-starts"
  // How long after a game's start a dump stays away: until its process shows, which
  // takes a few seconds; after that the dump sees the process itself.
  private const val GAME_STARTS_MS = 20_000L
  private const val ARCHIVE = "app.jsa"
  private const val LIST = "classes.lst"
  private const val CLASSES = "classes-only.lst"
  private const val JOB = "dump.json"
  private const val TRIES = "tries"
  private const val KEEP = 3
  // The archive a game was started with and how many starts in a row did not draw.
  private const val UNDRAWN = "undrawn"
  private const val MAX_UNDRAWN = 2
  private const val MAX_TRIES = 3
  // A list of fewer classes is of a game that ended before its title screen.
  private const val MIN_LIST_BYTES = 128 * 1024L
  private const val MAX_LIST_BYTES = 16 * 1024 * 1024L
  private const val MAX_JOB_BYTES = 256 * 1024L
  // What Java writes first in a finished static archive (CDS_ARCHIVE_MAGIC); the dump
  // writes it last, so an archive whose dump was ended has none.
  private const val MAGIC = 0xf00baba2.toInt()
  private const val VERSIONS = "META-INF/versions/"

  private fun root(context: Context) = File(context.noBackupFilesDir, DIR)

  /**
   * The options that map the archive of this Java and classpath, or record the list of
   * classes for one. None for Java 8 (no archives of the game's classes), a module layer
   * (a loader's own class loaders), or a Test Lab try that measures a start without
   * caches ([cold]).
   */
  fun options(context: Context, javaHome: File, java: Int, classpath: String, modular: Boolean, cold: Boolean): List<String> {
    if (java < 17 || modular || cold) return listOf()
    return try {
      File(context.noBackupFilesDir, OLD_DIR).deleteRecursively()
      val root = root(context).apply { mkdirs() }
      val dir = File(root, key(javaHome, classpath)).apply { mkdirs() }
      dir.setLastModified(System.currentTimeMillis())
      prune(root)
      val archive = File(dir, ARCHIVE)
      val part = File(dir, "$ARCHIVE.part")
      if (part.isFile) {
        if (finished(part) && part.renameTo(archive)) File(dir, TRIES).delete() else part.delete()
      }
      if (archive.isFile && finished(archive) && undrawn(root, dir.name) >= MAX_UNDRAWN) {
        // The game did not get to its first frame with it, again: better without.
        Log.w(TAG, "class cache: off, $MAX_UNDRAWN starts with it did not draw")
        archive.delete()
        File(root, UNDRAWN).delete()
        File(dir, TRIES).writeText("$MAX_TRIES\n")
        return listOf()
      }
      if (archive.isFile && finished(archive)) {
        File(root, UNDRAWN).writeText("${dir.name} ${undrawn(root, dir.name) + 1}\n")
        Log.i(TAG, "class cache: archive of ${archive.length() / (1024 * 1024)} MB used")
        return listOf("-XX:SharedArchiveFile=${archive.path}", "-Xshare:auto")
      }
      archive.delete()
      if (tries(dir) >= MAX_TRIES) {
        Log.i(TAG, "class cache: off after $MAX_TRIES dumps that did not finish")
        return listOf()
      }
      val list = File(dir, LIST)
      if (list.isFile && list.length() >= MIN_LIST_BYTES) {
        // Recorded already: the dump waits for the end of a game.
        File(root, PENDING).writeText(dir.name)
        Log.i(TAG, "class cache: waits for its dump")
        return listOf()
      }
      list.delete()
      val job = JSONObject()
        .put("javaHome", javaHome.path)
        .put("classpath", JSONArray(classpath.split(':')))
      File(dir, JOB).writeText(job.toString())
      File(root, PENDING).writeText(dir.name)
      Log.i(TAG, "class cache: records this game's classes")
      listOf("-XX:DumpLoadedClassList=${list.path}")
    } catch (e: Exception) {
      Log.w(TAG, "class cache: not used, ${e.javaClass.simpleName}")
      listOf()
    }
  }

  /** The game drew its first frame: the archive it was started with is good. */
  fun drawn(context: Context) {
    File(root(context), UNDRAWN).delete()
  }

  private fun undrawn(root: File, name: String): Int {
    val file = File(root, UNDRAWN).takeIf { it.isFile && it.length() < 100 } ?: return 0
    val words = file.readText().trim().split(' ')
    return if (words.size == 2 && words[0] == name) words[1].toIntOrNull() ?: 0 else 0
  }

  /**
   * The classes a jar of the classpath keeps under `META-INF/versions/` (log4j has some).
   * With an agent, and every game has the launcher's, Java reads an archived class again
   * from its jar; Java 17 and 21 look for it among the plain entries only, and crash when
   * it has none there: log4j has such classes, and the one of Java 17's games uses them.
   * So no archive holds one.
   */
  private fun versioned(classpath: List<String>): Set<String> {
    val found = HashSet<String>()
    for (path in classpath) {
      ZipFile(path).use { jar ->
        for (entry in jar.entries()) {
          val name = entry.name
          if (!name.startsWith(VERSIONS) || !name.endsWith(".class")) continue
          found.add(name.removePrefix(VERSIONS).substringAfter('/').removeSuffix(".class"))
        }
      }
    }
    return found
  }

  /** Whether a dump waits for the `:tool` process. */
  fun pending(context: Context): Boolean = File(root(context), PENDING).isFile

  /**
   * The dump the last game left, for the `:tool` process: the Java home, its options and
   * the folder whose `game.out` takes the dump's output; null when there is none or it is
   * not right. Taken once: a dump that does not finish counts as one of [MAX_TRIES].
   */
  fun takeDump(context: Context): Triple<File, List<String>, File>? {
    val root = root(context)
    val pending = File(root, PENDING)
    if (!pending.isFile) return null
    val name = pending.readText().trim()
    pending.delete()
    check(Regex("[0-9a-f]{32}").matches(name)) { "not a cache folder" }
    val dir = File(root, name)
    val list = File(dir, LIST)
    val job = File(dir, JOB)
    if (!list.isFile || list.length() !in MIN_LIST_BYTES..MAX_LIST_BYTES) return null
    check(job.isFile && job.length() <= MAX_JOB_BYTES) { "no dump" }
    val json = JSONObject(job.readText())
    val javaHome = GameLaunch.own(context, json.getString("javaHome"))
    check(File(javaHome, "lib").isDirectory) { "not a Java" }
    val classpath = GameLaunch.strings(json.getJSONArray("classpath")).map { GameLaunch.own(context, it).path }
    check(classpath.isNotEmpty()) { "no classpath" }
    File(dir, TRIES).writeText("${tries(dir) + 1}\n")
    File(dir, "$ARCHIVE.part").delete()
    // The classes only, without the lambdas' lines: Java makes each of those again by
    // running its own Java code, on one core.
    // On a computer they took 60 % of the dump for a third of what the archive saves; on
    // the lab's moto g23 the whole dump took six minutes and on its Galaxy S8 more than
    // eight, too long for many players' time between two games.
    // The lab's debug build keeps them when its `lab-lambdas` file asks, to measure again
    // what they cost and save.
    val lambdas = BuildConfig.DEBUG && File(context.filesDir, "lab-lambdas").isFile
    val left = versioned(classpath)
    val classes = File(dir, CLASSES)
    list.bufferedReader().useLines { lines ->
      classes.bufferedWriter().use { out ->
        for (line in lines) {
          if (line.startsWith("@lambda-") && !lambdas) continue
          if (line.substringBefore(' ') !in left) out.appendLine(line)
        }
      }
    }
    val options = listOf(
      "-Xshare:dump",
      "-XX:SharedClassListFile=${classes.path}",
      "-XX:SharedArchiveFile=${File(dir, "$ARCHIVE.part").path}",
      "-Djava.class.path=${classpath.joinToString(":")}",
      // A class of the list may bring in one of [versioned]: its plain entry then.
      "-Djdk.util.jar.enableMultiRelease=false",
      // The game's own collector on a phone with two cores and more: only then does the
      // archive keep Java's own objects (its module graph, its strings) for the game.
      "-XX:+UseG1GC",
      "-Xmx512m",
      "-XX:-UsePerfData",
      "-XX:+DisableAttachMechanism",
    ) + (
      // The phone lab's builds say how long each step of the dump takes.
      if (BuildConfig.DEBUG) listOf("-Xlog:cds=info:stdout:uptime") else listOf()
    )
    return Triple(javaHome, options, dir)
  }

  /** The `:tool` process that dumps writes its pid here, so a new game can end it. */
  fun dumping(context: Context, pid: Int) = written(File(root(context).apply { mkdirs() }, DUMPING), "$pid\n")

  /**
   * A game starts: written before the launcher reads [dumpPid], as the dump writes its pid
   * before it reads this, so one of the two always sees the other.
   */
  fun gameStarts(context: Context) = written(File(root(context).apply { mkdirs() }, GAME_STARTS), "${SystemClock.elapsedRealtime()}\n")

  /** Whether a game started a moment ago, maybe with its process not there yet. */
  fun gameStartedLately(context: Context): Boolean {
    val at = File(root(context), GAME_STARTS).takeIf { it.isFile }?.readText()?.trim()?.toLongOrNull() ?: return false
    return SystemClock.elapsedRealtime() - at in 0..GAME_STARTS_MS
  }

  private fun written(file: File, text: String) {
    val part = File(file.path + ".part")
    part.writeText(text)
    if (!part.renameTo(file)) throw java.io.IOException("rename")
  }

  /** The `:tool` process's pid while it may still dump; the file goes with it. */
  fun dumpPid(context: Context): Int? {
    val file = File(root(context), DUMPING)
    // The `:tool` process removes the file too when its dump ends: gone between the check
    // and the read is no dump, never a reason to refuse the game's start.
    val pid =
      try {
        file.takeIf { it.isFile }?.readText()?.trim()?.toIntOrNull()
      } catch (e: java.io.IOException) {
        null
      }
    file.delete()
    return pid
  }

  private fun tries(dir: File): Int = File(dir, TRIES).takeIf { it.isFile }?.readText()?.trim()?.toIntOrNull() ?: 0

  private fun finished(file: File): Boolean =
    try {
      RandomAccessFile(file, "r").use { it.length() > 4096 && Integer.reverseBytes(it.readInt()) == MAGIC }
    } catch (e: java.io.IOException) {
      false
    }

  // The Java (its build and its classes' file) and each jar of the classpath, by path,
  // size and time: what Java checks an archive against.
  private fun key(javaHome: File, classpath: String): String {
    val digest = MessageDigest.getInstance("SHA-256")
    fun add(text: String) = digest.update((text + "\n").toByteArray())
    add(javaHome.path)
    for (name in listOf("release", "lib/modules")) {
      val file = File(javaHome, name)
      add("$name ${file.length()} ${file.lastModified()}")
    }
    for (path in classpath.split(':')) {
      val jar = File(path)
      add("$path ${jar.length()} ${jar.lastModified()}")
    }
    return digest.digest().take(16).joinToString("") { "%02x".format(it) }
  }

  private fun prune(root: File) {
    val dirs = root.listFiles().orEmpty().filter { it.isDirectory }.sortedByDescending { it.lastModified() }
    for (old in dirs.drop(KEEP)) old.deleteRecursively()
  }
}
