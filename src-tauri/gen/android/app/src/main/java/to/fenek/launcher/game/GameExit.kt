package to.fenek.launcher.game

import android.app.ActivityManager
import android.app.ApplicationExitInfo
import android.content.Context
import android.os.Build
import android.os.Process
import androidx.annotation.RequiresApi
import java.io.InputStream

// Why Android ended one of the app's game processes (stage 10): the core asks when
// the process left no exit code (src-tauri/src/launch/android.rs, PhoneExit). Only fixed
// words, a signal number and the file names of the crashing thread's first frames
// (libGLESv2_adreno.so, libjvm.so) leave here: never a path, an address or a message.
object GameExit {
  private const val MAX_TRACE = 4 * 1024 * 1024
  private const val MAX_FRAMES = 8
  private val FILE = Regex("^[A-Za-z0-9._+-]{1,64}$")

  // `pssMib`, `rssMib`: the process's last memory Android measured (0 when it has none);
  // `importance`: how much Android cared to keep it, a fixed word.
  class Found(
    val reason: String,
    val signal: Int,
    val frames: List<String>,
    val pssMib: Int = 0,
    val rssMib: Int = 0,
    val importance: String = "unknown",
  )

  fun of(context: Context, pid: Int): Found? {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R || pid <= 1) return null
    val manager = context.getSystemService(Context.ACTIVITY_SERVICE) as ActivityManager
    val info =
      manager.getHistoricalProcessExitReasons(context.packageName, pid, 4).firstOrNull {
        it.pid == pid && it.realUid == Process.myUid() &&
          (it.processName.endsWith(":game") || it.processName.endsWith(":tool"))
      } ?: return null
    return describe(info)
  }

  // Android's record of an end, as fixed words, a signal and file names: shared with the
  // launcher's own process (LauncherExit).
  @RequiresApi(Build.VERSION_CODES.R)
  fun describe(info: ApplicationExitInfo): Found {
    val reason = word(info.reason, info.description)
    val native = info.reason == ApplicationExitInfo.REASON_CRASH_NATIVE
    val signal = if (native || info.reason == ApplicationExitInfo.REASON_SIGNALED) info.status else 0
    val frames =
      if (native && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        runCatching { info.traceInputStream?.use { crashFrames(it) } }.getOrNull().orEmpty()
      } else {
        listOf()
      }
    return Found(
      reason,
      if (signal in 1..64) signal else 0,
      frames,
      mib(info.pss),
      mib(info.rss),
      importance(info.importance),
    )
  }

  // Kibibytes to whole mebibytes, at most a terabyte: Android says 0 for none.
  private fun mib(kib: Long): Int = (kib.coerceIn(0, 1L shl 30) / 1024).toInt()

  private fun importance(value: Int): String =
    when {
      // 0 (or less) is Android saying nothing, not a process in the foreground.
      value <= 0 -> "unknown"
      value <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND -> "foreground"
      value <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_FOREGROUND_SERVICE -> "foreground_service"
      value <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_VISIBLE -> "visible"
      value <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_PERCEPTIBLE -> "perceptible"
      value <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_SERVICE -> "service"
      value <= ActivityManager.RunningAppProcessInfo.IMPORTANCE_CACHED -> "cached"
      else -> "gone"
    }

  private fun word(reason: Int, description: String?): String =
    when {
      // Android 17's memory limiter: its own reason (17), and on its first releases
      // REASON_OTHER described "MemoryLimiter:…". Out of memory, as Android ends it.
      reason == 17 ||
        (reason == ApplicationExitInfo.REASON_OTHER && description?.startsWith("MemoryLimiter") == true) ->
        "low_memory"
      else -> word(reason)
    }

  private fun word(reason: Int): String =
    when (reason) {
      ApplicationExitInfo.REASON_LOW_MEMORY -> "low_memory"
      ApplicationExitInfo.REASON_CRASH_NATIVE -> "crash_native"
      ApplicationExitInfo.REASON_CRASH -> "crash"
      ApplicationExitInfo.REASON_ANR -> "anr"
      ApplicationExitInfo.REASON_SIGNALED -> "signaled"
      ApplicationExitInfo.REASON_EXCESSIVE_RESOURCE_USAGE -> "resources"
      ApplicationExitInfo.REASON_USER_REQUESTED, ApplicationExitInfo.REASON_USER_STOPPED -> "user"
      ApplicationExitInfo.REASON_EXIT_SELF -> "exit_self"
      // API 33+ REASON_FREEZER (14) and API 34+ REASON_PACKAGE_STATE_CHANGE (15) /
      // REASON_PACKAGE_UPDATED (16): normal Android lifecycle ends, never crashes.
      14 -> "freezer"
      15, 16 -> "package_updated"
      ApplicationExitInfo.REASON_PERMISSION_CHANGE, ApplicationExitInfo.REASON_DEPENDENCY_DIED,
      ApplicationExitInfo.REASON_INITIALIZATION_FAILURE, ApplicationExitInfo.REASON_OTHER,
      ApplicationExitInfo.REASON_UNKNOWN -> "other"
      else -> "other"
    }

  // The tombstone (Android 12+) is a protobuf `Tombstone` (system/core/debuggerd/proto):
  // field 6 the crashing thread's id, field 16 the threads by id (map entries: 1 key,
  // 2 Thread), a Thread's field 4 its frames, a frame's field 6 its file. Only the
  // crashing thread's first frames are read, by their file's own name.
  internal fun crashFrames(stream: InputStream): List<String> {
    val bytes = stream.readNBytesCompat(MAX_TRACE) ?: return listOf()
    val top = Proto(bytes, 0, bytes.size)
    var tid = -1L
    val threads = ArrayList<Pair<Long, Proto>>()
    top.fields { field, value ->
      when {
        field == 6 && value is Long -> tid = value
        field == 16 && value is Proto -> {
          var key = -1L
          var thread: Proto? = null
          value.fields { f, v ->
            if (f == 1 && v is Long) key = v
            if (f == 2 && v is Proto) thread = v
          }
          thread?.let { threads.add(key to it) }
        }
      }
    }
    val crashed = threads.firstOrNull { it.first == tid }?.second ?: return listOf()
    val frames = ArrayList<String>()
    crashed.fields { field, value ->
      if (field == 4 && value is Proto && frames.size < MAX_FRAMES) {
        value.fields { f, v ->
          if (f == 6 && v is Proto) {
            val name = String(v.bytes, v.start, v.end - v.start, Charsets.UTF_8).substringAfterLast('/')
            if (FILE.matches(name)) frames.add(name) else frames.add("?")
          }
        }
      }
    }
    return frames
  }

  private fun InputStream.readNBytesCompat(limit: Int): ByteArray? {
    val out = java.io.ByteArrayOutputStream()
    val buffer = ByteArray(64 * 1024)
    while (true) {
      val n = read(buffer)
      if (n < 0) break
      if (out.size() + n > limit) return null
      out.write(buffer, 0, n)
    }
    return out.toByteArray()
  }

  // A bounded protobuf reader: varints as Long, length-delimited fields as Proto, the
  // fixed ones skipped. Anything malformed ends the reading.
  internal class Proto(val bytes: ByteArray, val start: Int, val end: Int) {
    fun fields(each: (Int, Any) -> Unit) {
      var at = start
      fun varint(): Long? {
        var result = 0L
        var shift = 0
        while (at < end && shift < 64) {
          val b = bytes[at++].toInt() and 0xff
          result = result or ((b and 0x7f).toLong() shl shift)
          if (b and 0x80 == 0) return result
          shift += 7
        }
        return null
      }
      while (at < end) {
        val key = varint() ?: return
        val field = (key ushr 3).toInt()
        when ((key and 7).toInt()) {
          0 -> each(field, varint() ?: return)
          1 -> at += 8
          2 -> {
            val length = varint() ?: return
            if (length < 0 || length > end - at) return
            each(field, Proto(bytes, at, at + length.toInt()))
            at += length.toInt()
          }
          5 -> at += 4
          else -> return
        }
        if (at > end) return
      }
    }
  }
}
