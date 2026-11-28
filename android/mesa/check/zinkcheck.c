// The phone lab's check of our own Mesa build (stage 8):
// Mesa's EGL with zink over our Turnip, loaded straight from the folder it is
// given, with no Vulkan loader. It first asks Turnip alone for the GPU, as zink will.
// Then it makes an OpenGL 4.6 core context, compiles a GLSL 4.60 shader and draws with it
// three times: on a small pbuffer, and on two windows the way the game draws on the
// screen, through Android's buffer queue (an image reader stands in for the screen): one
// whose buffers only the GPU touches, as the screen's are, and one the check reads back
// itself. It prints what it found as fixed words and numbers.
//   zinkcheck <folder with libEGL_mesa.so and libvulkan_freedreno.so>
// Exit 0 when the drawn colour comes back every time, 1 when anything is missing or wrong.

#include <android/hardware_buffer.h>
#include <android/native_window.h>
#include <dlfcn.h>
#include <media/NdkImage.h>
#include <media/NdkImageReader.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <vulkan/vulkan.h>

typedef void *EGLDisplay;
typedef void *EGLConfig;
typedef void *EGLContext;
typedef void *EGLSurface;
typedef int32_t EGLint;
typedef unsigned int EGLBoolean;
typedef unsigned int EGLenum;

#define EGL_DEFAULT_DISPLAY ((void *)0)
#define EGL_NO_CONTEXT ((EGLContext)0)
#define EGL_NONE 0x3038
#define EGL_VENDOR 0x3053
#define EGL_VERSION 0x3054
#define EGL_CLIENT_APIS 0x308D
#define EGL_SURFACE_TYPE 0x3033
#define EGL_PBUFFER_BIT 0x0001
#define EGL_WINDOW_BIT 0x0004
#define EGL_NO_SURFACE ((EGLSurface)0)
#define EGL_RENDERABLE_TYPE 0x3040
#define EGL_OPENGL_BIT 0x0008
#define EGL_RED_SIZE 0x3024
#define EGL_GREEN_SIZE 0x3023
#define EGL_BLUE_SIZE 0x3022
#define EGL_ALPHA_SIZE 0x3021
#define EGL_DEPTH_SIZE 0x3025
#define EGL_WIDTH 0x3057
#define EGL_HEIGHT 0x3056
#define EGL_OPENGL_API 0x30A2
#define EGL_CONTEXT_MAJOR_VERSION 0x3098
#define EGL_CONTEXT_MINOR_VERSION 0x30FB
#define EGL_CONTEXT_OPENGL_PROFILE_MASK 0x30FD
#define EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT 0x00000001

typedef unsigned int GLenum;
typedef unsigned int GLuint;
typedef int GLint;
typedef int GLsizei;
typedef float GLfloat;
typedef unsigned char GLubyte;
typedef char GLchar;

#define GL_VENDOR 0x1F00
#define GL_RENDERER 0x1F01
#define GL_VERSION 0x1F02
#define GL_SHADING_LANGUAGE_VERSION 0x8B8C
#define GL_COLOR_BUFFER_BIT 0x00004000
#define GL_TRIANGLES 0x0004
#define GL_RGBA 0x1908
#define GL_UNSIGNED_BYTE 0x1401
#define GL_VERTEX_SHADER 0x8B31
#define GL_FRAGMENT_SHADER 0x8B30
#define GL_COMPILE_STATUS 0x8B81
#define GL_LINK_STATUS 0x8B82
#define GL_NO_ERROR 0

static void *egl;

typedef void *(*pfn_eglGetProcAddress)(const char *);
typedef EGLDisplay (*pfn_eglGetDisplay)(void *);
typedef EGLBoolean (*pfn_eglInitialize)(EGLDisplay, EGLint *, EGLint *);
typedef const char *(*pfn_eglQueryString)(EGLDisplay, EGLint);
typedef EGLBoolean (*pfn_eglBindAPI)(EGLenum);
typedef EGLBoolean (*pfn_eglChooseConfig)(EGLDisplay, const EGLint *, EGLConfig *, EGLint,
                                          EGLint *);
typedef EGLContext (*pfn_eglCreateContext)(EGLDisplay, EGLConfig, EGLContext, const EGLint *);
typedef EGLSurface (*pfn_eglCreatePbufferSurface)(EGLDisplay, EGLConfig, const EGLint *);
typedef EGLSurface (*pfn_eglCreateWindowSurface)(EGLDisplay, EGLConfig, ANativeWindow *,
                                                 const EGLint *);
typedef EGLBoolean (*pfn_eglMakeCurrent)(EGLDisplay, EGLSurface, EGLSurface, EGLContext);
typedef EGLBoolean (*pfn_eglSwapBuffers)(EGLDisplay, EGLSurface);
typedef EGLBoolean (*pfn_eglDestroySurface)(EGLDisplay, EGLSurface);
typedef EGLBoolean (*pfn_eglDestroyContext)(EGLDisplay, EGLContext);
typedef EGLint (*pfn_eglGetError)(void);
typedef const GLubyte *(*pfn_glGetString)(GLenum);
typedef GLenum (*pfn_glGetError)(void);
typedef void (*pfn_glViewport)(GLint, GLint, GLsizei, GLsizei);
typedef void (*pfn_glClearColor)(GLfloat, GLfloat, GLfloat, GLfloat);
typedef void (*pfn_glClear)(GLenum);
typedef void (*pfn_glReadPixels)(GLint, GLint, GLsizei, GLsizei, GLenum, GLenum, void *);
typedef GLuint (*pfn_glCreateShader)(GLenum);
typedef void (*pfn_glShaderSource)(GLuint, GLsizei, const GLchar *const *, const GLint *);
typedef void (*pfn_glCompileShader)(GLuint);
typedef void (*pfn_glGetShaderiv)(GLuint, GLenum, GLint *);
typedef void (*pfn_glGetShaderInfoLog)(GLuint, GLsizei, GLsizei *, GLchar *);
typedef GLuint (*pfn_glCreateProgram)(void);
typedef void (*pfn_glAttachShader)(GLuint, GLuint);
typedef void (*pfn_glLinkProgram)(GLuint);
typedef void (*pfn_glGetProgramiv)(GLuint, GLenum, GLint *);
typedef void (*pfn_glUseProgram)(GLuint);
typedef void (*pfn_glUniform4f)(GLint, GLfloat, GLfloat, GLfloat, GLfloat);
typedef void (*pfn_glGenVertexArrays)(GLsizei, GLuint *);
typedef void (*pfn_glBindVertexArray)(GLuint);
typedef void (*pfn_glDrawArrays)(GLenum, GLint, GLsizei);
typedef void (*pfn_glFinish)(void);

#define FUNCTIONS(F)                                                                      \
  F(eglGetProcAddress) F(eglGetDisplay) F(eglInitialize) F(eglQueryString) F(eglBindAPI) \
  F(eglChooseConfig) F(eglCreateContext) F(eglCreatePbufferSurface)                       \
  F(eglCreateWindowSurface) F(eglMakeCurrent) F(eglSwapBuffers) F(eglDestroySurface)      \
  F(eglDestroyContext) F(eglGetError)
#define GL_FUNCTIONS(F)                                                                   \
  F(glGetString) F(glGetError) F(glViewport) F(glClearColor) F(glClear) F(glReadPixels)  \
  F(glCreateShader) F(glShaderSource) F(glCompileShader) F(glGetShaderiv)                 \
  F(glGetShaderInfoLog) F(glCreateProgram) F(glAttachShader) F(glLinkProgram)             \
  F(glGetProgramiv) F(glUseProgram) F(glUniform4f) F(glGenVertexArrays)                   \
  F(glBindVertexArray) F(glDrawArrays) F(glFinish)

#define DECLARE(name) static pfn_##name name;
FUNCTIONS(DECLARE)
GL_FUNCTIONS(DECLARE)
#undef DECLARE

// One line of driver text, printable characters only and at most 120 of them.
static void say(const char *what, const char *text) {
  char clean[121];
  size_t n = 0;
  for (const char *c = text ? text : "none"; *c && n < sizeof clean - 1; c++)
    clean[n++] = (*c >= 0x20 && *c < 0x7f) ? *c : ' ';
  clean[n] = 0;
  printf("zinkcheck: %s: %s\n", what, clean);
}

static int load_egl(void) {
#define LOAD(name)                                  \
  name = (pfn_##name)dlsym(egl, #name);             \
  if (name == NULL) {                               \
    printf("zinkcheck: no %s in EGL\n", #name);     \
    return 0;                                       \
  }
  FUNCTIONS(LOAD)
#undef LOAD
  return 1;
}

// Desktop OpenGL's functions, through EGL once a context is current.
static int load_gl(void) {
  if (glFinish != NULL) return 1;
#define LOAD(name)                                  \
  name = (pfn_##name)eglGetProcAddress(#name);      \
  if (name == NULL) {                               \
    printf("zinkcheck: no %s in GL\n", #name);      \
    return 0;                                       \
  }
  GL_FUNCTIONS(LOAD)
#undef LOAD
  return 1;
}

static const char *VERTEX =
    "#version 460 core\n"
    "void main() {\n"
    "  vec2 at = vec2(float((gl_VertexID & 1) << 2) - 1.0, float((gl_VertexID & 2) << 1) - 1.0);\n"
    "  gl_Position = vec4(at, 0.0, 1.0);\n"
    "}\n";

static const char *FRAGMENT =
    "#version 460 core\n"
    "layout(location = 0) uniform vec4 colour;\n"
    "layout(location = 0) out vec4 result;\n"
    "void main() { result = colour; }\n";

#define SIZE 64

// The drawn colour, (0.25, 0.5, 0.75) as bytes, give or take rounding.
static int is_drawn(const unsigned char *pixel) {
  return abs(pixel[0] - 64) <= 2 && abs(pixel[1] - 128) <= 2 && abs(pixel[2] - 191) <= 2;
}

// Draws the colour over the whole current surface with a GLSL 4.60 program and reads the
// middle pixel back through OpenGL. 1 when it is the colour.
static int draw(const char *where) {
  glViewport(0, 0, SIZE, SIZE);
  glClearColor(0.0f, 0.0f, 0.0f, 1.0f);
  glClear(GL_COLOR_BUFFER_BIT);
  const char *sources[2] = {VERTEX, FRAGMENT};
  const GLenum kinds[2] = {GL_VERTEX_SHADER, GL_FRAGMENT_SHADER};
  GLuint program = glCreateProgram();
  for (int i = 0; i < 2; i++) {
    GLuint shader = glCreateShader(kinds[i]);
    glShaderSource(shader, 1, &sources[i], NULL);
    glCompileShader(shader);
    GLint done = 0;
    glGetShaderiv(shader, GL_COMPILE_STATUS, &done);
    if (!done) {
      char log[512] = {0};
      glGetShaderInfoLog(shader, sizeof log - 1, NULL, log);
      say(i == 0 ? "vertex shader fails" : "fragment shader fails", log);
      return 0;
    }
    glAttachShader(program, shader);
  }
  glLinkProgram(program);
  GLint linked = 0;
  glGetProgramiv(program, GL_LINK_STATUS, &linked);
  if (!linked) {
    printf("zinkcheck: the program does not link\n");
    return 0;
  }
  GLuint vao = 0;
  glGenVertexArrays(1, &vao);
  glBindVertexArray(vao);
  glUseProgram(program);
  glUniform4f(0, 0.25f, 0.5f, 0.75f, 1.0f);
  glDrawArrays(GL_TRIANGLES, 0, 3);
  glFinish();
  unsigned char pixel[4] = {0};
  glReadPixels(SIZE / 2, SIZE / 2, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, pixel);
  GLenum error = glGetError();
  printf("zinkcheck: %s pixel %u %u %u %u, GL error 0x%x\n", where, pixel[0], pixel[1],
         pixel[2], pixel[3], error);
  if (!is_drawn(pixel) || error != GL_NO_ERROR) {
    printf("zinkcheck: %s: wrong colour\n", where);
    return 0;
  }
  return 1;
}

static const EGLint CORE46[] = {EGL_CONTEXT_MAJOR_VERSION,
                                4,
                                EGL_CONTEXT_MINOR_VERSION,
                                6,
                                EGL_CONTEXT_OPENGL_PROFILE_MASK,
                                EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT,
                                EGL_NONE};

static EGLConfig choose(EGLDisplay display, EGLint surface_type) {
  const EGLint wanted[] = {EGL_SURFACE_TYPE, surface_type, EGL_RENDERABLE_TYPE,
                           EGL_OPENGL_BIT,   EGL_RED_SIZE, 8,
                           EGL_GREEN_SIZE,   8,            EGL_BLUE_SIZE,
                           8,                EGL_ALPHA_SIZE, 8,
                           EGL_NONE};
  EGLConfig config = NULL;
  EGLint configs = 0;
  if (!eglChooseConfig(display, wanted, &config, 1, &configs) || configs < 1) return NULL;
  return config;
}

static int pbuffer(EGLDisplay display) {
  EGLConfig config = choose(display, EGL_PBUFFER_BIT);
  if (config == NULL) {
    printf("zinkcheck: no pbuffer config for OpenGL: 0x%x\n", eglGetError());
    return 0;
  }
  const EGLint surface_size[] = {EGL_WIDTH, SIZE, EGL_HEIGHT, SIZE, EGL_NONE};
  EGLSurface surface = eglCreatePbufferSurface(display, config, surface_size);
  if (surface == EGL_NO_SURFACE) {
    printf("zinkcheck: no pbuffer: 0x%x\n", eglGetError());
    return 0;
  }
  EGLContext context = eglCreateContext(display, config, EGL_NO_CONTEXT, CORE46);
  if (context == EGL_NO_CONTEXT) {
    printf("zinkcheck: no OpenGL 4.6 core context: 0x%x\n", eglGetError());
    return 0;
  }
  if (!eglMakeCurrent(display, surface, surface, context)) {
    printf("zinkcheck: the context does not become current: 0x%x\n", eglGetError());
    return 0;
  }
  if (!load_gl()) return 0;
  say("GL vendor", (const char *)glGetString(GL_VENDOR));
  say("GL renderer", (const char *)glGetString(GL_RENDERER));
  say("GL version", (const char *)glGetString(GL_VERSION));
  say("GLSL version", (const char *)glGetString(GL_SHADING_LANGUAGE_VERSION));
  int drawn = draw("pbuffer");
  eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
  eglDestroySurface(display, surface);
  eglDestroyContext(display, context);
  if (drawn) printf("zinkcheck: pbuffer drawn\n");
  return drawn;
}

// A window as the game's screen is one: Mesa takes its buffers from Android's buffer
// queue, as dma-bufs it reads from gralloc's handles, draws into them through zink and
// queues them back. The image reader on the other end takes each queued buffer. With
// read_back, the buffers are ones the CPU may read too, and the check reads the queued
// pixel from the buffer itself.
static int window(EGLDisplay display, const char *where, int read_back) {
  uint64_t usage = AHARDWAREBUFFER_USAGE_GPU_COLOR_OUTPUT | AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE;
  if (read_back) usage |= AHARDWAREBUFFER_USAGE_CPU_READ_OFTEN;
  AImageReader *reader = NULL;
  if (AImageReader_newWithUsage(SIZE, SIZE, AIMAGE_FORMAT_RGBA_8888, usage, 3, &reader) !=
      AMEDIA_OK) {
    printf("zinkcheck: %s: no image reader\n", where);
    return 0;
  }
  ANativeWindow *native = NULL;
  int ok = 0;
  EGLSurface surface = EGL_NO_SURFACE;
  EGLContext context = EGL_NO_CONTEXT;
  AImage *image = NULL;
  if (AImageReader_getWindow(reader, &native) != AMEDIA_OK || native == NULL) {
    printf("zinkcheck: %s: no window from the image reader\n", where);
    goto done;
  }
  EGLConfig config = choose(display, EGL_WINDOW_BIT);
  if (config == NULL) {
    printf("zinkcheck: %s: no window config for OpenGL: 0x%x\n", where, eglGetError());
    goto done;
  }
  surface = eglCreateWindowSurface(display, config, native, NULL);
  if (surface == EGL_NO_SURFACE) {
    printf("zinkcheck: %s: no window surface: 0x%x\n", where, eglGetError());
    goto done;
  }
  context = eglCreateContext(display, config, EGL_NO_CONTEXT, CORE46);
  if (context == EGL_NO_CONTEXT) {
    printf("zinkcheck: %s: no OpenGL 4.6 core context: 0x%x\n", where, eglGetError());
    goto done;
  }
  if (!eglMakeCurrent(display, surface, surface, context)) {
    printf("zinkcheck: %s: the context does not become current: 0x%x\n", where,
           eglGetError());
    goto done;
  }
  if (!load_gl() || !draw(where)) goto done;
  if (!eglSwapBuffers(display, surface)) {
    printf("zinkcheck: %s: the buffer is not queued: 0x%x\n", where, eglGetError());
    goto done;
  }
  // The queued buffer reaches the reader at once or within a moment: wait up to 2 s.
  media_status_t got = AMEDIA_IMGREADER_NO_BUFFER_AVAILABLE;
  for (int i = 0; i < 100 && got == AMEDIA_IMGREADER_NO_BUFFER_AVAILABLE; i++) {
    got = AImageReader_acquireLatestImage(reader, &image);
    if (got == AMEDIA_IMGREADER_NO_BUFFER_AVAILABLE) {
      const struct timespec pause = {0, 20 * 1000 * 1000};
      nanosleep(&pause, NULL);
    }
  }
  if (got != AMEDIA_OK || image == NULL) {
    printf("zinkcheck: %s: the reader gets no buffer: %d\n", where, (int)got);
    goto done;
  }
  if (read_back) {
    uint8_t *data = NULL;
    int length = 0, stride = 0;
    if (AImage_getPlaneData(image, 0, &data, &length) != AMEDIA_OK ||
        AImage_getPlaneRowStride(image, 0, &stride) != AMEDIA_OK || data == NULL ||
        stride < SIZE * 4 || (int64_t)stride * SIZE > length) {
      printf("zinkcheck: %s: the buffer cannot be read\n", where);
      goto done;
    }
    const uint8_t *pixel = data + (size_t)stride * (SIZE / 2) + (SIZE / 2) * 4;
    printf("zinkcheck: %s buffer pixel %u %u %u %u\n", where, pixel[0], pixel[1], pixel[2],
           pixel[3]);
    if (!is_drawn(pixel)) {
      printf("zinkcheck: %s: wrong colour in the buffer\n", where);
      goto done;
    }
  }
  printf("zinkcheck: %s drawn\n", where);
  ok = 1;
done:
  if (image != NULL) AImage_delete(image);
  eglMakeCurrent(display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
  if (surface != EGL_NO_SURFACE) eglDestroySurface(display, surface);
  if (context != EGL_NO_CONTEXT) eglDestroyContext(display, context);
  AImageReader_delete(reader);
  return ok;
}

// Turnip on its own, the way zink loads it: the driver's own vk_icdGetInstanceProcAddr,
// no Vulkan loader. Prints each GPU it finds, or the step that fails, so a phone where
// EGL does not start tells whether the GPU or the layers above it are the cause.
static int turnip(const char *path) {
  void *icd = dlopen(path, RTLD_NOW | RTLD_LOCAL);
  if (icd == NULL) {
    say("Turnip does not load", dlerror());
    return 0;
  }
  PFN_vkGetInstanceProcAddr gipa =
      (PFN_vkGetInstanceProcAddr)dlsym(icd, "vk_icdGetInstanceProcAddr");
  if (gipa == NULL) {
    printf("zinkcheck: no vk_icdGetInstanceProcAddr in Turnip\n");
    return 0;
  }
  PFN_vkCreateInstance create = (PFN_vkCreateInstance)gipa(NULL, "vkCreateInstance");
  if (create == NULL) {
    printf("zinkcheck: no vkCreateInstance in Turnip\n");
    return 0;
  }
  const VkApplicationInfo app = {.sType = VK_STRUCTURE_TYPE_APPLICATION_INFO,
                                 .apiVersion = VK_API_VERSION_1_2};
  const VkInstanceCreateInfo info = {.sType = VK_STRUCTURE_TYPE_INSTANCE_CREATE_INFO,
                                     .pApplicationInfo = &app};
  VkInstance instance = VK_NULL_HANDLE;
  VkResult result = create(&info, NULL, &instance);
  if (result != VK_SUCCESS) {
    printf("zinkcheck: Turnip makes no instance: %d\n", (int)result);
    return 0;
  }
  PFN_vkEnumeratePhysicalDevices enumerate =
      (PFN_vkEnumeratePhysicalDevices)gipa(instance, "vkEnumeratePhysicalDevices");
  PFN_vkGetPhysicalDeviceProperties properties =
      (PFN_vkGetPhysicalDeviceProperties)gipa(instance, "vkGetPhysicalDeviceProperties");
  PFN_vkDestroyInstance destroy = (PFN_vkDestroyInstance)gipa(instance, "vkDestroyInstance");
  if (enumerate == NULL || properties == NULL || destroy == NULL) {
    printf("zinkcheck: Turnip lacks an instance function\n");
    return 0;
  }
  VkPhysicalDevice devices[4];
  uint32_t count = 4;
  result = enumerate(instance, &count, devices);
  if ((result != VK_SUCCESS && result != VK_INCOMPLETE) || count == 0) {
    printf("zinkcheck: Turnip finds no GPU: %d\n", (int)result);
    destroy(instance, NULL);
    return 0;
  }
  for (uint32_t i = 0; i < count; i++) {
    VkPhysicalDeviceProperties p;
    properties(devices[i], &p);
    say("Turnip GPU", p.deviceName);
    printf("zinkcheck: Turnip Vulkan %u.%u.%u, device 0x%x\n", VK_API_VERSION_MAJOR(p.apiVersion),
           VK_API_VERSION_MINOR(p.apiVersion), VK_API_VERSION_PATCH(p.apiVersion),
           p.deviceID);
  }
  destroy(instance, NULL);
  return 1;
}

int main(int argc, char **argv) {
  if (argc != 2 || argv[1][0] != '/' || strlen(argv[1]) > PATH_MAX - 64) {
    printf("zinkcheck: usage: zinkcheck <absolute folder>\n");
    return 1;
  }
  char path[PATH_MAX];
  snprintf(path, sizeof path, "%s/libvulkan_freedreno.so", argv[1]);
  setenv("ZINK_ICD_PATH", path, 1);
  if (turnip(path)) printf("zinkcheck: Turnip sees the GPU\n");
  setenv("MESA_LOADER_DRIVER_OVERRIDE", "zink", 1);
  setenv("MESA_ANDROID_ZINK_NO_DRM", "1", 1);
  snprintf(path, sizeof path, "%s/libEGL_mesa.so", argv[1]);
  egl = dlopen(path, RTLD_NOW | RTLD_LOCAL);
  if (egl == NULL) {
    say("EGL does not load", dlerror());
    return 1;
  }
  if (!load_egl()) return 1;

  EGLDisplay display = eglGetDisplay(EGL_DEFAULT_DISPLAY);
  EGLint major = 0, minor = 0;
  if (display == NULL || !eglInitialize(display, &major, &minor)) {
    printf("zinkcheck: EGL does not start: 0x%x\n", eglGetError());
    return 1;
  }
  printf("zinkcheck: EGL %d.%d\n", major, minor);
  say("EGL vendor", eglQueryString(display, EGL_VENDOR));
  say("EGL APIs", eglQueryString(display, EGL_CLIENT_APIS));
  if (!eglBindAPI(EGL_OPENGL_API)) {
    printf("zinkcheck: no desktop OpenGL in EGL: 0x%x\n", eglGetError());
    return 1;
  }
  // Each part runs even when one before it failed, so one lab run tells all three.
  int drawn = pbuffer(display);
  drawn &= window(display, "window", 0);
  drawn &= window(display, "window read back", 1);
  printf("zinkcheck: %s\n", drawn ? "drawn" : "not drawn everywhere");
  return drawn ? 0 : 1;
}
