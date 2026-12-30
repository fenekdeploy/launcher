package to.fenek.launcher.game

import android.content.Context
import android.opengl.EGL14
import android.opengl.EGLConfig
import android.opengl.GLES20
import android.os.Build
import java.io.File

// The phone's graphics chip by OpenGL ES's own name for it ("Adreno (TM) 720", "Mali-G52
// MC2") and the Android version (stage 10). The core turns the name into one of a
// few fixed words for the statistics and keeps the name itself for a crash report the
// player chooses to send (src-tauri/src/launch/android.rs, Device). Read once, from a
// small off-screen context that is gone again at once.
object GameDevice {
  private const val MAX_NAME = 96
  private const val READ_MS = 3_000L
  @Volatile private var words: Pair<String, String>? = null
  private var reading: Thread? = null

  // The chip's name, and OpenGL ES's own words for the driver's version, kept as a number
  // only (phone_shaders.rs). Both empty while a hung driver has not answered: it is waited
  // for once, since the screen stands still meanwhile, and its late answer is kept. An
  // answer without a name is not kept: the core asks again a few times (android.rs, device).
  @Synchronized
  fun words(): Pair<String, String> {
    words?.let { return it }
    if (reading?.isAlive == true) return Pair("", "")
    // On a thread of its own: an EGL context is current per thread, and the app's own
    // threads draw with theirs.
    val thread =
      Thread(
        {
          val said = runCatching { read() }.getOrNull()
          val gpu = clean(said?.first)
          if (gpu.isNotEmpty()) words = Pair(gpu, clean(said?.second))
        },
        "gpu-name",
      )
    reading = thread
    thread.start()
    thread.join(READ_MS)
    return words ?: Pair("", "")
  }

  private fun clean(text: String?) = text.orEmpty().filter { it in ' '..'~' }.trim().take(MAX_NAME)

  fun android(): Int = Build.VERSION.SDK_INT

  // Whether Android runs inside ChromeOS (its container's own feature names).
  fun chromebook(context: Context): Boolean =
    context.packageManager.hasSystemFeature("org.chromium.arc") ||
      context.packageManager.hasSystemFeature("org.chromium.arc.device_management")

  // Whether the system is built for an Intel or AMD processor and translates our ARM code: a
  // Chromebook, or an Android emulator on a computer. Asked of the system's own C library
  // (the machine in its ELF header, 62), since a translated app may be told it runs on ARM.
  val x86: Boolean by lazy {
    runCatching {
        File("/system/lib64/libc.so").inputStream().use { file ->
          val head = ByteArray(20)
          file.read(head) == head.size && head[18].toInt() == 62 && head[19].toInt() == 0
        }
      }
      .getOrDefault(false)
  }

  private fun read(): Pair<String?, String?>? {
    val display = EGL14.eglGetDisplay(EGL14.EGL_DEFAULT_DISPLAY)
    if (display == EGL14.EGL_NO_DISPLAY) return null
    val version = IntArray(2)
    // The display stays initialized: the app's own drawing shares it, and terminating it
    // would end theirs too.
    if (!EGL14.eglInitialize(display, version, 0, version, 1)) return null
    return run {
      val attributes =
        intArrayOf(
          EGL14.EGL_RENDERABLE_TYPE, EGL14.EGL_OPENGL_ES2_BIT,
          EGL14.EGL_SURFACE_TYPE, EGL14.EGL_PBUFFER_BIT,
          EGL14.EGL_NONE,
        )
      val configs = arrayOfNulls<EGLConfig>(1)
      val count = IntArray(1)
      if (!EGL14.eglChooseConfig(display, attributes, 0, configs, 0, 1, count, 0) || count[0] < 1) return null
      val config = configs[0] ?: return null
      val context =
        EGL14.eglCreateContext(
          display, config, EGL14.EGL_NO_CONTEXT, intArrayOf(EGL14.EGL_CONTEXT_CLIENT_VERSION, 2, EGL14.EGL_NONE), 0,
        )
      if (context == EGL14.EGL_NO_CONTEXT) return null
      val surface =
        EGL14.eglCreatePbufferSurface(display, config, intArrayOf(EGL14.EGL_WIDTH, 1, EGL14.EGL_HEIGHT, 1, EGL14.EGL_NONE), 0)
      try {
        if (surface == EGL14.EGL_NO_SURFACE || !EGL14.eglMakeCurrent(display, surface, surface, context)) return null
        Pair(GLES20.glGetString(GLES20.GL_RENDERER), GLES20.glGetString(GLES20.GL_VERSION))
      } finally {
        EGL14.eglMakeCurrent(display, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_SURFACE, EGL14.EGL_NO_CONTEXT)
        if (surface != EGL14.EGL_NO_SURFACE) EGL14.eglDestroySurface(display, surface)
        EGL14.eglDestroyContext(display, context)
      }
    }
  }

  // "Xiaomi 23090RA98G" as the maker and model say, printable characters only; the
  // computer cleans it again before it shows it.
  fun model(): String {
    val maker = Build.MANUFACTURER.orEmpty().replaceFirstChar { it.uppercase() }
    val model = Build.MODEL.orEmpty()
    val name = if (model.startsWith(maker, ignoreCase = true)) model else "$maker $model"
    return name.filter { it in ' '..'~' }.trim().take(MAX_NAME)
  }
}
