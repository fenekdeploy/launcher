// What the phone lab asks of the game engine before the game (stage 3b),
// run with our Java runtime from adb's shell, without a window:
//   - LWJGL's libraries load (core, stb, FreeType), and stb resizes as the games before
//     LWJGL 3.4 ask it to, and their message box answers;
//   - desktop OpenGL through MobileGlues on an off-screen EGL surface: the version the
//     game needs, a #version 150 shader like the game's, a drawn triangle read back;
//   - OpenAL Soft renders sound into memory (its loopback device).
// Prints fixed words, numbers and the GPU's own name only.
import static org.lwjgl.egl.EGL10.*;
import static org.lwjgl.opengl.GL33C.*;
import static org.lwjgl.openal.AL10.*;
import static org.lwjgl.openal.ALC10.*;
import static org.lwjgl.openal.SOFTLoopback.*;
import static org.lwjgl.system.MemoryStack.stackPush;

import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import java.nio.ShortBuffer;
import org.lwjgl.PointerBuffer;
import org.lwjgl.Version;
import org.lwjgl.egl.EGL;
import org.lwjgl.egl.EGL14;
import org.lwjgl.openal.AL;
import org.lwjgl.openal.ALC;
import org.lwjgl.openal.ALCCapabilities;
import org.lwjgl.opengl.GL;
import org.lwjgl.stb.STBImageResize;
import org.lwjgl.stb.STBPerlin;
import org.lwjgl.system.MemoryStack;
import org.lwjgl.system.MemoryUtil;
import org.lwjgl.util.freetype.FreeType;
import org.lwjgl.util.tinyfd.TinyFileDialogs;

public final class EngineCheck {
  public static void main(String[] args) {
    String libs = System.getProperty("org.lwjgl.librarypath");
    if (libs == null) fail("org.lwjgl.librarypath is not set");
    System.out.println("lwjgl " + Version.getVersion());

    // LWJGL's own libraries and FreeType.
    float noise = STBPerlin.stb_perlin_noise3(0.3f, 0.6f, 0.9f, 0, 0, 0);
    if (Float.isNaN(noise) || noise < -1.5f || noise > 1.5f) fail("stb");
    // stb_image_resize 1's call, which the games up to 1.21 resize their pictures with:
    // two red and two blue pixels make one purple one.
    try (MemoryStack stack = stackPush()) {
      ByteBuffer from = stack.bytes(
          (byte) 255, (byte) 0, (byte) 0, (byte) 255, (byte) 0, (byte) 0, (byte) 255, (byte) 255,
          (byte) 255, (byte) 0, (byte) 0, (byte) 255, (byte) 0, (byte) 0, (byte) 255, (byte) 255);
      ByteBuffer to = stack.calloc(4);
      int done = STBImageResize.nstbir_resize_uint8(
          MemoryUtil.memAddress(from), 2, 2, 0, MemoryUtil.memAddress(to), 1, 1, 0, 4);
      int red = to.get(0) & 0xFF, blue = to.get(2) & 0xFF, alpha = to.get(3) & 0xFF;
      if (done != 1 || red < 100 || red > 155 || blue < 100 || blue > 155 || alpha != 255)
        fail("stb resize");
      if (STBImageResize.nstbir_resize_uint8(
              MemoryUtil.memAddress(from), 2, 2, 0, MemoryUtil.memAddress(to), 1, 1, 0, 7) != 0)
        fail("stb resize took 7 channels");
      // The generic call of JourneyMap: the box filter, edges held.
      to.putInt(0, 0);
      done = STBImageResize.nstbir_resize_uint8_generic(MemoryUtil.memAddress(from), 2, 2, 0,
          MemoryUtil.memAddress(to), 1, 1, 0, 4, -1, 0, 1, 1, 0, 0L);
      red = to.get(0) & 0xFF;
      blue = to.get(2) & 0xFF;
      if (done != 1 || red < 100 || red > 155 || blue < 100 || blue > 155)
        fail("stb generic resize");
    }
    // The message box as the games and mods before LWJGL 3.4 ask for it: it answers with
    // the default button at once, and never waits on a console. "OK or Cancel" is always
    // cancelled, since nobody pressed OK.
    if (!TinyFileDialogs.tinyfd_messageBox("check", "yes", "yesno", "warning", true)
        || TinyFileDialogs.tinyfd_messageBox("check", "no", "ok", "error", false)
        || TinyFileDialogs.tinyfd_messageBox("check", "cancel", "okcancel", "info", true)) {
      fail("tinyfd");
    }
    try (MemoryStack stack = stackPush()) {
      PointerBuffer library = stack.mallocPointer(1);
      if (FreeType.FT_Init_FreeType(library) != 0) fail("FreeType does not start");
      IntBuffer major = stack.mallocInt(1), minor = stack.mallocInt(1), patch = stack.mallocInt(1);
      FreeType.FT_Library_Version(library.get(0), major, minor, patch);
      System.out.println("freetype " + major.get(0) + "." + minor.get(0) + "." + patch.get(0));
      FreeType.FT_Done_FreeType(library.get(0));
    }

    gl(libs);
    sound(libs);
    System.out.println("Engine works.");
  }

  private static void gl(String libs) {
    long started = System.nanoTime();
    // MobileGlues is the EGL library as well as the OpenGL one, and it goes first: loading
    // it runs its start-up, which brings up a probe context of its own, makes no context
    // current and terminates the display it was the only holder of. Loaded after our
    // context was made, it left nothing current (OpenGL ES then answered NULL strings)
    // and could tear our display down. Through its EGL it also knows our display and
    // contexts.
    step("mobileglues");
    EGL.create(libs + "/libmobileglues.so");
    step("egl display");
    long display = eglGetDisplay(0L); // EGL_DEFAULT_DISPLAY
    if (display == EGL_NO_DISPLAY) fail("no EGL display");
    try (MemoryStack stack = stackPush()) {
      IntBuffer major = stack.mallocInt(1), minor = stack.mallocInt(1);
      if (!eglInitialize(display, major, minor)) fail("EGL does not start");
      step("egl " + major.get(0) + "." + minor.get(0));
      EGL.createDisplayCapabilities(display, major.get(0), minor.get(0));
      if (!EGL14.eglBindAPI(EGL14.EGL_OPENGL_ES_API)) fail("no OpenGL ES API");
      IntBuffer wanted = stack.ints(
          EGL_SURFACE_TYPE, EGL_PBUFFER_BIT,
          0x3040, 0x40, // EGL_RENDERABLE_TYPE, EGL_OPENGL_ES3_BIT
          EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8,
          EGL_DEPTH_SIZE, 24,
          EGL_NONE);
      PointerBuffer configs = stack.mallocPointer(1);
      IntBuffer count = stack.mallocInt(1);
      if (!eglChooseConfig(display, wanted, configs, count) || count.get(0) < 1) {
        fail("no EGL config for OpenGL ES 3 off screen");
      }
      long config = configs.get(0);
      long surface = eglCreatePbufferSurface(display, config,
          stack.ints(EGL_WIDTH, 64, EGL_HEIGHT, 64, EGL_NONE));
      if (surface == EGL_NO_SURFACE) fail("no off-screen surface");
      long context = eglCreateContext(display, config, EGL_NO_CONTEXT,
          stack.ints(0x3098, 3, EGL_NONE)); // EGL_CONTEXT_CLIENT_VERSION 3
      if (context == EGL_NO_CONTEXT) fail("no OpenGL ES 3 context");
      if (!eglMakeCurrent(display, surface, surface, context)) fail("the context is not current");
      step("gl library");

      // Desktop OpenGL from the same MobileGlues, on the context that is current.
      GL.create(libs + "/libmobileglues.so");
      step("gl capabilities");
      GL.createCapabilities();
      String version = glGetString(GL_VERSION);
      String renderer = glGetString(GL_RENDERER);
      int glMajor = glGetInteger(GL_MAJOR_VERSION), glMinor = glGetInteger(GL_MINOR_VERSION);
      System.out.println("gl " + glMajor + "." + glMinor + ", " + clean(version) + ", " + clean(renderer));
      System.out.println("glsl " + clean(glGetString(GL_SHADING_LANGUAGE_VERSION)));
      // The game asks for a 3.2 core profile.
      if (glMajor * 10 + glMinor < 32) fail("OpenGL below 3.2");

      step("draw");
      glViewport(0, 0, 64, 64);
      glClearColor(0f, 0f, 0f, 1f);
      glClear(GL_COLOR_BUFFER_BIT);
      int program = program(
          "#version 150\n"
              + "in vec2 position;\n"
              + "void main() { gl_Position = vec4(position, 0.0, 1.0); }\n",
          "#version 150\n"
              + "uniform vec4 color;\n"
              + "out vec4 fragColor;\n"
              + "void main() { fragColor = color; }\n");
      int vao = glGenVertexArrays();
      glBindVertexArray(vao);
      int vbo = glGenBuffers();
      glBindBuffer(GL_ARRAY_BUFFER, vbo);
      FloatBuffer triangle = stack.floats(-1f, -1f, 3f, -1f, -1f, 3f);
      glBufferData(GL_ARRAY_BUFFER, triangle, GL_STATIC_DRAW);
      int position = glGetAttribLocation(program, "position");
      if (position < 0) fail("no position attribute");
      glEnableVertexAttribArray(position);
      glVertexAttribPointer(position, 2, GL_FLOAT, false, 0, 0L);
      glUseProgram(program);
      glUniform4f(glGetUniformLocation(program, "color"), 0.2f, 0.6f, 1.0f, 1.0f);
      glDrawArrays(GL_TRIANGLES, 0, 3);
      ByteBuffer pixel = stack.malloc(4);
      glReadPixels(32, 32, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
      int error = glGetError();
      int r = pixel.get(0) & 0xff, g = pixel.get(1) & 0xff, b = pixel.get(2) & 0xff;
      System.out.println("pixel " + r + " " + g + " " + b + ", error " + error);
      if (error != GL_NO_ERROR) fail("OpenGL error " + error);
      if (Math.abs(r - 51) > 3 || Math.abs(g - 153) > 3 || Math.abs(b - 255) > 3) {
        fail("the triangle is not drawn");
      }
      glDeleteBuffers(vbo);
      glDeleteVertexArrays(vao);
      glDeleteProgram(program);
      GL.setCapabilities(null);
      eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
      eglDestroyContext(display, context);
      eglDestroySurface(display, surface);
      eglTerminate(display);
    }
    System.out.println("gl check " + (System.nanoTime() - started) / 1_000_000 + " ms");
  }

  private static int program(String vertex, String fragment) {
    int program = glCreateProgram();
    for (String[] stage : new String[][] {{"vertex", vertex}, {"fragment", fragment}}) {
      int shader = glCreateShader("vertex".equals(stage[0]) ? GL_VERTEX_SHADER : GL_FRAGMENT_SHADER);
      glShaderSource(shader, stage[1]);
      glCompileShader(shader);
      if (glGetShaderi(shader, GL_COMPILE_STATUS) != GL_TRUE) {
        System.out.println(clean(glGetShaderInfoLog(shader)));
        fail("the " + stage[0] + " shader does not compile");
      }
      glAttachShader(program, shader);
      glDeleteShader(shader);
    }
    glBindAttribLocation(program, 0, "position");
    glLinkProgram(program);
    if (glGetProgrami(program, GL_LINK_STATUS) != GL_TRUE) {
      System.out.println(clean(glGetProgramInfoLog(program)));
      fail("the program does not link");
    }
    return program;
  }

  private static void sound(String libs) {
    step("openal");
    ALC.create(libs + "/libopenal.so");
    long device = alcLoopbackOpenDeviceSOFT((ByteBuffer) null);
    if (device == MemoryUtil.NULL) fail("no OpenAL loopback device");
    int rate = 44100;
    if (!alcIsRenderFormatSupportedSOFT(device, rate, ALC_STEREO_SOFT, ALC_SHORT_SOFT)) {
      fail("OpenAL cannot render 16-bit stereo");
    }
    try (MemoryStack stack = stackPush()) {
      long context = alcCreateContext(device, stack.ints(
          ALC_FORMAT_CHANNELS_SOFT, ALC_STEREO_SOFT,
          ALC_FORMAT_TYPE_SOFT, ALC_SHORT_SOFT,
          ALC_FREQUENCY, rate, 0));
      if (context == MemoryUtil.NULL || !alcMakeContextCurrent(context)) fail("no OpenAL context");
      ALCCapabilities alc = ALC.createCapabilities(device);
      AL.createCapabilities(alc);
      System.out.println("al " + clean(alGetString(AL_VERSION)) + ", " + clean(alGetString(AL_RENDERER)));

      // A tenth of a second of 440 Hz, played and rendered into memory.
      int samples = rate / 10;
      ShortBuffer tone = MemoryUtil.memAllocShort(samples);
      for (int i = 0; i < samples; i++) {
        tone.put(i, (short) (Math.sin(2 * Math.PI * 440 * i / rate) * 12000));
      }
      int buffer = alGenBuffers();
      alBufferData(buffer, AL_FORMAT_MONO16, tone, rate);
      MemoryUtil.memFree(tone);
      int source = alGenSources();
      alSourcei(source, AL_BUFFER, buffer);
      alSourcePlay(source);
      ShortBuffer rendered = MemoryUtil.memAllocShort(samples * 2);
      alcRenderSamplesSOFT(device, rendered, samples);
      int loudest = 0;
      for (int i = 0; i < samples * 2; i++) loudest = Math.max(loudest, Math.abs(rendered.get(i)));
      MemoryUtil.memFree(rendered);
      int error = alGetError();
      System.out.println("sound loudest " + loudest + ", error " + error);
      if (error != AL_NO_ERROR) fail("OpenAL error " + error);
      if (loudest < 1000) fail("OpenAL renders silence");
      alDeleteSources(source);
      alDeleteBuffers(buffer);
      alcMakeContextCurrent(MemoryUtil.NULL);
      alcDestroyContext(context);
    }
    alcCloseDevice(device);
  }

  // Strings from the drivers, cut short and kept to printable ASCII.
  private static String clean(String text) {
    if (text == null) return "?";
    String plain = text.replaceAll("[^\\x20-\\x7e]", " ").trim();
    return plain.length() > 120 ? plain.substring(0, 120) : plain;
  }

  // Where the check is, so a native crash shows the step it happened in.
  private static void step(String name) {
    System.out.println("step " + name);
    System.out.flush();
  }

  private static void fail(String why) {
    System.out.println("FAILED: " + why);
    System.exit(1);
  }
}
