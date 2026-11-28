package to.fenek.launcher.game

import android.os.Build

// What the phone's own Vulkan driver offers (android/game/vkcheck/vkcheck.c), for
// the launcher's choice of how a 26.2+ game draws. Read once per launcher run, on a thread
// of its own with a time limit: a driver that hangs leaves the answer empty and the game
// on OpenGL. The core marks the phone as being checked before it asks, so a driver that
// takes the launcher down with it counts as "no Vulkan" the next time
// (src-tauri/src/launch/vulkan.rs), and it checks every value of the answer again.
object VulkanCheck {
  private const val READ_MS = 5_000L
  private const val MAX_ANSWER = 2_048
  private const val MAX_FINGERPRINT = 200
  @Volatile private var answer: String? = null
  // The one read of the driver, while it runs or after it ended: a second ask while a
  // slow driver is still being read waits for that read instead of starting another.
  private val lock = Any()
  private var reading: Thread? = null
  @Volatile private var text: String? = null

  @JvmStatic private external fun read(): String

  fun answer(): String {
    answer?.let { return it }
    val thread =
      synchronized(lock) {
        reading
          ?: Thread(
              {
                text =
                  runCatching {
                      System.loadLibrary("vkcheck")
                      read()
                    }
                    .getOrNull()
                    .orEmpty()
              },
              "vulkan-check",
            )
            .also {
              reading = it
              it.start()
            }
      }
    thread.join(READ_MS)
    if (thread.isAlive) return ""
    val clean = text.orEmpty().filter { it in ' '..'~' }.take(MAX_ANSWER)
    answer = clean
    return clean
  }

  // The system build, which a phone's update changes and with it, maybe, the driver.
  fun build(): String = Build.FINGERPRINT.orEmpty().filter { it in ' '..'~' }.take(MAX_FINGERPRINT)
}
