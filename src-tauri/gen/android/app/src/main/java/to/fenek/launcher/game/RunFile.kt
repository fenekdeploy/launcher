package to.fenek.launcher.game

import java.io.File
import java.io.IOException
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicLong

// The small files the game screen leaves in the run's folder for the launcher (game.exit,
// game.out, pace), each written through a file of its own beside it and moved in place,
// so the launcher never reads half a file. Writes in a process go one at a time and every
// write has its own part file: two writers of one file (a stop and a failure, two pace
// changes) never write into one part file, and the later write is the one that stays.
object RunFile {
  private val serial = AtomicLong()
  private val writer =
    Executors.newSingleThreadExecutor { task -> Thread(task, "run-file").apply { isDaemon = true } }

  // Written now, on the caller's thread; false when the folder cannot be written.
  @Synchronized
  fun now(file: File, text: String): Boolean {
    val part = File(file.path + ".part-" + serial.incrementAndGet())
    return try {
      part.writeText(text)
      part.renameTo(file) || run {
        part.delete()
        false
      }
    } catch (e: IOException) {
      part.delete()
      false
    }
  }

  // Written soon, on the one writer thread, in the order asked.
  fun later(file: File, text: String, failed: () -> Unit) {
    writer.execute { if (!now(file, text)) failed() }
  }
}
