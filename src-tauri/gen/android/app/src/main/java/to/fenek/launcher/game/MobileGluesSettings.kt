package to.fenek.launcher.game

import android.content.Context
import android.util.Log
import java.io.File

/**
 * MobileGlues' settings file (`config.json` in its folder, MG_DIR_PATH): the values it
 * takes without one, and its cache of translated shaders on. MobileGlues turns every
 * desktop shader of the game into one the phone's OpenGL ES takes, on the CPU, as the
 * title screen and the world load; with the cache a later game reads the translations it
 * kept instead (`glsl_cache.tmp`, at most [CACHE_MB] MB, read whole at the start).
 *
 * A translation depends on MobileGlues and our changes to it, so the cache goes whenever
 * the app is updated: the app's update time is kept beside it.
 */
object MobileGluesSettings {
  private const val TAG = "game"
  private const val CACHE = "glsl_cache.tmp"
  private const val CACHE_APP = "glsl_cache.app"
  const val CACHE_MB = 32

  /**
   * Writes the settings into [folder]. [coldLab]: a Test Lab try (LabPlay, debug only)
   * that starts every game with no kept translations, to measure what the cache saves.
   */
  fun write(context: Context, folder: File, coldLab: Boolean) {
    try {
      val app = context.packageManager.getPackageInfo(context.packageName, 0).lastUpdateTime.toString()
      val stamp = File(folder, CACHE_APP)
      val kept = stamp.takeIf { it.isFile }?.readText()?.trim()
      val cache = File(folder, CACHE)
      if (coldLab || kept != app) {
        cache.delete()
        stamp.writeText(app)
      }
      // MobileGlues reads the whole file and believes the sizes in it: a file it would not
      // write, larger than its bound or whose entries run past its end, goes before the
      // game starts.
      if (cache.isFile && !wellFormed(cache)) cache.delete()
      // Every value MobileGlues reads, as it takes them with no file: ANGLE off where it
      // can be, its own error handling, no extra extensions, OpenGL 4.0, no upscaling.
      val text =
        "{\"enableANGLE\":0,\"enableNoError\":0,\"enableExtComputeShader\":0," +
          "\"enableExtTimerQuery\":0,\"enableExtDirectStateAccess\":0," +
          "\"angleDepthClearFixMode\":0,\"customGLVersion\":40,\"fsr1Setting\":0," +
          "\"hideMGEnvLevel\":0,\"maxGlslCacheSize\":$CACHE_MB}\n"
      val file = File(folder, "config.json")
      if (file.takeIf { it.isFile }?.readText() != text) {
        val part = File(folder, "config.json.part")
        part.writeText(text)
        if (!part.renameTo(file)) part.delete()
      }
      Log.i(TAG, "shader cache: ${if (cache.isFile) "${cache.length() / 1024} kB kept" else "empty"}${if (coldLab) ", cold try" else ""}")
    } catch (e: Exception) {
      // Without the file MobileGlues still runs, with its own values and no cache.
      Log.w(TAG, "shader cache: settings not written, ${e.javaClass.simpleName}")
    }
  }

  /**
   * Whether [file] is a cache as MobileGlues writes it (cache.cpp, save): a count, then that
   * many entries of a 32-byte hash, a size and that many bytes, ending at the file's end, all
   * within [CACHE_MB] MB. Numbers are the phone's own (64-bit, little-endian).
   */
  fun wellFormed(file: File): Boolean {
    val bound = (CACHE_MB + 1L) * 1024 * 1024
    val length = file.length()
    if (length < 8 || length > bound) return false
    java.io.RandomAccessFile(file, "r").use { data ->
      val word = ByteArray(8)
      fun next(): Long {
        data.readFully(word)
        return java.nio.ByteBuffer.wrap(word).order(java.nio.ByteOrder.LITTLE_ENDIAN).long
      }
      return try {
        var count = next()
        // Each entry takes at least its hash and its size.
        if (count < 0 || count > length / 40) return false
        var at = 8L
        while (count-- > 0) {
          if (at + 40 > length) return false
          data.seek(at + 32)
          val size = next()
          if (size < 0 || size > length - at - 40) return false
          at += 40 + size
        }
        at == length
      } catch (e: java.io.IOException) {
        false
      }
    }
  }
}
