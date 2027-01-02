// What the phone lab asks of the game process (stage 3c): our Java
// runtime started by GameActivity inside the app opens its window the way Minecraft does,
// through GLFW (our stand-in, android/game/glfw), draws on the phone's screen with desktop
// OpenGL from MobileGlues, checks a pixel, and sees a tap and a key the lab sends. Prints
// fixed words, numbers and the GPU's own name only.
import static org.lwjgl.glfw.GLFW.*;
import static org.lwjgl.opengl.GL33C.*;
import static org.lwjgl.system.MemoryStack.stackPush;

import java.awt.Font;
import java.awt.Graphics2D;
import java.awt.image.BufferedImage;
import java.nio.ByteBuffer;
import java.nio.FloatBuffer;
import java.nio.IntBuffer;
import org.lwjgl.glfw.GLFWErrorCallback;
import org.lwjgl.opengl.GL;
import org.lwjgl.system.MemoryStack;

public final class GameCheck {
  // How long the triangle stays on the screen: the lab takes its picture and taps the
  // screen and a key meanwhile.
  private static final long DRAW_NANOS = 15_000_000_000L;

  private static volatile int taps, keyA;

  public static void main(String[] args) {
    String libs = System.getProperty("org.lwjgl.librarypath");
    if (libs == null) fail("org.lwjgl.librarypath is not set");
    System.out.println("game check java " + Runtime.version().feature()
        + ", cores " + Runtime.getRuntime().availableProcessors());

    // A mod that wants AWT's windows must not get them: this Java has none (gamehost.c,
    // keep_awt_headless).
    System.setProperty("java.awt.headless", "false");
    if (!java.awt.GraphicsEnvironment.isHeadless()) fail("AWT looks for windows");
    javax.imageio.ImageIO.getReaderFormatNames();
    // Mods draw their text with AWT's fonts, here the phone's (fontconfig.properties).
    try {
      BufferedImage picture = new BufferedImage(200, 40, BufferedImage.TYPE_INT_ARGB);
      Graphics2D graphics = picture.createGraphics();
      int drawn = 0;
      for (String name : new String[] {Font.SANS_SERIF, Font.SERIF, Font.MONOSPACED}) {
        graphics.setFont(new Font(name, Font.PLAIN, 24));
        graphics.drawString("Fenek", 4, 30);
        int before = drawn;
        for (int pixel : picture.getRGB(0, 0, 200, 40, null, 0, 200)) if (pixel != 0) drawn++;
        if (drawn == before) fail("a font of AWT draws nothing");
      }
      System.out.println("game check fonts " + drawn);
    } catch (Throwable e) {
      e.printStackTrace(System.out);
      fail("AWT has no fonts");
    }

    // The window as the game opens it: through GLFW, here our stand-in
    // (android/game/glfw), on MobileGlues' EGL.
    GLFWErrorCallback.createPrint(System.out).set();
    if (!glfwInit()) fail("GLFW does not start");
    System.out.println("game check glfw " + glfwGetVersionString());
    glfwWindowHint(GLFW_CONTEXT_VERSION_MAJOR, 3);
    glfwWindowHint(GLFW_CONTEXT_VERSION_MINOR, 2);
    glfwWindowHint(GLFW_OPENGL_PROFILE, GLFW_OPENGL_CORE_PROFILE);
    glfwWindowHint(GLFW_OPENGL_FORWARD_COMPAT, GLFW_TRUE);
    long window = glfwCreateWindow(854, 480, "Game check", 0L, 0L);
    if (window == 0L) fail("no GLFW window");
    glfwMakeContextCurrent(window);
    glfwSwapInterval(1);
    glfwSetMouseButtonCallback(window, (w, button, action, mods) -> {
      if (button == GLFW_MOUSE_BUTTON_LEFT && action == GLFW_PRESS) taps++;
    });
    glfwSetKeyCallback(window, (w, key, scancode, action, mods) -> {
      if (key == GLFW_KEY_A && action == GLFW_PRESS) keyA++;
    });

    try (MemoryStack stack = stackPush()) {
      IntBuffer w = stack.mallocInt(1), h = stack.mallocInt(1);
      glfwGetFramebufferSize(window, w, h);
      int width = w.get(0), height = h.get(0);
      if (width <= 0 || height <= 0) fail("the window has no size");

      GL.create(libs + "/libmobileglues.so");
      GL.createCapabilities();
      int glMajor = glGetInteger(GL_MAJOR_VERSION), glMinor = glGetInteger(GL_MINOR_VERSION);
      System.out.println("game check gl " + glMajor + "." + glMinor + ", "
          + clean(glGetString(GL_RENDERER)) + ", window " + width + "x" + height);
      if (glMajor * 10 + glMinor < 32) fail("OpenGL below 3.2");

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
      // A triangle round the middle of the screen, on a dark background.
      FloatBuffer triangle = stack.floats(-0.6f, -0.5f, 0.6f, -0.5f, 0f, 0.6f);
      glBufferData(GL_ARRAY_BUFFER, triangle, GL_STATIC_DRAW);
      int position = glGetAttribLocation(program, "position");
      if (position < 0) fail("no position attribute");
      glEnableVertexAttribArray(position);
      glVertexAttribPointer(position, 2, GL_FLOAT, false, 0, 0L);
      glUseProgram(program);
      int color = glGetUniformLocation(program, "color");

      ByteBuffer pixel = stack.malloc(4);
      long started = System.nanoTime();
      long firstFrame = 0;
      int frames = 0;
      boolean said = false;
      while (System.nanoTime() - started < DRAW_NANOS && !glfwWindowShouldClose(window)) {
        glfwPollEvents();
        glfwGetFramebufferSize(window, w, h);
        width = w.get(0);
        height = h.get(0);
        glViewport(0, 0, width, height);
        glClearColor(0.07f, 0.08f, 0.09f, 1f);
        glClear(GL_COLOR_BUFFER_BIT);
        // Blue, and green once the screen was tapped.
        if (taps > 0) glUniform4f(color, 0.2f, 0.8f, 0.4f, 1f);
        else glUniform4f(color, 0.2f, 0.6f, 1.0f, 1.0f);
        glDrawArrays(GL_TRIANGLES, 0, 3);
        if (frames == 0) {
          glReadPixels(width / 2, height / 2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
          int error = glGetError();
          int r = pixel.get(0) & 0xff, g = pixel.get(1) & 0xff, b = pixel.get(2) & 0xff;
          System.out.println("game check pixel " + r + " " + g + " " + b + ", error " + error);
          if (error != GL_NO_ERROR) fail("OpenGL error " + error);
          if (Math.abs(r - 51) > 3 || Math.abs(g - 153) > 3 || Math.abs(b - 255) > 3) {
            fail("the triangle is not drawn");
          }
        }
        glfwSwapBuffers(window);
        frames++;
        if (frames == 1) firstFrame = System.nanoTime() - started;
        if (!said && System.nanoTime() - started > 2_000_000_000L) {
          // The lab takes the screen's picture after this line, then taps and types.
          System.out.println("game check on screen");
          said = true;
        }
        if (said && taps > 0 && keyA > 0 && System.nanoTime() - started > 6_000_000_000L) break;
      }
      long nanos = System.nanoTime() - started;
      System.out.println("game check frames " + frames + " in " + nanos / 1_000_000 + " ms, first "
          + firstFrame / 1_000_000 + " ms, " + (frames * 1_000_000_000L / Math.max(1, nanos)) + " fps");
      System.out.println("game check input taps " + taps + ", key A " + keyA);
      if (frames < 10) fail("too few frames");
      if (taps == 0) fail("a tap did not reach the game");
      if (keyA == 0) fail("a key did not reach the game");

      glDeleteBuffers(vbo);
      glDeleteVertexArrays(vao);
      glDeleteProgram(program);
    }
    GL.setCapabilities(null);
    glfwDestroyWindow(window);
    glfwTerminate();
    System.out.println("Game check works.");
    System.exit(0);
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
    glLinkProgram(program);
    if (glGetProgrami(program, GL_LINK_STATUS) != GL_TRUE) {
      System.out.println(clean(glGetProgramInfoLog(program)));
      fail("the program does not link");
    }
    return program;
  }

  // Printable ASCII only, at most 160 characters.
  private static String clean(String text) {
    if (text == null) return "?";
    StringBuilder out = new StringBuilder();
    for (int i = 0; i < text.length() && out.length() < 160; i++) {
      char c = text.charAt(i);
      out.append(c >= 0x20 && c < 0x7f ? c : '?');
    }
    return out.toString();
  }

  private static void fail(String why) {
    System.out.println("Game check failed: " + why);
    System.exit(1);
  }
}
