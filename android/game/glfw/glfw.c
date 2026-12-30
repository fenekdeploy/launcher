// Our GLFW stand-in for the game on Android (stage 3c),
// libglfw.so. Minecraft before 26.x opens its window, takes its input and makes its OpenGL
// context through GLFW (by LWJGL's GLFW bindings, which look for every glfw* function
// below by name). Here there is one window: the game activity's full-screen surface from
// the game host (gamehost.h), with an OpenGL ES 3 context from MobileGlues' EGL, on which
// MobileGlues gives the game desktop OpenGL. Input is what the activity queued.
//
// Written from GLFW's documented API (3.4 and the IME additions LWJGL 3.4 binds); none of
// GLFW's own code. A window without OpenGL (GLFW_NO_API), which a mod that draws with
// Vulkan asks for (VulkanMod), goes to the phone's own driver (android/game/vulkan). What a
// phone does not have (more monitors, gamma, joysticks for now,
// window placement) answers like a platform without it.

#include <EGL/egl.h>
#include <android/log.h>
#include <android/native_window.h>
#include <dlfcn.h>
#include <limits.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "../host/gamehost.h"
#include "../vulkan/gamevulkan.h"

#define EXPORT __attribute__((visibility("default")))
#define LOG_ERROR(...) __android_log_print(ANDROID_LOG_ERROR, "game", __VA_ARGS__)

// ---------------------------------------------------------------------------------------
// GLFW's numbers (glfw3.h).

#define GLFW_FALSE 0
#define GLFW_TRUE 1
#define GLFW_RELEASE 0
#define GLFW_PRESS 1
#define GLFW_REPEAT 2

#define GLFW_NOT_INITIALIZED 0x00010001
#define GLFW_NO_CURRENT_CONTEXT 0x00010002
#define GLFW_INVALID_ENUM 0x00010003
#define GLFW_INVALID_VALUE 0x00010004
#define GLFW_API_UNAVAILABLE 0x00010006
#define GLFW_VERSION_UNAVAILABLE 0x00010007
#define GLFW_PLATFORM_ERROR 0x00010008
#define GLFW_FORMAT_UNAVAILABLE 0x00010009
#define GLFW_NO_WINDOW_CONTEXT 0x0001000A
#define GLFW_FEATURE_UNAVAILABLE 0x0001000C

#define GLFW_PLATFORM_NULL 0x00060005

#define GLFW_FOCUSED 0x00020001
#define GLFW_ICONIFIED 0x00020002
#define GLFW_VISIBLE 0x00020004
#define GLFW_HOVERED 0x0002000B
#define GLFW_CLIENT_API 0x00022001
#define GLFW_CONTEXT_VERSION_MAJOR 0x00022002
#define GLFW_CONTEXT_VERSION_MINOR 0x00022003
#define GLFW_OPENGL_FORWARD_COMPAT 0x00022006
#define GLFW_OPENGL_PROFILE 0x00022008
#define GLFW_CONTEXT_CREATION_API 0x0002200B
#define GLFW_OPENGL_API 0x00030001
#define GLFW_NO_API 0
#define GLFW_OPENGL_CORE_PROFILE 0x00032001
#define GLFW_OPENGL_COMPAT_PROFILE 0x00032002
#define GLFW_EGL_CONTEXT_API 0x00036002

#define GLFW_CURSOR 0x00033001
#define GLFW_STICKY_KEYS 0x00033002
#define GLFW_STICKY_MOUSE_BUTTONS 0x00033003
#define GLFW_LOCK_KEY_MODS 0x00033004
#define GLFW_RAW_MOUSE_MOTION 0x00033005
#define GLFW_CURSOR_NORMAL 0x00034001
#define GLFW_CURSOR_HIDDEN 0x00034002
#define GLFW_CURSOR_DISABLED 0x00034003
#define GLFW_CURSOR_CAPTURED 0x00034004

#define GLFW_MOD_SHIFT 0x0001
#define GLFW_MOD_CONTROL 0x0002
#define GLFW_MOD_ALT 0x0004
#define GLFW_MOD_SUPER 0x0008
#define GLFW_MOD_CAPS_LOCK 0x0010
#define GLFW_MOD_NUM_LOCK 0x0020

#define GLFW_KEY_UNKNOWN -1
#define GLFW_KEY_LAST 348
#define GLFW_MOUSE_BUTTON_LAST 7
#define GLFW_STICKY 3

typedef struct GLFWvidmode {
  int width, height, redBits, greenBits, blueBits, refreshRate;
} GLFWvidmode;

typedef struct GLFWgammaramp {
  unsigned short *red, *green, *blue;
  unsigned int size;
} GLFWgammaramp;

typedef struct GLFWimage {
  int width, height;
  unsigned char *pixels;
} GLFWimage;

typedef struct GLFWgamepadstate {
  unsigned char buttons[15];
  float axes[6];
} GLFWgamepadstate;

typedef struct monitor monitor;
typedef struct window window;
typedef void (*glfw_proc)(void);
typedef void (*error_fn)(int, const char *);
typedef void (*monitor_fn)(monitor *, int);
typedef void (*joystick_fn)(int, int);
typedef void (*window_pos_fn)(window *, int, int);
typedef void (*window_size_fn)(window *, int, int);
typedef void (*window_fn)(window *);
typedef void (*window_flag_fn)(window *, int);
typedef void (*window_scale_fn)(window *, float, float);
typedef void (*key_fn)(window *, int, int, int, int);
typedef void (*char_fn)(window *, unsigned int);
typedef void (*char_mods_fn)(window *, unsigned int, int);
typedef void (*button_fn)(window *, int, int, int);
typedef void (*cursor_fn)(window *, double, double);
typedef void (*drop_fn)(window *, int, const char **);
typedef void (*preedit_fn)(window *, int, unsigned int *, int, int *, int, int);
typedef void (*preedit_candidate_fn)(window *, int, int, int, int);

// ---------------------------------------------------------------------------------------
// State. The game uses GLFW from its main thread; everything here lives on that thread.

struct monitor {
  void *user;
  GLFWvidmode mode;
};

struct window {
  char *title;
  void *user;
  int should_close;
  int focused;
  int width, height;
  // The size the game was last told, or asked for itself: it learns the screen's size
  // only from the size callbacks, so it is told whenever the two differ.
  int told_width, told_height;
  // Polls left that repeat the window size callback after the game was told a size, in
  // an LWJGL 2 game only: LWJGL 2's layer (lwjglx) keeps a resize for one Display.update,
  // and OptiFine 1.12.2 calls Display.update once more while it starts, without the size
  // check that follows the game's own, so the one telling was lost and it drew 854 by
  // 480 in a corner. Minecraft 1.12 resizes only when the size it reads changed, so a
  // repeat costs nothing there.
  int retell;
  // The cursor: absolute on the screen, or free-running while the game hides it.
  int cursor_mode;
  double cursor_x, cursor_y;
  int touching;
  double touch_x, touch_y;
  int mods;
  unsigned char keys[GLFW_KEY_LAST + 1];
  unsigned char buttons[GLFW_MOUSE_BUTTON_LAST + 1];
  int sticky_keys, sticky_buttons, lock_key_mods;
  // EGL, on the activity's window or, while there is none, a 1x1 pbuffer.
  EGLSurface surface;
  EGLContext context;
  int vulkan;  // no EGL at all: it would hold the window against the swapchain
  ANativeWindow *native;
  uint32_t generation;
  // The last change of the screen's window that the log told, and whether it told any.
  uint32_t generation_said;
  int window_said;
  int swap_interval;
  int surface_failed;
  int swap_failed_logged;
  struct {
    window_pos_fn pos;
    window_size_fn size, framebuffer;
    window_fn close, refresh;
    window_flag_fn focus, iconify, maximize;
    window_scale_fn scale;
    key_fn key;
    char_fn character;
    char_mods_fn char_mods;
    button_fn button;
    cursor_fn cursor, scroll;
    window_flag_fn enter;
    drop_fn drop;
    preedit_fn preedit;
    window_fn ime_status;
    preedit_candidate_fn preedit_candidate;
  } on;
};

static struct {
  int ready;
  int error;
  error_fn on_error;
  monitor_fn on_monitor;
  joystick_fn on_joystick;
  monitor monitor;
  monitor *monitors[1];
  window *window;
  char *clipboard;
  int64_t time_base;
  void *egl;
  void *gl;  // the OpenGL library: the same as egl for MobileGlues
  int gl4es;  // OpenGL from gl4es on an OpenGL ES 2 context of the system's EGL
  int zink;  // desktop OpenGL from our Mesa's zink on Turnip, with Mesa's own EGL
  struct {
    int major, minor, profile;
    int vulkan;  // GLFW_CLIENT_API is GLFW_NO_API
  } hints;  // the OpenGL the game asks for: what zink makes; MobileGlues and gl4es ignore it
  struct {
    int major, minor, profile;
  } made;  // the OpenGL the window's context has
  int pause_hidden;  // the game waits in its frame while its screen is away
  int lwjgl2;        // LWJGL 2's layer (1.6 to 1.12): a size is told again (window.retell)
  EGLDisplay display;
  EGLConfig config;
} glfw = {.monitors = {&glfw.monitor}, .hints = {.major = 1}};

static __thread window *current;

// MobileGlues' EGL (it is the EGL library too).
static struct {
  PFNEGLGETDISPLAYPROC GetDisplay;
  PFNEGLINITIALIZEPROC Initialize;
  PFNEGLTERMINATEPROC Terminate;
  PFNEGLBINDAPIPROC BindAPI;
  PFNEGLCHOOSECONFIGPROC ChooseConfig;
  PFNEGLGETCONFIGATTRIBPROC GetConfigAttrib;
  PFNEGLCREATEWINDOWSURFACEPROC CreateWindowSurface;
  PFNEGLCREATEPBUFFERSURFACEPROC CreatePbufferSurface;
  PFNEGLDESTROYSURFACEPROC DestroySurface;
  PFNEGLCREATECONTEXTPROC CreateContext;
  PFNEGLDESTROYCONTEXTPROC DestroyContext;
  PFNEGLMAKECURRENTPROC MakeCurrent;
  PFNEGLSWAPBUFFERSPROC SwapBuffers;
  PFNEGLSWAPINTERVALPROC SwapInterval;
  PFNEGLQUERYSURFACEPROC QuerySurface;
  PFNEGLGETERRORPROC GetError;
  PFNEGLGETPROCADDRESSPROC GetProcAddress;
  void *(*glx_get_proc_address)(const char *);
} egl;

static void error(int code, const char *description) {
  glfw.error = code;
  if (glfw.on_error != NULL) glfw.on_error(code, description);
}

static int64_t now_ns(void) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  return (int64_t)now.tv_sec * 1000000000 + now.tv_nsec;
}

static char *copy_text(const char *text, size_t limit) {
  if (text == NULL) return NULL;
  size_t length = strnlen(text, limit);
  // Cut at a whole UTF-8 character, never inside one.
  if (length == limit) {
    while (length > 0 && ((unsigned char)text[length] & 0xC0) == 0x80) length--;
  }
  char *copy = malloc(length + 1);
  if (copy == NULL) return NULL;
  memcpy(copy, text, length);
  copy[length] = '\0';
  return copy;
}

// ---------------------------------------------------------------------------------------
// Keys: Android's key codes to GLFW's.

static int glfw_key(int code) {
  if (code >= 29 && code <= 54) return 'A' + (code - 29);   // KEYCODE_A..Z
  if (code >= 7 && code <= 16) return '0' + (code - 7);     // KEYCODE_0..9
  if (code >= 131 && code <= 142) return 290 + (code - 131);  // F1..F12
  if (code >= 144 && code <= 153) return 320 + (code - 144);  // NUMPAD_0..9
  switch (code) {
    case 4: return 256;    // BACK: Escape, which opens the game's menu
    case 111: return 256;  // ESCAPE
    case 66: return 257;   // ENTER
    case 61: return 258;   // TAB
    case 67: return 259;   // DEL: backspace
    case 124: return 260;  // INSERT
    case 112: return 261;  // FORWARD_DEL
    case 22: return 262;   // DPAD_RIGHT
    case 21: return 263;   // DPAD_LEFT
    case 20: return 264;   // DPAD_DOWN
    case 19: return 265;   // DPAD_UP
    case 92: return 266;   // PAGE_UP
    case 93: return 267;   // PAGE_DOWN
    case 122: return 268;  // MOVE_HOME
    case 123: return 269;  // MOVE_END
    case 115: return 280;  // CAPS_LOCK
    case 116: return 281;  // SCROLL_LOCK
    case 143: return 282;  // NUM_LOCK
    case 120: return 283;  // SYSRQ: print screen
    case 121: return 284;  // BREAK: pause
    case 62: return 32;    // SPACE
    case 75: return 39;    // APOSTROPHE
    case 55: return 44;    // COMMA
    case 69: return 45;    // MINUS
    case 56: return 46;    // PERIOD
    case 76: return 47;    // SLASH
    case 74: return 59;    // SEMICOLON
    case 70: return 61;    // EQUALS
    case 71: return 91;    // LEFT_BRACKET
    case 73: return 92;    // BACKSLASH
    case 72: return 93;    // RIGHT_BRACKET
    case 68: return 96;    // GRAVE
    case 158: return 330;  // NUMPAD_DOT
    case 154: return 331;  // NUMPAD_DIVIDE
    case 155: return 332;  // NUMPAD_MULTIPLY
    case 156: return 333;  // NUMPAD_SUBTRACT
    case 157: return 334;  // NUMPAD_ADD
    case 160: return 335;  // NUMPAD_ENTER
    case 161: return 336;  // NUMPAD_EQUALS
    case 59: return 340;   // SHIFT_LEFT
    case 113: return 341;  // CTRL_LEFT
    case 57: return 342;   // ALT_LEFT
    case 117: return 343;  // META_LEFT
    case 60: return 344;   // SHIFT_RIGHT
    case 114: return 345;  // CTRL_RIGHT
    case 58: return 346;   // ALT_RIGHT
    case 118: return 347;  // META_RIGHT
    case 82: return 348;   // MENU
    default: return GLFW_KEY_UNKNOWN;
  }
}

static int glfw_mods(int meta) {
  int mods = 0;
  if (meta & 0x1) mods |= GLFW_MOD_SHIFT;
  if (meta & 0x2) mods |= GLFW_MOD_ALT;
  if (meta & 0x1000) mods |= GLFW_MOD_CONTROL;
  if (meta & 0x10000) mods |= GLFW_MOD_SUPER;
  if (meta & 0x100000) mods |= GLFW_MOD_CAPS_LOCK;
  if (meta & 0x200000) mods |= GLFW_MOD_NUM_LOCK;
  return mods;
}

// ---------------------------------------------------------------------------------------
// EGL.

static void *mg_symbol(const char *name) { return glfw.egl ? dlsym(glfw.egl, name) : NULL; }

// A library of the app's own library folder, where this one is, by its bare name.
static int beside(char *path, size_t size, const char *name) {
  Dl_info info;
  if (dladdr((void *)beside, &info) == 0 || info.dli_fname == NULL) return 0;
  const char *slash = strrchr(info.dli_fname, '/');
  if (slash == NULL) return 0;
  size_t folder = (size_t)(slash - info.dli_fname);
  if (folder + 1 + strlen(name) + 1 > size) return 0;
  memcpy(path, info.dli_fname, folder);
  path[folder] = '/';
  strcpy(path + folder + 1, name);
  return 1;
}

// A file of our Mesa's folder (LAUNCHER_MESA, set by the game screen from the folder the
// core checked file by file for this game: src-tauri/src/phone_mesa.rs).
static int in_mesa(char *path, size_t size, const char *name) {
  const char *dir = getenv("LAUNCHER_MESA");
  if (dir == NULL || dir[0] != '/' || strstr(dir, "/..") != NULL) return 0;
  int written = snprintf(path, size, "%s/%s", dir, name);
  return written > 0 && (size_t)written < size;
}

// Our Mesa for zink (stage 8), from the app's
// files rather than its library folder: Android finds a library's dependencies by name in
// the library folder only, so each is loaded by its full path first, in the order they
// need each other, and Mesa's EGL then finds them loaded by name. The C++ library is
// taken from the app when the game already has one. Mesa takes its driver and how it
// starts from the environment, which the game host emptied of anything else of Mesa's
// and Vulkan's: the Vulkan driver zink loads is always ours.
static void *load_mesa(void) {
  static const char *const order[] = {"libc++_shared.so", "libhardware.so", "libgallium_dri.so"};
  char path[PATH_MAX];
  // Turnip draws straight to memory, not tile by tile: on the lab's Adreno 720 only the
  // first tile of a frame arrived (black or striped but for a corner). A lab try alone asks
  // for the tiles, to compare the two on other chips.
  const char *tiles = getenv("LAUNCHER_ZINK_TILES");
  int in_tiles = tiles != NULL && strcmp(tiles, "1") == 0;
  if (!in_mesa(path, sizeof path, "libvulkan_freedreno.so") ||
      setenv("ZINK_ICD_PATH", path, 1) != 0 ||
      setenv("MESA_LOADER_DRIVER_OVERRIDE", "zink", 1) != 0 ||
      setenv("MESA_ANDROID_ZINK_NO_DRM", "1", 1) != 0 ||
      (in_tiles ? unsetenv("TU_DEBUG") : setenv("TU_DEBUG", "sysmem", 1)) != 0) {
    return NULL;
  }
  for (size_t i = 0; i < sizeof order / sizeof order[0]; i++) {
    if (i == 0 && dlopen(order[i], RTLD_NOW | RTLD_NOLOAD) != NULL) continue;
    if (!in_mesa(path, sizeof path, order[i]) || dlopen(path, RTLD_NOW | RTLD_GLOBAL) == NULL) {
      LOG_ERROR("zink: %s does not load", order[i]);
      return NULL;
    }
  }
  if (!in_mesa(path, sizeof path, "libEGL_mesa.so")) return NULL;
  void *mesa = dlopen(path, RTLD_NOW | RTLD_LOCAL);
  if (mesa == NULL) LOG_ERROR("zink: libEGL_mesa.so does not load");
  return mesa;
}

// After a load that failed half way: nothing of it stays, so the next call starts over
// instead of taking a half-loaded EGL for a loaded one.
static int egl_failed(void) {
  if (glfw.gl != NULL) dlclose(glfw.gl);
  if (glfw.egl != NULL) dlclose(glfw.egl);
  glfw.gl = NULL;
  glfw.egl = NULL;
  memset(&egl, 0, sizeof egl);
  return 0;
}

// What the game screen set for this game.
static void read_settings(void) {
  const char *gl = getenv("LAUNCHER_GL");
  glfw.gl4es = gl != NULL && strcmp(gl, "gl4es") == 0;
  glfw.zink = gl != NULL && strcmp(gl, "zink") == 0;
  const char *hidden = getenv("LAUNCHER_HIDDEN");
  glfw.pause_hidden = hidden != NULL && strcmp(hidden, "pause") == 0;
  const char *lwjgl2 = getenv("LAUNCHER_LWJGL2");
  glfw.lwjgl2 = lwjgl2 != NULL && strcmp(lwjgl2, "1") == 0;
}

// At the first OpenGL window, never for a game on Vulkan: it needs none of this.
static int load_egl(void) {
  if (glfw.egl != NULL) return 1;
  // The game's OpenGL sits beside this library, in the app's own library folder:
  // MobileGlues, which is its own EGL too; for the versions before 1.17 gl4es, whose
  // context is the system's EGL; or on Adreno, by the installation's choice, our Mesa's
  // zink, with Mesa's own EGL (LAUNCHER_GL).
  char path[PATH_MAX];
  if (glfw.zink) {
    glfw.egl = load_mesa();
    if (glfw.egl == NULL || !beside(path, sizeof path, "libzink.so")) return egl_failed();
  } else {
    if (!beside(path, sizeof path, glfw.gl4es ? "libgl4es.so" : "libmobileglues.so")) return egl_failed();
    glfw.egl = glfw.gl4es ? dlopen("libEGL.so", RTLD_NOW | RTLD_LOCAL)
                          : dlopen(path, RTLD_NOW | RTLD_LOCAL);
  }
  if (glfw.egl == NULL) return egl_failed();
  glfw.gl = dlopen(path, RTLD_NOW | RTLD_LOCAL);
  if (glfw.gl == NULL) return egl_failed();
#define LOAD(field, name)                                  \
  if ((*(void **)&egl.field = mg_symbol(name)) == NULL) return egl_failed()
  LOAD(GetDisplay, "eglGetDisplay");
  LOAD(Initialize, "eglInitialize");
  LOAD(Terminate, "eglTerminate");
  LOAD(BindAPI, "eglBindAPI");
  LOAD(ChooseConfig, "eglChooseConfig");
  LOAD(GetConfigAttrib, "eglGetConfigAttrib");
  LOAD(CreateWindowSurface, "eglCreateWindowSurface");
  LOAD(CreatePbufferSurface, "eglCreatePbufferSurface");
  LOAD(DestroySurface, "eglDestroySurface");
  LOAD(CreateContext, "eglCreateContext");
  LOAD(DestroyContext, "eglDestroyContext");
  LOAD(MakeCurrent, "eglMakeCurrent");
  LOAD(SwapBuffers, "eglSwapBuffers");
  LOAD(SwapInterval, "eglSwapInterval");
  LOAD(QuerySurface, "eglQuerySurface");
  LOAD(GetError, "eglGetError");
  LOAD(GetProcAddress, "eglGetProcAddress");
#undef LOAD
  *(void **)&egl.glx_get_proc_address = dlsym(glfw.gl, "glXGetProcAddress");
  return 1;
}

static int pick_egl_config(EGLDisplay display, const EGLint *attribs, EGLConfig *out) {
  EGLConfig configs[64];
  EGLint count = 0;
  if (!egl.ChooseConfig(display, attribs, configs, 64, &count) || count < 1) return 0;
  int best_index = -1;
  int best_score = INT_MIN;
  EGLint best_id = 0, best_r = 0, best_g = 0, best_b = 0, best_a = 0, best_d = 0, best_s = 0;
  EGLint best_vis = 0, best_cav = 0;
  for (EGLint i = 0; i < count; i++) {
    EGLint cav = EGL_NONE, vis = 0, r = 0, g = 0, b = 0, a = 0, d = 0, s = 0, samples = 0, id = 0;
    egl.GetConfigAttrib(display, configs[i], EGL_CONFIG_CAVEAT, &cav);
    egl.GetConfigAttrib(display, configs[i], EGL_NATIVE_VISUAL_ID, &vis);
    egl.GetConfigAttrib(display, configs[i], EGL_RED_SIZE, &r);
    egl.GetConfigAttrib(display, configs[i], EGL_GREEN_SIZE, &g);
    egl.GetConfigAttrib(display, configs[i], EGL_BLUE_SIZE, &b);
    egl.GetConfigAttrib(display, configs[i], EGL_ALPHA_SIZE, &a);
    egl.GetConfigAttrib(display, configs[i], EGL_DEPTH_SIZE, &d);
    egl.GetConfigAttrib(display, configs[i], EGL_STENCIL_SIZE, &s);
    egl.GetConfigAttrib(display, configs[i], EGL_SAMPLES, &samples);
    egl.GetConfigAttrib(display, configs[i], EGL_CONFIG_ID, &id);
    int score = d + s;
    if (cav == EGL_NONE) score += 1000;
    if (vis > 0) score += 500;
    // WINDOW_FORMAT_RGBA_8888 (1) matches SurfaceHolder RGBA_8888 without driver conversion.
    if (vis == WINDOW_FORMAT_RGBA_8888) score += 100;
    if (r == 8 && g == 8 && b == 8 && a == 8) score += 200;
    if (samples == 0) score += 100;
    if (score > best_score) {
      best_score = score;
      best_index = i;
      best_id = id;
      best_r = r;
      best_g = g;
      best_b = b;
      best_a = a;
      best_d = d;
      best_s = s;
      best_vis = vis;
      best_cav = cav;
    }
  }
  if (best_index < 0) return 0;
  *out = configs[best_index];
  __android_log_print(
      ANDROID_LOG_INFO, "game",
      "glfw: egl config id=%d rgba=%d%d%d%d depth=%d stencil=%d visual=%d caveat=0x%x (of %d)",
      best_id, best_r, best_g, best_b, best_a, best_d, best_s, best_vis, best_cav, count);
  fprintf(
      stderr,
      "glfw: egl config id=%d rgba=%d%d%d%d depth=%d stencil=%d visual=%d caveat=0x%x (of %d)\n",
      best_id, best_r, best_g, best_b, best_a, best_d, best_s, best_vis, best_cav, count);
  fflush(stderr);
  return 1;
}

static int start_egl(void) {
  if (glfw.display != EGL_NO_DISPLAY) return 1;
  EGLDisplay display = egl.GetDisplay(EGL_DEFAULT_DISPLAY);
  if (display == EGL_NO_DISPLAY || !egl.Initialize(display, NULL, NULL)) {
    EGLint err = egl.GetError();
    LOG_ERROR("glfw: eglInitialize failed: 0x%x", err);
    fprintf(stderr, "glfw: eglInitialize failed: 0x%x\n", err);
    fflush(stderr);
    return 0;
  }
  if (!egl.BindAPI(glfw.zink ? EGL_OPENGL_API : EGL_OPENGL_ES_API)) return 0;
  // Desktop OpenGL for zink, ES 2 for gl4es, else OpenGL ES 3 (EGL_OPENGL_ES3_BIT).
  const EGLint renderable =
      glfw.zink ? EGL_OPENGL_BIT : (glfw.gl4es ? EGL_OPENGL_ES2_BIT : 0x40);
  const EGLint with_stencil[] = {EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT,
                                 EGL_RENDERABLE_TYPE, renderable,
                                 EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8, EGL_BLUE_SIZE, 8,
                                 EGL_ALPHA_SIZE, 8, EGL_DEPTH_SIZE, 24, EGL_STENCIL_SIZE, 8,
                                 EGL_NONE};
  const EGLint depth24[] = {EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT,
                            EGL_RENDERABLE_TYPE, renderable, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8,
                            EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_DEPTH_SIZE, 24, EGL_NONE};
  const EGLint depth16[] = {EGL_SURFACE_TYPE, EGL_WINDOW_BIT | EGL_PBUFFER_BIT,
                            EGL_RENDERABLE_TYPE, renderable, EGL_RED_SIZE, 8, EGL_GREEN_SIZE, 8,
                            EGL_BLUE_SIZE, 8, EGL_ALPHA_SIZE, 8, EGL_DEPTH_SIZE, 16, EGL_NONE};
  if (!pick_egl_config(display, with_stencil, &glfw.config) &&
      !pick_egl_config(display, depth24, &glfw.config) &&
      !pick_egl_config(display, depth16, &glfw.config)) {
    EGLint err = egl.GetError();
    LOG_ERROR("glfw: eglChooseConfig failed: 0x%x (renderable=0x%x)", err, renderable);
    fprintf(stderr, "glfw: eglChooseConfig failed: 0x%x (renderable=0x%x)\n", err, renderable);
    fflush(stderr);
    return 0;
  }
  glfw.display = display;
  return 1;
}

#define RETELL_POLLS 120

// Tells the game the window's size when it believes another one: the size it asked for
// at creation (854 by 480, say) while the window is the whole screen, or a size it set
// since. A game that sets its callbacks after creating the window (LWJGL 2's Display,
// Minecraft) would otherwise keep the asked size and put every tap in the wrong place.
static void tell_size(window *w) {
  if (w->width <= 0 || w->height <= 0) return;
  if (w->told_width == w->width && w->told_height == w->height) return;
  if (w->on.size == NULL && w->on.framebuffer == NULL) return;
  // Numbers only, for the phone lab: where the game's picture goes on the screen.
  __android_log_print(ANDROID_LOG_INFO, "game", "glfw: size %d %d told, it believed %d %d",
                      w->width, w->height, w->told_width, w->told_height);
  w->told_width = w->width;
  w->told_height = w->height;
  w->retell = glfw.lwjgl2 ? RETELL_POLLS : 0;
  if (w->on.size != NULL) w->on.size(w, w->width, w->height);
  if (w->on.framebuffer != NULL) w->on.framebuffer(w, w->width, w->height);
}

// The window size callback again, for the polls after a telling (window.retell).
static void retell_size(window *w) {
  if (w->retell <= 0) return;
  w->retell--;
  if (w->on.size != NULL && w->width > 0 && w->height > 0) w->on.size(w, w->width, w->height);
}

static void query_size(window *w) {
  EGLint width = 0, height = 0;
  if (w->native != NULL && egl.QuerySurface(glfw.display, w->surface, EGL_WIDTH, &width) &&
      egl.QuerySurface(glfw.display, w->surface, EGL_HEIGHT, &height) && width > 0 &&
      height > 0) {
    if (width != w->width || height != w->height) {
      w->width = width;
      w->height = height;
      glfw.monitor.mode.width = width;
      glfw.monitor.mode.height = height;
    }
  }
  tell_size(w);
}

// Numbers only, once for each change of the screen's window, into the game's output (which
// a report carries, and Android's log shows): whether the game draws on the window or not.
static void say_window(window *w) {
  if (w->window_said && w->generation == w->generation_said) return;
  w->window_said = 1;
  w->generation_said = w->generation;
  fprintf(stderr, "glfw: window %d at change %u, %d %d\n", w->native != NULL, w->generation,
          w->width, w->height);
  fflush(stderr);
}

// A Vulkan window's size: its surface follows the activity's window by itself.
static void follow_vulkan_window(window *w) {
  uint32_t generation = gamehost_window_generation();
  if (generation == w->generation) return;
  gamehost_window_release(w->native);
  w->generation = generation;
  w->native = gamehost_window_wait(0);
  if (w->native != NULL) {
    int width = ANativeWindow_getWidth(w->native);
    int height = ANativeWindow_getHeight(w->native);
    if (width > 0 && height > 0) {
      w->width = width;
      w->height = height;
      glfw.monitor.mode.width = width;
      glfw.monitor.mode.height = height;
    }
  }
  tell_size(w);
  say_window(w);
}

// The surface on whatever window the activity has now: called on the context's thread.
static void follow_window(window *w) {
  if (w->vulkan) {
    follow_vulkan_window(w);
    return;
  }
  uint32_t generation = gamehost_window_generation();
  if (w->surface != EGL_NO_SURFACE && generation == w->generation) return;
  int was_current = current == w;
  if (was_current) egl.MakeCurrent(glfw.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
  if (w->surface != EGL_NO_SURFACE) egl.DestroySurface(glfw.display, w->surface);
  w->surface = EGL_NO_SURFACE;
  w->surface_failed = 0;
  gamehost_window_release(w->native);
  w->generation = generation;
  w->native = gamehost_window_wait(0);
  if (w->native != NULL) {
    EGLint format = 0;
    int nw = ANativeWindow_getWidth(w->native);
    int nh = ANativeWindow_getHeight(w->native);
    if (egl.GetConfigAttrib(glfw.display, glfw.config, EGL_NATIVE_VISUAL_ID, &format) &&
        format > 0) {
      ANativeWindow_setBuffersGeometry(w->native, nw > 0 ? nw : 0, nh > 0 ? nh : 0, format);
    }
    w->surface = egl.CreateWindowSurface(glfw.display, glfw.config, w->native, NULL);
    if (w->surface == EGL_NO_SURFACE) {
      EGLint err = egl.GetError();
      LOG_ERROR("glfw: eglCreateWindowSurface failed: 0x%x (format=%d size=%dx%d)", err, format,
                nw, nh);
      fprintf(stderr, "glfw: eglCreateWindowSurface failed: 0x%x (format=%d size=%dx%d)\n", err,
              format, nw, nh);
      fflush(stderr);
      // Retry once with native buffer size in case the driver rejected scaled dimensions.
      ANativeWindow_setBuffersGeometry(w->native, 0, 0, format > 0 ? format : 0);
      w->surface = egl.CreateWindowSurface(glfw.display, glfw.config, w->native, NULL);
      if (w->surface == EGL_NO_SURFACE) {
        EGLint retry_err = egl.GetError();
        LOG_ERROR("glfw: eglCreateWindowSurface retry failed: 0x%x", retry_err);
        fprintf(stderr, "glfw: eglCreateWindowSurface retry failed: 0x%x\n", retry_err);
        fflush(stderr);
        w->surface_failed = 1;
      }
    }
  }
  if (w->surface == EGL_NO_SURFACE) {
    // No screen now (the game is in the background, or window surface creation failed):
    // a stand-in keeps the context usable until a new surface arrives.
    gamehost_window_release(w->native);
    w->native = NULL;
    const EGLint one[] = {EGL_WIDTH, 1, EGL_HEIGHT, 1, EGL_NONE};
    w->surface = egl.CreatePbufferSurface(glfw.display, glfw.config, one);
  }
  if (was_current) {
    egl.MakeCurrent(glfw.display, w->surface, w->surface, w->context);
    egl.SwapInterval(glfw.display, w->swap_interval);
  }
  query_size(w);
  say_window(w);
  if (w->on.refresh != NULL && w->native != NULL) w->on.refresh(w);
}

// ---------------------------------------------------------------------------------------
// Initialisation, version, errors, time.

EXPORT int glfwInit(void) {
  if (glfw.ready) return GLFW_TRUE;
  read_settings();
  // The screen's size for the monitor: the activity's window, which is there by now.
  GLFWvidmode mode = {1920, 1080, 8, 8, 8, gamehost_refresh_rate()};
  ANativeWindow *native = gamehost_window_wait(10);
  if (native != NULL) {
    if (ANativeWindow_getWidth(native) > 0) mode.width = ANativeWindow_getWidth(native);
    if (ANativeWindow_getHeight(native) > 0) mode.height = ANativeWindow_getHeight(native);
    gamehost_window_release(native);
  }
  glfw.monitor.mode = mode;
  glfw.display = EGL_NO_DISPLAY;
  glfw.time_base = now_ns();
  glfw.ready = 1;
  return GLFW_TRUE;
}

EXPORT void glfwTerminate(void) {
  if (glfw.window != NULL) {
    window *w = glfw.window;
    if (current == w) current = NULL;
    if (!w->vulkan) {
      egl.MakeCurrent(glfw.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
      egl.DestroySurface(glfw.display, w->surface);
      egl.DestroyContext(glfw.display, w->context);
    }
    gamehost_window_release(w->native);
    free(w->title);
    free(w);
    glfw.window = NULL;
  }
  free(glfw.clipboard);
  glfw.clipboard = NULL;
  glfw.ready = 0;
}

EXPORT void glfwInitHint(int hint, int value) { (void)hint, (void)value; }
EXPORT void glfwInitAllocator(const void *allocator) { (void)allocator; }

EXPORT void glfwGetVersion(int *major, int *minor, int *rev) {
  if (major) *major = 3;
  if (minor) *minor = 4;
  if (rev) *rev = 0;
}

EXPORT const char *glfwGetVersionString(void) { return "3.4.0 Android EGL (launcher stand-in)"; }

EXPORT int glfwGetError(const char **description) {
  if (description) *description = NULL;
  int code = glfw.error;
  glfw.error = 0;
  return code;
}

EXPORT error_fn glfwSetErrorCallback(error_fn callback) {
  error_fn previous = glfw.on_error;
  glfw.on_error = callback;
  return previous;
}

EXPORT int glfwGetPlatform(void) { return GLFW_PLATFORM_NULL; }
EXPORT int glfwPlatformSupported(int platform) { return platform == GLFW_PLATFORM_NULL; }

EXPORT double glfwGetTime(void) { return (double)(now_ns() - glfw.time_base) / 1e9; }

EXPORT void glfwSetTime(double time) {
  if (time >= 0 && time < 18446744073.0) glfw.time_base = now_ns() - (int64_t)(time * 1e9);
}

// In milliseconds: lwjglx, the LWJGL 2 of 1.6 to 1.12, reads the timer value as Sys.getTime
// and says its resolution is 1000 ticks a second, as Pojav's GLFW counts. Nanoseconds there
// made the game's clock a million times too fast and its frame limiter's sum overflow:
// 1.12 spun on its first title frame. The frequency says so to everyone else.
EXPORT uint64_t glfwGetTimerValue(void) { return (uint64_t)(now_ns() / 1000000); }
EXPORT uint64_t glfwGetTimerFrequency(void) { return 1000u; }

// ---------------------------------------------------------------------------------------
// The monitor: the phone's screen.

EXPORT monitor **glfwGetMonitors(int *count) {
  if (count) *count = glfw.ready ? 1 : 0;
  return glfw.ready ? glfw.monitors : NULL;
}

EXPORT monitor *glfwGetPrimaryMonitor(void) { return glfw.ready ? &glfw.monitor : NULL; }

EXPORT void glfwGetMonitorPos(monitor *m, int *x, int *y) {
  (void)m;
  if (x) *x = 0;
  if (y) *y = 0;
}

EXPORT void glfwGetMonitorWorkarea(monitor *m, int *x, int *y, int *width, int *height) {
  if (x) *x = 0;
  if (y) *y = 0;
  if (width) *width = m ? m->mode.width : 0;
  if (height) *height = m ? m->mode.height : 0;
}

EXPORT void glfwGetMonitorPhysicalSize(monitor *m, int *width_mm, int *height_mm) {
  (void)m;
  if (width_mm) *width_mm = 0;
  if (height_mm) *height_mm = 0;
}

EXPORT void glfwGetMonitorContentScale(monitor *m, float *x, float *y) {
  (void)m;
  if (x) *x = 1.0f;
  if (y) *y = 1.0f;
}

EXPORT const char *glfwGetMonitorName(monitor *m) { return m ? "Screen" : NULL; }

EXPORT void glfwSetMonitorUserPointer(monitor *m, void *pointer) {
  if (m) m->user = pointer;
}

EXPORT void *glfwGetMonitorUserPointer(monitor *m) { return m ? m->user : NULL; }

EXPORT monitor_fn glfwSetMonitorCallback(monitor_fn callback) {
  monitor_fn previous = glfw.on_monitor;
  glfw.on_monitor = callback;
  return previous;
}

// The screen's mode at the refresh rate the game screen asked Android for.
static const GLFWvidmode *mode_now(monitor *m) {
  if (m == NULL) return NULL;
  m->mode.refreshRate = gamehost_refresh_rate();
  return &m->mode;
}

EXPORT const GLFWvidmode *glfwGetVideoModes(monitor *m, int *count) {
  if (count) *count = m ? 1 : 0;
  return mode_now(m);
}

EXPORT const GLFWvidmode *glfwGetVideoMode(monitor *m) { return mode_now(m); }

EXPORT void glfwSetGamma(monitor *m, float gamma) {
  (void)m, (void)gamma;
  error(GLFW_FEATURE_UNAVAILABLE, "no gamma on this screen");
}

EXPORT const GLFWgammaramp *glfwGetGammaRamp(monitor *m) {
  (void)m;
  error(GLFW_FEATURE_UNAVAILABLE, "no gamma on this screen");
  return NULL;
}

EXPORT void glfwSetGammaRamp(monitor *m, const GLFWgammaramp *ramp) {
  (void)m, (void)ramp;
  error(GLFW_FEATURE_UNAVAILABLE, "no gamma on this screen");
}

// ---------------------------------------------------------------------------------------
// The window and its context.

EXPORT void glfwDefaultWindowHints(void) {
  glfw.hints.major = 1;
  glfw.hints.minor = 0;
  glfw.hints.profile = 0;
  glfw.hints.vulkan = 0;
}

EXPORT void glfwWindowHint(int hint, int value) {
  switch (hint) {
    case GLFW_CONTEXT_VERSION_MAJOR: glfw.hints.major = value; break;
    case GLFW_CONTEXT_VERSION_MINOR: glfw.hints.minor = value; break;
    case GLFW_OPENGL_PROFILE: glfw.hints.profile = value; break;
    case GLFW_CLIENT_API: glfw.hints.vulkan = value == GLFW_NO_API; break;
    default: break;
  }
}

// The launcher's line on the game's own output (src-tauri/src/phone_mesa.rs, CONTEXT_LINE),
// once a game: fixed words and the version made.
static void told_zink(void) {
  static int told;
  if (told) return;
  told = 1;
  printf("gamehost: zink context OpenGL %d.%d %s\n", glfw.made.major, glfw.made.minor,
         glfw.made.profile == GLFW_OPENGL_CORE_PROFILE ? "core" : "compatibility");
  fflush(stdout);
}

// zink's context: OpenGL 4.6, the newest zink gives, so shaders find all they look for,
// in the profile the game asks for. Versions that ask for a core profile (1.17 and later)
// get a core one, the others the compatibility profile with the old fixed pipeline. If
// the driver cannot give 4.6, exactly the version the game asked for.
static EGLContext zink_context(void) {
  int core = glfw.hints.profile == GLFW_OPENGL_CORE_PROFILE;
  EGLint profile = core ? EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT
                        : EGL_CONTEXT_OPENGL_COMPATIBILITY_PROFILE_BIT;
  const EGLint newest[] = {EGL_CONTEXT_MAJOR_VERSION, 4, EGL_CONTEXT_MINOR_VERSION, 6,
                           EGL_CONTEXT_OPENGL_PROFILE_MASK, profile, EGL_NONE};
  EGLContext context = egl.CreateContext(glfw.display, glfw.config, EGL_NO_CONTEXT, newest);
  if (context != EGL_NO_CONTEXT) {
    glfw.made.major = 4;
    glfw.made.minor = 6;
    glfw.made.profile = core ? GLFW_OPENGL_CORE_PROFILE : GLFW_OPENGL_COMPAT_PROFILE;
    told_zink();
    return context;
  }
  int major = glfw.hints.major, minor = glfw.hints.minor;
  if (major < 1 || major > 4 || minor < 0 || minor > 6) major = 1, minor = 0;
  const EGLint asked[] = {EGL_CONTEXT_MAJOR_VERSION, major, EGL_CONTEXT_MINOR_VERSION, minor,
                          EGL_CONTEXT_OPENGL_PROFILE_MASK, profile, EGL_NONE};
  context = egl.CreateContext(glfw.display, glfw.config, EGL_NO_CONTEXT, asked);
  if (context != EGL_NO_CONTEXT) {
    glfw.made.major = major;
    glfw.made.minor = minor;
    glfw.made.profile = core ? GLFW_OPENGL_CORE_PROFILE : GLFW_OPENGL_COMPAT_PROFILE;
    told_zink();
  }
  return context;
}
EXPORT void glfwWindowHintString(int hint, const char *value) { (void)hint, (void)value; }

EXPORT window *glfwCreateWindow(int width, int height, const char *title, monitor *m,
                                window *share) {
  (void)m, (void)share;
  if (!glfw.ready) {
    error(GLFW_NOT_INITIALIZED, "GLFW is not initialized");
    return NULL;
  }
  if (glfw.window != NULL) {
    error(GLFW_PLATFORM_ERROR, "the phone has one game window");
    return NULL;
  }
  if (!glfw.hints.vulkan && !load_egl()) {
    error(GLFW_PLATFORM_ERROR, glfw.zink ? "zink does not load" : "MobileGlues does not load");
    return NULL;
  }
  if (!glfw.hints.vulkan && !start_egl()) {
    error(GLFW_API_UNAVAILABLE, "EGL does not start");
    return NULL;
  }
  window *w = calloc(1, sizeof *w);
  if (w == NULL) return NULL;
  w->title = copy_text(title ? title : "", 1024);
  w->told_width = width;
  w->told_height = height;
  w->focused = 1;
  w->cursor_mode = GLFW_CURSOR_NORMAL;
  w->swap_interval = 1;
  w->generation = gamehost_window_generation() - 1;  // follow_window takes the window now
  w->surface = EGL_NO_SURFACE;
  if (glfw.hints.vulkan) {
    w->vulkan = 1;
    w->context = EGL_NO_CONTEXT;
  } else if (glfw.zink) {
    w->context = zink_context();
  } else {
    // EGL_CONTEXT_CLIENT_VERSION: OpenGL ES 3 for MobileGlues, 2 for gl4es.
    const EGLint attributes[] = {0x3098, glfw.gl4es ? 2 : 3, EGL_NONE};
    w->context = egl.CreateContext(glfw.display, glfw.config, EGL_NO_CONTEXT, attributes);
  }
  if (!w->vulkan && w->context == EGL_NO_CONTEXT) {
    free(w->title);
    free(w);
    error(GLFW_VERSION_UNAVAILABLE, glfw.zink ? "no OpenGL context" : "no OpenGL ES context");
    return NULL;
  }
  // Until the window's own size is known, the screen's: a game started while its player is
  // in the launcher or another app has no window yet, and one told 0 by 0 makes its first
  // framebuffer of that size and crashes (1.16.5: GL_FRAMEBUFFER_INCOMPLETE_ATTACHMENT).
  w->width = glfw.monitor.mode.width;
  w->height = glfw.monitor.mode.height;
  glfw.window = w;
  follow_window(w);
  if (w->native == NULL) LOG_ERROR("glfw: the game's window has no screen yet");
  w->cursor_x = w->width / 2.0;
  w->cursor_y = w->height / 2.0;
  return w;
}

EXPORT void glfwDestroyWindow(window *w) {
  if (w == NULL || w != glfw.window) return;
  if (current == w) {
    egl.MakeCurrent(glfw.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    current = NULL;
  }
  if (!w->vulkan) {
    egl.DestroySurface(glfw.display, w->surface);
    egl.DestroyContext(glfw.display, w->context);
  }
  gamehost_window_release(w->native);
  gamehost_set_grabbed(0);
  free(w->title);
  free(w);
  glfw.window = NULL;
}

EXPORT int glfwWindowShouldClose(window *w) { return w ? w->should_close : GLFW_TRUE; }

EXPORT void glfwSetWindowShouldClose(window *w, int value) {
  if (w) w->should_close = value ? GLFW_TRUE : GLFW_FALSE;
}

EXPORT const char *glfwGetWindowTitle(window *w) { return w ? w->title : NULL; }

EXPORT void glfwSetWindowTitle(window *w, const char *title) {
  if (w == NULL) return;
  char *copy = copy_text(title ? title : "", 1024);
  if (copy == NULL) return;
  free(w->title);
  w->title = copy;
}

EXPORT void glfwSetWindowIcon(window *w, int count, const GLFWimage *images) {
  (void)w, (void)count, (void)images;
}

EXPORT void glfwGetWindowPos(window *w, int *x, int *y) {
  (void)w;
  if (x) *x = 0;
  if (y) *y = 0;
}

EXPORT void glfwSetWindowPos(window *w, int x, int y) { (void)w, (void)x, (void)y; }

EXPORT void glfwGetWindowSize(window *w, int *width, int *height) {
  if (width) *width = w ? w->width : 0;
  if (height) *height = w ? w->height : 0;
}

EXPORT void glfwSetWindowSizeLimits(window *w, int a, int b, int c, int d) {
  (void)w, (void)a, (void)b, (void)c, (void)d;
}

EXPORT void glfwSetWindowAspectRatio(window *w, int numer, int denom) {
  (void)w, (void)numer, (void)denom;
}

// The window is the screen: a size the game sets is not taken, and it is told the real
// one again at the next poll.
EXPORT void glfwSetWindowSize(window *w, int width, int height) {
  if (w == NULL) return;
  if (width != w->told_width || height != w->told_height) {
    __android_log_print(ANDROID_LOG_INFO, "game", "glfw: the game set %d %d", width, height);
  }
  w->told_width = width;
  w->told_height = height;
}

EXPORT void glfwGetFramebufferSize(window *w, int *width, int *height) {
  glfwGetWindowSize(w, width, height);
}

EXPORT void glfwGetWindowFrameSize(window *w, int *left, int *top, int *right, int *bottom) {
  (void)w;
  if (left) *left = 0;
  if (top) *top = 0;
  if (right) *right = 0;
  if (bottom) *bottom = 0;
}

EXPORT void glfwGetWindowContentScale(window *w, float *x, float *y) {
  (void)w;
  if (x) *x = 1.0f;
  if (y) *y = 1.0f;
}

EXPORT float glfwGetWindowOpacity(window *w) {
  (void)w;
  return 1.0f;
}

EXPORT void glfwSetWindowOpacity(window *w, float opacity) { (void)w, (void)opacity; }
EXPORT void glfwIconifyWindow(window *w) { (void)w; }
EXPORT void glfwRestoreWindow(window *w) { (void)w; }
EXPORT void glfwMaximizeWindow(window *w) { (void)w; }
EXPORT void glfwShowWindow(window *w) { (void)w; }
EXPORT void glfwHideWindow(window *w) { (void)w; }
EXPORT void glfwFocusWindow(window *w) { (void)w; }
EXPORT void glfwRequestWindowAttention(window *w) { (void)w; }

// The game is always full-screen on the phone, and switching does nothing.
EXPORT monitor *glfwGetWindowMonitor(window *w) {
  (void)w;
  return NULL;
}

EXPORT void glfwSetWindowMonitor(window *w, monitor *m, int x, int y, int width, int height,
                                 int refresh) {
  (void)w, (void)m, (void)x, (void)y, (void)width, (void)height, (void)refresh;
}

EXPORT int glfwGetWindowAttrib(window *w, int attribute) {
  if (w == NULL) return 0;
  switch (attribute) {
    case GLFW_FOCUSED: return w->focused;
    case GLFW_ICONIFIED: return w->native == NULL;
    case GLFW_VISIBLE: return GLFW_TRUE;
    case GLFW_HOVERED: return GLFW_TRUE;
    case GLFW_CLIENT_API: return w->vulkan ? GLFW_NO_API : GLFW_OPENGL_API;
    case GLFW_CONTEXT_CREATION_API: return GLFW_EGL_CONTEXT_API;
    case GLFW_CONTEXT_VERSION_MAJOR: return glfw.zink ? glfw.made.major : 3;
    case GLFW_CONTEXT_VERSION_MINOR: return glfw.zink ? glfw.made.minor : 2;
    case GLFW_OPENGL_FORWARD_COMPAT: return glfw.zink ? GLFW_FALSE : GLFW_TRUE;
    case GLFW_OPENGL_PROFILE: return glfw.zink ? glfw.made.profile : GLFW_OPENGL_CORE_PROFILE;
    default: return 0;
  }
}

EXPORT void glfwSetWindowAttrib(window *w, int attribute, int value) {
  (void)w, (void)attribute, (void)value;
}

EXPORT void glfwSetWindowUserPointer(window *w, void *pointer) {
  if (w) w->user = pointer;
}

EXPORT void *glfwGetWindowUserPointer(window *w) { return w ? w->user : NULL; }

// Each setter keeps the new callback and returns the one before it.
#define CALLBACK_SETTER(name, type, field)                \
  EXPORT type name(window *w, type callback) {            \
    if (w == NULL) return NULL;                           \
    type previous = w->on.field;                          \
    w->on.field = callback;                               \
    return previous;                                      \
  }
CALLBACK_SETTER(glfwSetWindowPosCallback, window_pos_fn, pos)
CALLBACK_SETTER(glfwSetWindowSizeCallback, window_size_fn, size)
CALLBACK_SETTER(glfwSetWindowCloseCallback, window_fn, close)
CALLBACK_SETTER(glfwSetWindowRefreshCallback, window_fn, refresh)
CALLBACK_SETTER(glfwSetWindowFocusCallback, window_flag_fn, focus)
CALLBACK_SETTER(glfwSetWindowIconifyCallback, window_flag_fn, iconify)
CALLBACK_SETTER(glfwSetWindowMaximizeCallback, window_flag_fn, maximize)
CALLBACK_SETTER(glfwSetFramebufferSizeCallback, window_size_fn, framebuffer)
CALLBACK_SETTER(glfwSetWindowContentScaleCallback, window_scale_fn, scale)
CALLBACK_SETTER(glfwSetKeyCallback, key_fn, key)
CALLBACK_SETTER(glfwSetCharCallback, char_fn, character)
CALLBACK_SETTER(glfwSetCharModsCallback, char_mods_fn, char_mods)
CALLBACK_SETTER(glfwSetPreeditCallback, preedit_fn, preedit)
CALLBACK_SETTER(glfwSetIMEStatusCallback, window_fn, ime_status)
CALLBACK_SETTER(glfwSetPreeditCandidateCallback, preedit_candidate_fn, preedit_candidate)
CALLBACK_SETTER(glfwSetMouseButtonCallback, button_fn, button)
CALLBACK_SETTER(glfwSetCursorPosCallback, cursor_fn, cursor)
CALLBACK_SETTER(glfwSetCursorEnterCallback, window_flag_fn, enter)
CALLBACK_SETTER(glfwSetScrollCallback, cursor_fn, scroll)
CALLBACK_SETTER(glfwSetDropCallback, drop_fn, drop)
#undef CALLBACK_SETTER

EXPORT void glfwMakeContextCurrent(window *w) {
  if (w == NULL) {
    if (current != NULL) {
      egl.MakeCurrent(glfw.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    }
    current = NULL;
    return;
  }
  if (w->vulkan) {
    error(GLFW_NO_WINDOW_CONTEXT, "the window has no OpenGL context");
    return;
  }
  follow_window(w);
  if (!egl.MakeCurrent(glfw.display, w->surface, w->surface, w->context)) {
    error(GLFW_PLATFORM_ERROR, "the context does not become current");
    return;
  }
  current = w;
  egl.SwapInterval(glfw.display, w->swap_interval);
}

EXPORT window *glfwGetCurrentContext(void) { return current; }

EXPORT void glfwSwapBuffers(window *w) {
  if (w == NULL) return;
  if (w->vulkan) {
    error(GLFW_NO_WINDOW_CONTEXT, "the window has no OpenGL context");
    return;
  }
  if (current == w) follow_window(w);
  if (w->native == NULL) {
    // Nothing on the screen while the game is in the background: no need to hurry.
    gamehost_frame_shown(0);
    if (glfw.pause_hidden && !w->surface_failed) {
      // A Java 8 game (LAUNCHER_HIDDEN=pause, set by the game screen) draws no frame
      // into the 1x1 stand-in: on Mali, classic's next frame there ended in
      // GL_OUT_OF_MEMORY, which classic answers by quitting. It waits here instead until
      // the screen is back, or the player left for good (then as below, so a game that
      // keeps going after the close is never parked), and takes the window at once.
      if (gamehost_wait_shown()) {
        if (current == w) follow_window(w);
        return;
      }
    }
    struct timespec pause = {0, 50 * 1000 * 1000};
    nanosleep(&pause, NULL);
    return;
  }
  gamehost_frame_swapping();
  if (!egl.SwapBuffers(glfw.display, w->surface)) {
    if (!w->swap_failed_logged) {
      EGLint err = egl.GetError();
      LOG_ERROR("glfw: eglSwapBuffers failed: 0x%x", err);
      fprintf(stderr, "glfw: eglSwapBuffers failed: 0x%x\n", err);
      fflush(stderr);
      w->swap_failed_logged = 1;
    }
    // The window went away under the frame: the next call takes the new one.
    w->generation--;
    gamehost_frame_shown(0);
    return;
  }
  w->swap_failed_logged = 0;
  gamehost_frame_shown(1);
}

EXPORT void glfwSwapInterval(int interval) {
  if (current == NULL) {
    error(GLFW_NO_CURRENT_CONTEXT, "no current context");
    return;
  }
  current->swap_interval = interval < 0 ? 0 : interval > 4 ? 4 : interval;
  egl.SwapInterval(glfw.display, current->swap_interval);
}

EXPORT glfw_proc glfwGetProcAddress(const char *name) {
  if (name == NULL) return NULL;
  if (glfw.egl == NULL && (!glfw.ready || !load_egl())) return NULL;
  void *found = egl.glx_get_proc_address ? egl.glx_get_proc_address(name) : NULL;
  if (found == NULL) found = mg_symbol(name);
  if (found == NULL) found = (void *)egl.GetProcAddress(name);
  return (glfw_proc)found;
}

EXPORT int glfwExtensionSupported(const char *extension) {
  if (current == NULL || extension == NULL) return GLFW_FALSE;
  typedef const unsigned char *(*get_stringi_fn)(unsigned, unsigned);
  typedef void (*get_integerv_fn)(unsigned, int *);
  get_stringi_fn get_stringi = (get_stringi_fn)(void *)glfwGetProcAddress("glGetStringi");
  get_integerv_fn get_integerv = (get_integerv_fn)(void *)glfwGetProcAddress("glGetIntegerv");
  if (get_stringi == NULL || get_integerv == NULL) return GLFW_FALSE;
  int count = 0;
  get_integerv(0x821D, &count);  // GL_NUM_EXTENSIONS
  for (int i = 0; i < count && i < 4096; i++) {
    const unsigned char *name = get_stringi(0x1F03, (unsigned)i);  // GL_EXTENSIONS
    if (name != NULL && strcmp((const char *)name, extension) == 0) return GLFW_TRUE;
  }
  return GLFW_FALSE;
}

// GLFW's native access for EGL (glfw3native.h).
EXPORT EGLDisplay glfwGetEGLDisplay(void) { return glfw.display; }
EXPORT EGLContext glfwGetEGLContext(window *w) { return w ? w->context : EGL_NO_CONTEXT; }
EXPORT EGLSurface glfwGetEGLSurface(window *w) { return w ? w->surface : EGL_NO_SURFACE; }

EXPORT int glfwGetEGLConfig(window *w, EGLConfig *config) {
  if (w == NULL || config == NULL) return GLFW_FALSE;
  *config = glfw.config;
  return GLFW_TRUE;
}

// ---------------------------------------------------------------------------------------
// Input.

static void key_event(window *w, const struct gamehost_event *event) {
  int key = glfw_key(event->code);
  int action = event->action == 0 ? GLFW_PRESS : event->action == 1 ? GLFW_RELEASE : GLFW_REPEAT;
  w->mods = glfw_mods(event->mods);
  if (key >= 0 && key <= GLFW_KEY_LAST) {
    if (action == GLFW_RELEASE && w->sticky_keys && w->keys[key] == GLFW_PRESS) {
      w->keys[key] = GLFW_STICKY;
    } else if (action != GLFW_REPEAT) {
      w->keys[key] = (unsigned char)action;
    }
  }
  if (w->on.key != NULL) w->on.key(w, key, event->code, action, w->mods);
}

static void move_cursor(window *w, double x, double y) {
  w->cursor_x = x;
  w->cursor_y = y;
  if (w->on.cursor != NULL) w->on.cursor(w, x, y);
}

static void button_event(window *w, int button, int action) {
  if (button < 0 || button > GLFW_MOUSE_BUTTON_LAST) return;
  if (action == GLFW_RELEASE && w->sticky_buttons && w->buttons[button] == GLFW_PRESS) {
    w->buttons[button] = GLFW_STICKY;
  } else {
    w->buttons[button] = (unsigned char)action;
  }
  if (w->on.button != NULL) w->on.button(w, button, action, w->mods);
}

static void pointer_event(window *w, const struct gamehost_event *event) {
  int touch = event->code == 0;
  int hidden = w->cursor_mode == GLFW_CURSOR_DISABLED;
  if (touch && hidden) {
    // While the game hides the cursor (looking around), a finger moves it by how far it
    // moved, and taps nothing: the touch controls of stage 4 come on top of this.
    if (event->action == 0) {
      w->touching = 1;
    } else if (event->action == 2 && w->touching) {
      move_cursor(w, w->cursor_x + (event->x - w->touch_x), w->cursor_y + (event->y - w->touch_y));
    } else if (event->action == 1) {
      w->touching = 0;
    }
    w->touch_x = event->x;
    w->touch_y = event->y;
    return;
  }
  // A place on the screen is a smaller one in a smaller frame; a move while the
  // cursor is hidden stays the finger's or the mouse's own.
  float scale_x, scale_y;
  gamehost_frame_scale(&scale_x, &scale_y);
  double x = event->x * scale_x, y = event->y * scale_y;
  if (hidden && event->action == 2) {
    move_cursor(w, w->cursor_x + (event->x - w->touch_x), w->cursor_y + (event->y - w->touch_y));
  } else if (!hidden) {
    move_cursor(w, x, y);
  }
  w->touch_x = event->x;
  w->touch_y = event->y;
  // A finger is the left button; a mouse says which. A press is said in the log, numbers
  // only: where it went in the window, for the phone lab's menu taps.
  if (event->action == 0) {
    __android_log_print(ANDROID_LOG_INFO, "game", "glfw: press %d %d in %d %d, hidden %d",
                        (int)x, (int)y, w->width, w->height, hidden);
    button_event(w, touch ? 0 : event->button, GLFW_PRESS);
  }
  if (event->action == 1) button_event(w, touch ? 0 : event->button, GLFW_RELEASE);
}

EXPORT int glfwGetKeyScancode(int key);

// Lets go of every key and button the game still holds: after the host dropped input, and
// when the game loses focus (the release would go to whatever has it then).
static void release_all(window *w) {
  for (int key = 0; key <= GLFW_KEY_LAST; key++) {
    if (w->keys[key] != GLFW_PRESS) continue;
    w->keys[key] = GLFW_RELEASE;
    if (w->on.key != NULL) w->on.key(w, key, glfwGetKeyScancode(key), GLFW_RELEASE, 0);
  }
  for (int button = 0; button <= GLFW_MOUSE_BUTTON_LAST; button++) {
    if (w->buttons[button] != GLFW_PRESS) continue;
    w->buttons[button] = GLFW_RELEASE;
    if (w->on.button != NULL) w->on.button(w, button, GLFW_RELEASE, 0);
  }
  w->touching = 0;
  w->mods = 0;
}

static void dispatch(window *w, const struct gamehost_event *event) {
  switch (event->type) {
    case GAMEHOST_KEY:
      key_event(w, event);
      break;
    case GAMEHOST_CHAR:
      if (w->on.character != NULL) w->on.character(w, (unsigned int)event->code);
      if (w->on.char_mods != NULL) w->on.char_mods(w, (unsigned int)event->code, w->mods);
      break;
    case GAMEHOST_POINTER:
      pointer_event(w, event);
      break;
    case GAMEHOST_SCROLL:
      if (w->on.scroll != NULL) w->on.scroll(w, event->x, event->y);
      break;
    case GAMEHOST_FOCUS:
      w->focused = event->action != 0;
      if (!w->focused) release_all(w);
      if (w->on.focus != NULL) w->on.focus(w, w->focused);
      break;
    case GAMEHOST_RELEASE_ALL:
      release_all(w);
      break;
    case GAMEHOST_CLOSE:
      w->should_close = GLFW_TRUE;
      if (w->on.close != NULL) w->on.close(w);
      break;
    default:
      break;
  }
}

static void follow_pad(void);

EXPORT void glfwPollEvents(void) {
  window *w = glfw.window;
  if (w == NULL) return;
  if (current == w || w->vulkan) follow_window(w);
  if (w->told_width == w->width && w->told_height == w->height) retell_size(w);
  tell_size(w);
  follow_pad();
  struct gamehost_event event;
  // A bounded number at a time, so a flood of input cannot hold the game's frame.
  for (int i = 0; i < 512 && gamehost_poll_event(&event); i++) dispatch(w, &event);
}

EXPORT void glfwWaitEvents(void) {
  gamehost_wait_event(-1);
  glfwPollEvents();
}

EXPORT void glfwWaitEventsTimeout(double timeout) {
  if (!(timeout >= 0)) {
    error(GLFW_INVALID_VALUE, "invalid time");
    return;
  }
  gamehost_wait_event(timeout);
  glfwPollEvents();
}

EXPORT void glfwPostEmptyEvent(void) { gamehost_wake(); }

EXPORT int glfwGetInputMode(window *w, int mode) {
  if (w == NULL) return 0;
  switch (mode) {
    case GLFW_CURSOR: return w->cursor_mode;
    case GLFW_STICKY_KEYS: return w->sticky_keys;
    case GLFW_STICKY_MOUSE_BUTTONS: return w->sticky_buttons;
    case GLFW_LOCK_KEY_MODS: return w->lock_key_mods;
    case GLFW_RAW_MOUSE_MOTION: return GLFW_FALSE;
    default:
      error(GLFW_INVALID_ENUM, "invalid input mode");
      return 0;
  }
}

EXPORT void glfwSetInputMode(window *w, int mode, int value) {
  if (w == NULL) return;
  switch (mode) {
    case GLFW_CURSOR:
      if (value == GLFW_CURSOR_NORMAL || value == GLFW_CURSOR_HIDDEN ||
          value == GLFW_CURSOR_DISABLED || value == GLFW_CURSOR_CAPTURED) {
        w->cursor_mode = value;
        w->touching = 0;
        gamehost_set_grabbed(value == GLFW_CURSOR_DISABLED);
      }
      break;
    case GLFW_STICKY_KEYS:
      w->sticky_keys = value ? 1 : 0;
      if (!value) {
        for (int i = 0; i <= GLFW_KEY_LAST; i++) {
          if (w->keys[i] == GLFW_STICKY) w->keys[i] = GLFW_RELEASE;
        }
      }
      break;
    case GLFW_STICKY_MOUSE_BUTTONS:
      w->sticky_buttons = value ? 1 : 0;
      if (!value) {
        for (int i = 0; i <= GLFW_MOUSE_BUTTON_LAST; i++) {
          if (w->buttons[i] == GLFW_STICKY) w->buttons[i] = GLFW_RELEASE;
        }
      }
      break;
    case GLFW_LOCK_KEY_MODS:
      w->lock_key_mods = value ? 1 : 0;
      break;
    case GLFW_RAW_MOUSE_MOTION:
      break;
    default:
      error(GLFW_INVALID_ENUM, "invalid input mode");
      break;
  }
}

EXPORT int glfwRawMouseMotionSupported(void) { return GLFW_FALSE; }

// The names of the keys that write a character, as GLFW gives them (US layout).
EXPORT const char *glfwGetKeyName(int key, int scancode) {
  (void)scancode;
  static const char letters[] = "a\0b\0c\0d\0e\0f\0g\0h\0i\0j\0k\0l\0m\0n\0o\0p\0q\0r\0s\0t\0u\0v\0w\0x\0y\0z";
  static const char digits[] = "0\0001\0002\0003\0004\0005\0006\0007\0008\0009";
  if (key >= 'A' && key <= 'Z') return letters + 2 * (key - 'A');
  if (key >= '0' && key <= '9') return digits + 2 * (key - '0');
  if (key >= 320 && key <= 329) return digits + 2 * (key - 320);
  switch (key) {
    case 39: return "'";
    case 44: return ",";
    case 45: return "-";
    case 46: return ".";
    case 47: return "/";
    case 59: return ";";
    case 61: return "=";
    case 91: return "[";
    case 92: return "\\";
    case 93: return "]";
    case 96: return "`";
    case 330: return ".";
    case 331: return "/";
    case 332: return "*";
    case 333: return "-";
    case 334: return "+";
    case 336: return "=";
    default: return NULL;
  }
}

EXPORT int glfwGetKeyScancode(int key) {
  for (int code = 0; code < 256; code++) {
    if (code != 4 && glfw_key(code) == key) return code;
  }
  return -1;
}

EXPORT int glfwGetKey(window *w, int key) {
  if (w == NULL || key < 32 || key > GLFW_KEY_LAST) return GLFW_RELEASE;
  if (w->keys[key] == GLFW_STICKY) {
    w->keys[key] = GLFW_RELEASE;
    return GLFW_PRESS;
  }
  return w->keys[key];
}

EXPORT int glfwGetMouseButton(window *w, int button) {
  if (w == NULL || button < 0 || button > GLFW_MOUSE_BUTTON_LAST) return GLFW_RELEASE;
  if (w->buttons[button] == GLFW_STICKY) {
    w->buttons[button] = GLFW_RELEASE;
    return GLFW_PRESS;
  }
  return w->buttons[button];
}

EXPORT void glfwGetCursorPos(window *w, double *x, double *y) {
  if (x) *x = w ? w->cursor_x : 0;
  if (y) *y = w ? w->cursor_y : 0;
}

EXPORT void glfwSetCursorPos(window *w, double x, double y) {
  if (w == NULL || !(x == x) || !(y == y)) return;
  w->cursor_x = x;
  w->cursor_y = y;
}

// Cursors: nothing is drawn here, but the touch controls draw their arrow in the shape the
// game asks for: one token for each of the host's shapes, a game's own picture is
// the arrow. GLFW's shapes from 3.4 (the game asks for them from 1.21.9 on).
#define GLFW_ARROW_CURSOR 0x00036001
#define GLFW_IBEAM_CURSOR 0x00036002
#define GLFW_CROSSHAIR_CURSOR 0x00036003
#define GLFW_POINTING_HAND_CURSOR 0x00036004
#define GLFW_RESIZE_EW_CURSOR 0x00036005
#define GLFW_RESIZE_NS_CURSOR 0x00036006
#define GLFW_RESIZE_NWSE_CURSOR 0x00036007
#define GLFW_RESIZE_NESW_CURSOR 0x00036008
#define GLFW_RESIZE_ALL_CURSOR 0x00036009
#define GLFW_NOT_ALLOWED_CURSOR 0x0003600A
static char cursor_tokens[GAMEHOST_CURSOR_SHAPES];

static int shape_of(int glfw_shape) {
  switch (glfw_shape) {
    case GLFW_IBEAM_CURSOR: return GAMEHOST_CURSOR_IBEAM;
    case GLFW_CROSSHAIR_CURSOR: return GAMEHOST_CURSOR_CROSSHAIR;
    case GLFW_POINTING_HAND_CURSOR: return GAMEHOST_CURSOR_HAND;
    case GLFW_RESIZE_EW_CURSOR: return GAMEHOST_CURSOR_RESIZE_EW;
    case GLFW_RESIZE_NS_CURSOR: return GAMEHOST_CURSOR_RESIZE_NS;
    case GLFW_RESIZE_NWSE_CURSOR:
    case GLFW_RESIZE_NESW_CURSOR:
    case GLFW_RESIZE_ALL_CURSOR: return GAMEHOST_CURSOR_RESIZE_ALL;
    case GLFW_NOT_ALLOWED_CURSOR: return GAMEHOST_CURSOR_NOT_ALLOWED;
    default: return GAMEHOST_CURSOR_ARROW;
  }
}

EXPORT void *glfwCreateCursor(const GLFWimage *image, int x, int y) {
  (void)image, (void)x, (void)y;
  return &cursor_tokens[GAMEHOST_CURSOR_ARROW];
}
EXPORT void *glfwCreateStandardCursor(int shape) { return &cursor_tokens[shape_of(shape)]; }
EXPORT void glfwDestroyCursor(void *cursor) { (void)cursor; }
EXPORT void glfwSetCursor(window *w, void *cursor) {
  (void)w;
  char *token = cursor;
  int shape = GAMEHOST_CURSOR_ARROW;
  if (token >= cursor_tokens && token < cursor_tokens + GAMEHOST_CURSOR_SHAPES) shape = (int)(token - cursor_tokens);
  gamehost_set_cursor_shape(shape);
}

// Text input by the system's keyboard comes as characters; no preedit yet.
EXPORT void glfwGetPreeditCursorRectangle(window *w, int *x, int *y, int *width, int *height) {
  (void)w;
  if (x) *x = 0;
  if (y) *y = 0;
  if (width) *width = 0;
  if (height) *height = 0;
}
EXPORT void glfwSetPreeditCursorRectangle(window *w, int x, int y, int width, int height) {
  (void)w, (void)x, (void)y, (void)width, (void)height;
}
EXPORT void glfwResetPreeditText(window *w) { (void)w; }
EXPORT unsigned int *glfwGetPreeditCandidate(window *w, int index, int *text_count) {
  (void)w, (void)index;
  if (text_count) *text_count = 0;
  return NULL;
}

// Joysticks and gamepads: the player's one gamepad, as joystick 0 (stage 4)
// ANDROID.md «Gamepad»), for controller mods. The arrays stay the caller's until the next
// call, as GLFW's do.
#define GLFW_JOYSTICK_1 0
#define GLFW_HAT_CENTERED 0
#define GLFW_HAT_UP 1
#define GLFW_HAT_RIGHT 2
#define GLFW_HAT_DOWN 4
#define GLFW_HAT_LEFT 8
#define GLFW_CONNECTED 0x00040001
#define GLFW_DISCONNECTED 0x00040002

static struct {
  float axes[GAMEHOST_GAMEPAD_AXES];
  unsigned char buttons[GAMEHOST_GAMEPAD_BUTTONS];
  unsigned char hats[1];
  int connected;
} pad;

// The gamepad now, for the game: 1 when joystick `jid` is it.
static int read_pad(int jid) {
  if (jid != GLFW_JOYSTICK_1) return 0;
  struct gamehost_gamepad now;
  if (!gamehost_gamepad(&now, 1)) return 0;
  for (int i = 0; i < GAMEHOST_GAMEPAD_AXES; i++) pad.axes[i] = now.axes[i];
  for (int i = 0; i < GAMEHOST_GAMEPAD_BUTTONS; i++) {
    pad.buttons[i] = (now.buttons >> i) & 1u ? GLFW_PRESS : GLFW_RELEASE;
  }
  unsigned char hat = GLFW_HAT_CENTERED;
  if (now.buttons & (1u << 11)) hat |= GLFW_HAT_UP;
  if (now.buttons & (1u << 12)) hat |= GLFW_HAT_RIGHT;
  if (now.buttons & (1u << 13)) hat |= GLFW_HAT_DOWN;
  if (now.buttons & (1u << 14)) hat |= GLFW_HAT_LEFT;
  pad.hats[0] = hat;
  return 1;
}

// Tells the game when the gamepad comes or goes, from glfwPollEvents.
static void follow_pad(void) {
  struct gamehost_gamepad now;
  int connected = gamehost_gamepad(&now, 0);
  if (connected == pad.connected) return;
  pad.connected = connected;
  if (glfw.on_joystick != NULL) {
    glfw.on_joystick(GLFW_JOYSTICK_1, connected ? GLFW_CONNECTED : GLFW_DISCONNECTED);
  }
}

EXPORT int glfwJoystickPresent(int jid) { return read_pad(jid) ? GLFW_TRUE : GLFW_FALSE; }
EXPORT const float *glfwGetJoystickAxes(int jid, int *count) {
  int there = read_pad(jid);
  if (count) *count = there ? GAMEHOST_GAMEPAD_AXES : 0;
  return there ? pad.axes : NULL;
}
EXPORT const unsigned char *glfwGetJoystickButtons(int jid, int *count) {
  int there = read_pad(jid);
  if (count) *count = there ? GAMEHOST_GAMEPAD_BUTTONS : 0;
  return there ? pad.buttons : NULL;
}
EXPORT const unsigned char *glfwGetJoystickHats(int jid, int *count) {
  int there = read_pad(jid);
  if (count) *count = there ? 1 : 0;
  return there ? pad.hats : NULL;
}
EXPORT const char *glfwGetJoystickName(int jid) { return read_pad(jid) ? "Gamepad" : NULL; }
// A standard gamepad's mapping has nothing to add: the parts are GLFW's already.
EXPORT const char *glfwGetJoystickGUID(int jid) {
  return read_pad(jid) ? "00000000000000000000000000000000" : NULL;
}
EXPORT void glfwSetJoystickUserPointer(int jid, void *pointer) { (void)jid, (void)pointer; }
EXPORT void *glfwGetJoystickUserPointer(int jid) {
  (void)jid;
  return NULL;
}
EXPORT int glfwJoystickIsGamepad(int jid) { return read_pad(jid) ? GLFW_TRUE : GLFW_FALSE; }
EXPORT joystick_fn glfwSetJoystickCallback(joystick_fn callback) {
  joystick_fn previous = glfw.on_joystick;
  glfw.on_joystick = callback;
  return previous;
}
EXPORT int glfwUpdateGamepadMappings(const char *mappings) {
  (void)mappings;
  return GLFW_TRUE;
}
EXPORT const char *glfwGetGamepadName(int jid) { return read_pad(jid) ? "Gamepad" : NULL; }
EXPORT int glfwGetGamepadState(int jid, GLFWgamepadstate *state) {
  if (state == NULL || !read_pad(jid)) return GLFW_FALSE;
  memcpy(state->buttons, pad.buttons, sizeof pad.buttons);
  memcpy(state->axes, pad.axes, sizeof pad.axes);
  return GLFW_TRUE;
}

// The clipboard: the game's own, and what it copies also
// goes to the system's; the system's comes in only when the player pasted.
static uint32_t pasted_seen;

EXPORT void glfwSetClipboardString(window *w, const char *text) {
  (void)w;
  char *copy = copy_text(text, 1 << 16);
  if (copy == NULL) return;
  free(glfw.clipboard);
  glfw.clipboard = copy;
  gamehost_clipboard_copy(copy);
}

EXPORT const char *glfwGetClipboardString(window *w) {
  (void)w;
  char *pasted = gamehost_clipboard_pasted(&pasted_seen);
  if (pasted != NULL) {
    free(glfw.clipboard);
    glfw.clipboard = pasted;
  }
  if (glfw.clipboard == NULL) error(GLFW_FORMAT_UNAVAILABLE, "the clipboard is empty");
  return glfw.clipboard;
}

// Vulkan, for a mod that draws with it (android/game/vulkan).
EXPORT int glfwVulkanSupported(void) { return gamevulkan_load() ? GLFW_TRUE : GLFW_FALSE; }
EXPORT void glfwInitVulkanLoader(void *loader) { (void)loader; }
EXPORT const char **glfwGetRequiredInstanceExtensions(uint32_t *count) {
  if (!gamevulkan_load()) {
    if (count) *count = 0;
    error(GLFW_API_UNAVAILABLE, "no Vulkan");
    return NULL;
  }
  return (const char **)gamevulkan_extensions(count);
}
EXPORT glfw_proc glfwGetInstanceProcAddress(void *instance, const char *name) {
  return (glfw_proc)vkGetInstanceProcAddr((VkInstance)instance, name);
}
// Every queue of an Android device presents (the platform's own rule).
EXPORT int glfwGetPhysicalDevicePresentationSupport(void *instance, void *device,
                                                    uint32_t family) {
  (void)instance, (void)device, (void)family;
  return gamevulkan_load() ? GLFW_TRUE : GLFW_FALSE;
}
EXPORT int glfwCreateWindowSurface(void *instance, window *w, const void *allocator,
                                   void *surface) {
  (void)allocator;
  if (w == NULL || !w->vulkan) {
    error(GLFW_INVALID_VALUE, "the window has an OpenGL context");
    return VK_ERROR_NATIVE_WINDOW_IN_USE_KHR;
  }
  gamevulkan_draws_on();
  const char *refused = gamevulkan_create_surface(instance, surface);
  if (refused == NULL) return VK_SUCCESS;
  error(GLFW_PLATFORM_ERROR, refused);
  return VK_ERROR_INITIALIZATION_FAILED;
}
