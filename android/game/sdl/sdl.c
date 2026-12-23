// Our SDL3 stand-in for the game on Android (stage 3c),
// libSDL3.so. Minecraft 26.x opens its window, takes its input and makes its OpenGL context
// through SDL3 (by LWJGL's SDL bindings), as the versions before it do through GLFW, whose
// stand-in (android/game/glfw) this follows: one window, the game activity's full-screen
// surface from the game host (gamehost.h), with an OpenGL ES 3 context from MobileGlues'
// EGL, on which MobileGlues gives the game desktop OpenGL; or, for an old game on a new
// Java (Cleanroom's 1.12.2, lwjgl3ify's 1.7.10), an OpenGL ES 2 context of the system's EGL
// with gl4es. Input is what the activity queued.
//
// LWJGL looks up every function of an SDL header when the game first touches it, so the
// library must name them all: the ones the game uses are written here, and
// android/game/build.sh adds the rest from the engine's LWJGL jar as stubs that fail
// (sdl_missing below). Written from SDL3's documented API and structure layouts (3.2/3.4);
// none of SDL's own code. What a phone does not have (more displays, message boxes,
// cursors) answers like a platform without it. Vulkan goes to the phone's own
// driver, with the game's surface kept on whatever window the activity has now.

#define VK_USE_PLATFORM_ANDROID_KHR 1
#include <EGL/egl.h>
#include <android/log.h>
#include <android/native_window.h>
#include <dlfcn.h>
#include <limits.h>
#include <pthread.h>
#include <stdarg.h>
#include <stdatomic.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>
#include <vulkan/vulkan.h>

#include "../host/gamehost.h"

#define EXPORT __attribute__((visibility("default")))
#define LOG_ERROR(...) __android_log_print(ANDROID_LOG_ERROR, "game", __VA_ARGS__)

// ---------------------------------------------------------------------------------------
// SDL's numbers and structures (SDL_events.h, SDL_video.h, SDL_keycode.h, ...).

#define SDL_INIT_VIDEO 0x00000020u
#define SDL_INIT_EVENTS 0x00004000u

#define SDL_EVENT_QUIT 0x100u
#define SDL_EVENT_WINDOW_RESIZED 0x206u
#define SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED 0x207u
#define SDL_EVENT_WINDOW_FOCUS_GAINED 0x20Eu
#define SDL_EVENT_WINDOW_FOCUS_LOST 0x20Fu
#define SDL_EVENT_WINDOW_CLOSE_REQUESTED 0x210u
#define SDL_EVENT_KEY_DOWN 0x300u
#define SDL_EVENT_KEY_UP 0x301u
#define SDL_EVENT_TEXT_INPUT 0x303u
#define SDL_EVENT_MOUSE_MOTION 0x400u
#define SDL_EVENT_MOUSE_BUTTON_DOWN 0x401u
#define SDL_EVENT_MOUSE_BUTTON_UP 0x402u
#define SDL_EVENT_MOUSE_WHEEL 0x403u
#define SDL_EVENT_DROP_FILE 0x1000u
#define SDL_EVENT_DROP_POSITION 0x1004u

#define SDL_WINDOW_FULLSCREEN 0x1ull
#define SDL_WINDOW_OPENGL 0x2ull
#define SDL_WINDOW_HIDDEN 0x8ull
#define SDL_WINDOW_MINIMIZED 0x40ull
#define SDL_WINDOW_MOUSE_GRABBED 0x100ull
#define SDL_WINDOW_INPUT_FOCUS 0x200ull
#define SDL_WINDOW_MOUSE_FOCUS 0x400ull
#define SDL_WINDOW_MOUSE_RELATIVE_MODE 0x8000ull
#define SDL_WINDOW_VULKAN 0x10000000ull

#define SDL_KMOD_LSHIFT 0x0001
#define SDL_KMOD_LCTRL 0x0040
#define SDL_KMOD_LALT 0x0100
#define SDL_KMOD_LGUI 0x0400
#define SDL_KMOD_NUM 0x1000
#define SDL_KMOD_CAPS 0x2000

#define SDLK_SCANCODE_MASK (1u << 30)
#define SDL_SCANCODE_COUNT 512

#define SDL_PIXELFORMAT_XBGR8888 0x16561804u
#define SDL_PIXELFORMAT_ABGR8888 0x16762004u

#define GL_ATTRIBUTES 28  // SDL_GL_RED_SIZE (0) .. SDL_GL_EGL_PLATFORM (27)
#define SDL_GL_DOUBLEBUFFER 5
#define SDL_GL_DEPTH_SIZE 6
#define SDL_GL_CONTEXT_MAJOR_VERSION 17
#define SDL_GL_CONTEXT_MINOR_VERSION 18
#define SDL_GL_CONTEXT_PROFILE_MASK 20
#define SDL_GL_SHARE_WITH_CURRENT_CONTEXT 22

// Windows and contexts at once: the game's own on the screen, and hidden ones beside it
// (26.x keeps a hidden one that holds its OpenGL context and makes a test one).
#define MAX_WINDOWS 8
#define MAX_CONTEXTS 4
#define DISPLAY_ID 1u

typedef struct {
  uint32_t type, reserved;
  uint64_t timestamp;
} common_event;
typedef struct {
  uint32_t type, reserved;
  uint64_t timestamp;
  uint32_t window;
  int32_t data1, data2;
} window_event;
typedef struct {
  uint32_t type, reserved;
  uint64_t timestamp;
  uint32_t window, which;
  uint32_t scancode, key;
  uint16_t mod, raw;
  bool down, repeat;
} key_event;
typedef struct {
  uint32_t type, reserved;
  uint64_t timestamp;
  uint32_t window;
  const char *text;
} text_event;
typedef struct {
  uint32_t type, reserved;
  uint64_t timestamp;
  uint32_t window, which, state;
  float x, y, xrel, yrel;
} motion_event;
typedef struct {
  uint32_t type, reserved;
  uint64_t timestamp;
  uint32_t window, which;
  uint8_t button;
  bool down;
  uint8_t clicks, padding;
  float x, y;
} button_event;
typedef struct {
  uint32_t type, reserved;
  uint64_t timestamp;
  uint32_t window, which;
  float x, y;
  uint32_t direction;
  float mouse_x, mouse_y;
  int32_t integer_x, integer_y;
} wheel_event;

typedef union {
  uint32_t type;
  common_event common;
  window_event window;
  key_event key;
  text_event text;
  motion_event motion;
  button_event button;
  wheel_event wheel;
  uint8_t padding[128];
} sdl_event;
_Static_assert(sizeof(sdl_event) == 128, "SDL_Event is 128 bytes");
_Static_assert(offsetof(key_event, scancode) == 24 && offsetof(key_event, down) == 36,
               "SDL_KeyboardEvent layout");
_Static_assert(offsetof(text_event, text) == 24, "SDL_TextInputEvent layout");
_Static_assert(offsetof(motion_event, x) == 28 && offsetof(motion_event, yrel) == 40,
               "SDL_MouseMotionEvent layout");
_Static_assert(offsetof(button_event, button) == 24 && offsetof(button_event, x) == 28,
               "SDL_MouseButtonEvent layout");
_Static_assert(offsetof(wheel_event, x) == 24 && offsetof(wheel_event, integer_y) == 48,
               "SDL_MouseWheelEvent layout");

typedef struct {
  uint32_t display, format;
  int w, h;
  float pixel_density, refresh_rate;
  int refresh_rate_numerator, refresh_rate_denominator;
  void *internal;
} display_mode;
_Static_assert(sizeof(display_mode) == 40, "SDL_DisplayMode layout");

typedef struct {
  int x, y, w, h;
} sdl_rect;

typedef struct {
  uint32_t flags, format;
  int w, h, pitch;
  void *pixels;
  int refcount;
  void *reserved;
} sdl_surface;
_Static_assert(offsetof(sdl_surface, pixels) == 24 && sizeof(sdl_surface) == 48,
               "SDL_Surface layout");

typedef struct {
  uint32_t format;
  uint8_t bits_per_pixel, bytes_per_pixel, padding[2];
  uint32_t Rmask, Gmask, Bmask, Amask;
  uint8_t Rbits, Gbits, Bbits, Abits, Rshift, Gshift, Bshift, Ashift;
} pixel_format_details;
_Static_assert(sizeof(pixel_format_details) == 32, "SDL_PixelFormatDetails layout");

typedef void (*log_output_fn)(void *, int, int, const char *);
typedef void (*sdl_proc)(void);

// ---------------------------------------------------------------------------------------
// State. The game uses SDL from its main thread, which is also its render thread.

typedef struct window {
  uint32_t id;
  // A hidden window draws into a pbuffer of its size and never reaches the screen.
  int hidden;
  char *title;
  int focused;
  int fullscreen;
  int width, height;
  // The size the game asked for, which the window answers until its first frame is on
  // the screen; then it takes the screen's size and says so with resize events, as a
  // desktop window the system makes larger does. A game that keeps its own size and
  // takes a new one only from such an event (LWJGL 2's Display in lwjgl3ify, Minecraft
  // 1.7.10) otherwise draws its asked 854 by 480 in a corner of the screen.
  int asked_width, asked_height;
  int settled;
  // The cursor: absolute on the screen, or free-running while the game hides it.
  int relative;
  float cursor_x, cursor_y;
  int touching;
  float touch_x, touch_y;
  uint32_t buttons;  // SDL_BUTTON_MASK of the held ones
  display_mode fullscreen_mode;
  int has_fullscreen_mode;
  // Drawn with Vulkan: no EGL surface, which would hold the activity's window
  // against the swapchain; the size and the window follow the activity all the same.
  int vulkan;
  // EGL, on the activity's window or, while there is none, a 1x1 pbuffer.
  EGLSurface surface;
  ANativeWindow *native;
  uint32_t generation;
  // The last change of the screen's window that the log told, and whether it told any.
  uint32_t generation_said;
  int window_said;
  int surface_failed;
  int swap_failed_logged;
} window;

#define QUEUE 1024
#define TEXT 8

static struct {
  uint32_t ready;  // SDL_INIT_* flags
  int64_t time_base;
  display_mode mode;
  // The window on the screen (the activity's), if any; every window, hidden ones too.
  window *window;
  window *windows[MAX_WINDOWS];
  uint32_t last_window_id;
  EGLContext contexts[MAX_CONTEXTS];
  int gl_attributes[GL_ATTRIBUTES];
  int swap_interval;
  // The queue: events and, beside each, the UTF-8 of a text input event.
  sdl_event events[QUEUE];
  char texts[QUEUE][TEXT];
  unsigned head, count;
  char polled_text[TEXT];
  // Keys held, by scancode, and the modifiers.
  bool keys[SDL_SCANCODE_COUNT];
  uint16_t mods;
  int text_input;
  // The game's text field (SDL_SetTextInputArea), all zero for none.
  sdl_rect text_area;
  int text_cursor;
  char *clipboard;
  log_output_fn log_output;
  void *log_userdata;
  int missing_logged;
  void *egl;
  void *gl;
  int gl4es;  // OpenGL from gl4es on an OpenGL ES 2 context of the system's EGL
  EGLDisplay display;
  EGLConfig config;
} sdl;

static __thread window *current;
static __thread EGLContext current_context;
static __thread char last_error[256];

// MobileGlues' EGL (it is the EGL library too).
static struct {
  PFNEGLGETDISPLAYPROC GetDisplay;
  PFNEGLINITIALIZEPROC Initialize;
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

static bool fail(const char *why) {
  snprintf(last_error, sizeof last_error, "%s", why);
  return false;
}

// Called by the stubs build.sh makes for the functions this file does not write.
__attribute__((visibility("hidden"))) uintptr_t sdl_missing(const char *name) {
  if (sdl.missing_logged < 32) {
    sdl.missing_logged++;
    LOG_ERROR("sdl: %s is not on the phone", name);
  }
  fail("This function is not available on the phone");
  return 0;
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
// Errors, memory, time, hints, the platform.

EXPORT bool SDL_SetError(const char *format, ...) {
  if (format == NULL) return fail("");
  va_list arguments;
  va_start(arguments, format);
  vsnprintf(last_error, sizeof last_error, format, arguments);
  va_end(arguments);
  return false;
}

EXPORT bool SDL_SetErrorV(const char *format, va_list arguments) {
  if (format == NULL) return fail("");
  vsnprintf(last_error, sizeof last_error, format, arguments);
  return false;
}

EXPORT bool SDL_OutOfMemory(void) { return fail("Out of memory"); }
EXPORT const char *SDL_GetError(void) { return last_error; }

EXPORT bool SDL_ClearError(void) {
  last_error[0] = '\0';
  return true;
}

EXPORT void *SDL_malloc(size_t size) { return malloc(size ? size : 1); }
EXPORT void *SDL_calloc(size_t count, size_t size) { return calloc(count ? count : 1, size ? size : 1); }
EXPORT void *SDL_realloc(void *memory, size_t size) { return realloc(memory, size ? size : 1); }
EXPORT void SDL_free(void *memory) { free(memory); }

// Time from the first question: the game may ask before SDL_Init.
EXPORT uint64_t SDL_GetTicksNS(void) {
  if (sdl.time_base == 0) sdl.time_base = now_ns();
  return (uint64_t)(now_ns() - sdl.time_base);
}
EXPORT uint64_t SDL_GetTicks(void) { return SDL_GetTicksNS() / 1000000u; }
EXPORT uint64_t SDL_GetPerformanceCounter(void) { return (uint64_t)now_ns(); }
EXPORT uint64_t SDL_GetPerformanceFrequency(void) { return 1000000000u; }

EXPORT void SDL_DelayNS(uint64_t ns) {
  if (ns > 60ull * 1000000000ull) ns = 60ull * 1000000000ull;
  struct timespec pause = {(time_t)(ns / 1000000000u), (long)(ns % 1000000000u)};
  while (nanosleep(&pause, &pause) != 0) {
  }
}

EXPORT void SDL_Delay(uint32_t ms) { SDL_DelayNS((uint64_t)ms * 1000000u); }
EXPORT void SDL_DelayPrecise(uint64_t ns) { SDL_DelayNS(ns); }

// Hints change nothing here; the ones the game sets are about desktops.
EXPORT bool SDL_SetHint(const char *name, const char *value) {
  (void)name, (void)value;
  return true;
}
EXPORT bool SDL_SetHintWithPriority(const char *name, const char *value, int priority) {
  (void)name, (void)value, (void)priority;
  return true;
}
EXPORT bool SDL_ResetHint(const char *name) {
  (void)name;
  return true;
}
EXPORT void SDL_ResetHints(void) {}
EXPORT const char *SDL_GetHint(const char *name) {
  (void)name;
  return NULL;
}
EXPORT bool SDL_GetHintBoolean(const char *name, bool fallback) {
  (void)name;
  return fallback;
}

EXPORT bool SDL_SetAppMetadata(const char *name, const char *version, const char *id) {
  (void)name, (void)version, (void)id;
  return true;
}
EXPORT bool SDL_SetAppMetadataProperty(const char *name, const char *value) {
  (void)name, (void)value;
  return true;
}
EXPORT const char *SDL_GetAppMetadataProperty(const char *name) {
  (void)name;
  return NULL;
}

EXPORT const char *SDL_GetPlatform(void) { return "Android"; }
EXPORT int SDL_GetVersion(void) { return 3 * 1000000 + 4 * 1000; }
EXPORT const char *SDL_GetRevision(void) { return "Android EGL (launcher stand-in)"; }

// Logging: the game's own output function is kept; this library logs nothing through it.
EXPORT void SDL_SetLogOutputFunction(log_output_fn callback, void *userdata) {
  sdl.log_output = callback;
  sdl.log_userdata = userdata;
}
EXPORT void SDL_GetLogOutputFunction(log_output_fn *callback, void **userdata) {
  if (callback) *callback = sdl.log_output;
  if (userdata) *userdata = sdl.log_userdata;
}
EXPORT void SDL_SetLogPriorities(int priority) { (void)priority; }
EXPORT void SDL_SetLogPriority(int category, int priority) { (void)category, (void)priority; }
EXPORT void SDL_ResetLogPriorities(void) {}

// A link or a folder (26.x opens both as a URL, on an IO thread): the game screen takes
// it and decides what it may open.
EXPORT bool SDL_OpenURL(const char *url) {
  if (gamehost_open_link(url) != 0) return fail("The phone did not take this link");
  return true;
}
EXPORT bool SDL_ShowMessageBox(const void *data, int *button) {
  (void)data;
  if (button) *button = -1;
  LOG_ERROR("sdl: the game asked for a message box");
  return fail("No message boxes on the phone");
}
EXPORT bool SDL_ShowSimpleMessageBox(uint32_t flags, const char *title, const char *message,
                                     void *parent) {
  (void)flags, (void)title, (void)message, (void)parent;
  LOG_ERROR("sdl: the game asked for a message box");
  return fail("No message boxes on the phone");
}

// ---------------------------------------------------------------------------------------
// EGL.

static void *mg_symbol(const char *name) { return sdl.egl ? dlsym(sdl.egl, name) : NULL; }

// After a load that failed half way: the EGL library goes and the functions are cleared,
// so the next call starts over instead of taking a half-loaded EGL for a loaded one.
// gl4es itself stays loaded: it is the same library on the next try.
static int egl_failed(void) {
  if (sdl.egl != NULL) dlclose(sdl.egl);
  sdl.egl = NULL;
  memset(&egl, 0, sizeof egl);
  return 0;
}

static int load_egl(void) {
  if (sdl.egl != NULL) return 1;
  // The game's OpenGL sits beside this library, in the app's own library folder:
  // MobileGlues, which is its own EGL too, or gl4es, whose context is the system's EGL
  // (LAUNCHER_GL, set by the game screen from the launcher's choice).
  const char *gl = getenv("LAUNCHER_GL");
  sdl.gl4es = gl != NULL && strcmp(gl, "gl4es") == 0;
  Dl_info info;
  char path[PATH_MAX];
  if (dladdr((void *)load_egl, &info) == 0 || info.dli_fname == NULL) return egl_failed();
  const char *slash = strrchr(info.dli_fname, '/');
  if (slash == NULL || (size_t)(slash - info.dli_fname) + 20 >= sizeof path) return egl_failed();
  memcpy(path, info.dli_fname, (size_t)(slash - info.dli_fname));
  strcpy(path + (slash - info.dli_fname), sdl.gl4es ? "/libgl4es.so" : "/libmobileglues.so");
  if (sdl.gl4es) {
    if (sdl.gl == NULL) sdl.gl = dlopen(path, RTLD_NOW | RTLD_LOCAL);
    if (sdl.gl == NULL) return egl_failed();
    sdl.egl = dlopen("libEGL.so", RTLD_NOW | RTLD_LOCAL);
  } else {
    sdl.egl = dlopen(path, RTLD_NOW | RTLD_LOCAL);
  }
  if (sdl.egl == NULL) return egl_failed();
#define LOAD(field, name)                                  \
  if ((*(void **)&egl.field = mg_symbol(name)) == NULL) return egl_failed()
  LOAD(GetDisplay, "eglGetDisplay");
  LOAD(Initialize, "eglInitialize");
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
  *(void **)&egl.glx_get_proc_address =
      sdl.gl4es ? dlsym(sdl.gl, "glXGetProcAddress") : mg_symbol("glXGetProcAddress");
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
      "sdl: egl config id=%d rgba=%d%d%d%d depth=%d stencil=%d visual=%d caveat=0x%x (of %d)",
      best_id, best_r, best_g, best_b, best_a, best_d, best_s, best_vis, best_cav, count);
  fprintf(
      stderr,
      "sdl: egl config id=%d rgba=%d%d%d%d depth=%d stencil=%d visual=%d caveat=0x%x (of %d)\n",
      best_id, best_r, best_g, best_b, best_a, best_d, best_s, best_vis, best_cav, count);
  fflush(stderr);
  return 1;
}

static int start_egl(void) {
  if (sdl.display != EGL_NO_DISPLAY) return 1;
  EGLDisplay display = egl.GetDisplay(EGL_DEFAULT_DISPLAY);
  if (display == EGL_NO_DISPLAY || !egl.Initialize(display, NULL, NULL)) {
    EGLint err = egl.GetError();
    LOG_ERROR("sdl: eglInitialize failed: 0x%x", err);
    fprintf(stderr, "sdl: eglInitialize failed: 0x%x\n", err);
    fflush(stderr);
    return 0;
  }
  if (!egl.BindAPI(EGL_OPENGL_ES_API)) return 0;
  const EGLint renderable = sdl.gl4es ? EGL_OPENGL_ES2_BIT : 0x40;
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
  if (!pick_egl_config(display, with_stencil, &sdl.config) &&
      !pick_egl_config(display, depth24, &sdl.config) &&
      !pick_egl_config(display, depth16, &sdl.config)) {
    EGLint err = egl.GetError();
    LOG_ERROR("sdl: eglChooseConfig failed: 0x%x (renderable=0x%x)", err, renderable);
    fprintf(stderr, "sdl: eglChooseConfig failed: 0x%x (renderable=0x%x)\n", err, renderable);
    fflush(stderr);
    return 0;
  }
  sdl.display = display;
  return 1;
}

// ---------------------------------------------------------------------------------------
// The event queue.

static sdl_event *push(uint32_t type) {
  if (sdl.count == QUEUE) {
    // Full: the oldest goes, as SDL drops events when its queue is full.
    sdl.head = (sdl.head + 1) % QUEUE;
    sdl.count--;
  }
  unsigned slot = (sdl.head + sdl.count) % QUEUE;
  sdl.count++;
  sdl_event *event = &sdl.events[slot];
  memset(event, 0, sizeof *event);
  sdl.texts[slot][0] = '\0';
  event->common.type = type;
  event->common.timestamp = SDL_GetTicksNS();
  return event;
}

static void push_window(uint32_t type, int32_t data1, int32_t data2) {
  if (sdl.window == NULL) return;
  sdl_event *event = push(type);
  event->window.window = sdl.window->id;
  event->window.data1 = data1;
  event->window.data2 = data2;
}

static void query_size(window *w) {
  EGLint width = 0, height = 0;
  if (w->native != NULL && egl.QuerySurface(sdl.display, w->surface, EGL_WIDTH, &width) &&
      egl.QuerySurface(sdl.display, w->surface, EGL_HEIGHT, &height) && width > 0 &&
      height > 0) {
    if (width != w->width || height != w->height) {
      w->width = width;
      w->height = height;
      sdl.mode.w = width;
      sdl.mode.h = height;
      push_window(SDL_EVENT_WINDOW_RESIZED, width, height);
      push_window(SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED, width, height);
    }
  }
}

// The surface on whatever window the activity has now: called on the context's thread.
static void follow_vulkan_window(window *w) {
  if (w->hidden) return;
  uint32_t generation = gamehost_window_generation();
  if (generation == w->generation) return;
  gamehost_window_release(w->native);
  w->generation = generation;
  w->native = gamehost_window_wait(0);
  if (w->native == NULL) return;
  int width = ANativeWindow_getWidth(w->native);
  int height = ANativeWindow_getHeight(w->native);
  if (width > 0 && height > 0 && (width != w->width || height != w->height)) {
    w->width = width;
    w->height = height;
    sdl.mode.w = width;
    sdl.mode.h = height;
    push_window(SDL_EVENT_WINDOW_RESIZED, width, height);
    push_window(SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED, width, height);
  }
}

static void follow_window(window *w) {
  if (w->vulkan) {
    follow_vulkan_window(w);
    return;
  }
  if (w->hidden) {
    if (w->surface == EGL_NO_SURFACE) {
      const EGLint size[] = {EGL_WIDTH, w->width, EGL_HEIGHT, w->height, EGL_NONE};
      w->surface = egl.CreatePbufferSurface(sdl.display, sdl.config, size);
    }
    return;
  }
  uint32_t generation = gamehost_window_generation();
  if (w->surface != EGL_NO_SURFACE && generation == w->generation) return;
  int was_current = current == w;
  if (was_current) egl.MakeCurrent(sdl.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
  if (w->surface != EGL_NO_SURFACE) egl.DestroySurface(sdl.display, w->surface);
  w->surface = EGL_NO_SURFACE;
  w->surface_failed = 0;
  gamehost_window_release(w->native);
  w->generation = generation;
  w->native = gamehost_window_wait(0);
  if (w->native != NULL) {
    EGLint format = 0;
    int nw = ANativeWindow_getWidth(w->native);
    int nh = ANativeWindow_getHeight(w->native);
    if (egl.GetConfigAttrib(sdl.display, sdl.config, EGL_NATIVE_VISUAL_ID, &format) &&
        format > 0) {
      ANativeWindow_setBuffersGeometry(w->native, nw > 0 ? nw : 0, nh > 0 ? nh : 0, format);
    }
    w->surface = egl.CreateWindowSurface(sdl.display, sdl.config, w->native, NULL);
    if (w->surface == EGL_NO_SURFACE) {
      EGLint err = egl.GetError();
      LOG_ERROR("sdl: eglCreateWindowSurface failed: 0x%x (format=%d size=%dx%d)", err, format, nw,
                nh);
      fprintf(stderr, "sdl: eglCreateWindowSurface failed: 0x%x (format=%d size=%dx%d)\n", err,
              format, nw, nh);
      fflush(stderr);
      // Retry once with native buffer size in case the driver rejected scaled dimensions.
      ANativeWindow_setBuffersGeometry(w->native, 0, 0, format > 0 ? format : 0);
      w->surface = egl.CreateWindowSurface(sdl.display, sdl.config, w->native, NULL);
      if (w->surface == EGL_NO_SURFACE) {
        EGLint retry_err = egl.GetError();
        LOG_ERROR("sdl: eglCreateWindowSurface retry failed: 0x%x", retry_err);
        fprintf(stderr, "sdl: eglCreateWindowSurface retry failed: 0x%x\n", retry_err);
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
    w->surface = egl.CreatePbufferSurface(sdl.display, sdl.config, one);
  }
  if (was_current) {
    egl.MakeCurrent(sdl.display, w->surface, w->surface, current_context);
    egl.SwapInterval(sdl.display, sdl.swap_interval);
  }
  query_size(w);
  if (!w->window_said || generation != w->generation_said) {
    // Numbers only, once for each change of the screen's window, into the game's output
    // (which a report carries, and Android's log shows): whether the game draws on the
    // window or on the stand-in.
    w->window_said = 1;
    w->generation_said = generation;
    fprintf(stderr, "sdl: window %d at change %u, %d %d\n", w->native != NULL, generation,
            w->width, w->height);
    fflush(stderr);
  }
}

// ---------------------------------------------------------------------------------------
// Keys: Android's key codes to SDL's scancodes (USB usage numbers) and key codes.

static uint32_t scancode_of(int code) {
  if (code >= 29 && code <= 54) return (uint32_t)(4 + (code - 29));  // KEYCODE_A..Z
  if (code >= 8 && code <= 16) return (uint32_t)(30 + (code - 8));   // KEYCODE_1..9
  if (code >= 131 && code <= 142) return (uint32_t)(58 + (code - 131));  // F1..F12
  if (code >= 145 && code <= 153) return (uint32_t)(89 + (code - 145));  // NUMPAD_1..9
  switch (code) {
    case 7: return 39;     // 0
    case 144: return 98;   // NUMPAD_0
    case 4: return 41;     // BACK: Escape, which opens the game's menu
    case 111: return 41;   // ESCAPE
    case 66: return 40;    // ENTER: Return
    case 61: return 43;    // TAB
    case 67: return 42;    // DEL: Backspace
    case 62: return 44;    // SPACE
    case 69: return 45;    // MINUS
    case 70: return 46;    // EQUALS
    case 71: return 47;    // LEFT_BRACKET
    case 72: return 48;    // RIGHT_BRACKET
    case 73: return 49;    // BACKSLASH
    case 74: return 51;    // SEMICOLON
    case 75: return 52;    // APOSTROPHE
    case 68: return 53;    // GRAVE
    case 55: return 54;    // COMMA
    case 56: return 55;    // PERIOD
    case 76: return 56;    // SLASH
    case 115: return 57;   // CAPS_LOCK
    case 120: return 70;   // SYSRQ: Print Screen
    case 116: return 71;   // SCROLL_LOCK
    case 121: return 72;   // BREAK: Pause
    case 124: return 73;   // INSERT
    case 122: return 74;   // MOVE_HOME
    case 92: return 75;    // PAGE_UP
    case 112: return 76;   // FORWARD_DEL: Delete
    case 123: return 77;   // MOVE_END
    case 93: return 78;    // PAGE_DOWN
    case 22: return 79;    // DPAD_RIGHT
    case 21: return 80;    // DPAD_LEFT
    case 20: return 81;    // DPAD_DOWN
    case 19: return 82;    // DPAD_UP
    case 143: return 83;   // NUM_LOCK
    case 154: return 84;   // NUMPAD_DIVIDE
    case 155: return 85;   // NUMPAD_MULTIPLY
    case 156: return 86;   // NUMPAD_SUBTRACT
    case 157: return 87;   // NUMPAD_ADD
    case 160: return 88;   // NUMPAD_ENTER
    case 158: return 99;   // NUMPAD_DOT
    case 161: return 103;  // NUMPAD_EQUALS
    case 82: return 118;   // MENU
    case 113: return 224;  // CTRL_LEFT
    case 59: return 225;   // SHIFT_LEFT
    case 57: return 226;   // ALT_LEFT
    case 117: return 227;  // META_LEFT
    case 114: return 228;  // CTRL_RIGHT
    case 60: return 229;   // SHIFT_RIGHT
    case 58: return 230;   // ALT_RIGHT
    case 118: return 231;  // META_RIGHT
    default: return 0;     // SDL_SCANCODE_UNKNOWN
  }
}

// The key a scancode gives on a US layout: its character, or the scancode with the mask.
static uint32_t key_of(uint32_t scancode) {
  if (scancode >= 4 && scancode <= 29) return 'a' + (scancode - 4);
  if (scancode >= 30 && scancode <= 38) return '1' + (scancode - 30);
  switch (scancode) {
    case 0: return 0;
    case 39: return '0';
    case 40: return '\r';
    case 41: return 0x1B;
    case 42: return '\b';
    case 43: return '\t';
    case 44: return ' ';
    case 45: return '-';
    case 46: return '=';
    case 47: return '[';
    case 48: return ']';
    case 49: return '\\';
    case 51: return ';';
    case 52: return '\'';
    case 53: return '`';
    case 54: return ',';
    case 55: return '.';
    case 56: return '/';
    case 76: return 0x7F;
    default: return scancode | SDLK_SCANCODE_MASK;
  }
}

static uint16_t mods_of(int meta) {
  uint16_t mods = 0;
  if (meta & 0x1) mods |= SDL_KMOD_LSHIFT;
  if (meta & 0x2) mods |= SDL_KMOD_LALT;
  if (meta & 0x1000) mods |= SDL_KMOD_LCTRL;
  if (meta & 0x10000) mods |= SDL_KMOD_LGUI;
  if (meta & 0x100000) mods |= SDL_KMOD_CAPS;
  if (meta & 0x200000) mods |= SDL_KMOD_NUM;
  return mods;
}

EXPORT uint32_t SDL_GetKeyFromScancode(uint32_t scancode, uint16_t modstate, bool key_event_) {
  (void)modstate, (void)key_event_;
  return scancode < SDL_SCANCODE_COUNT ? key_of(scancode) : 0;
}

EXPORT uint32_t SDL_GetScancodeFromKey(uint32_t key, uint16_t *modstate) {
  if (modstate) *modstate = 0;
  if (key & SDLK_SCANCODE_MASK) {
    uint32_t scancode = key & ~SDLK_SCANCODE_MASK;
    return scancode < SDL_SCANCODE_COUNT ? scancode : 0;
  }
  if (key >= 'A' && key <= 'Z') key += 'a' - 'A';
  for (uint32_t scancode = 4; scancode < 232; scancode++) {
    if (key_of(scancode) == key) return scancode;
  }
  return 0;
}

// Key names as SDL gives them: a character key by its character (letters in capitals).
EXPORT const char *SDL_GetKeyName(uint32_t key) {
  static __thread char one[2];
  if (key >= 'a' && key <= 'z') {
    one[0] = (char)(key - 'a' + 'A');
    one[1] = '\0';
    return one;
  }
  if (key > ' ' && key < 0x7F) {
    one[0] = (char)key;
    one[1] = '\0';
    return one;
  }
  switch (key) {
    case '\r': return "Return";
    case 0x1B: return "Escape";
    case '\b': return "Backspace";
    case '\t': return "Tab";
    case ' ': return "Space";
    case 0x7F: return "Delete";
    default: break;
  }
  if (!(key & SDLK_SCANCODE_MASK)) return "";
  uint32_t scancode = key & ~SDLK_SCANCODE_MASK;
  static const char *const f_keys[] = {"F1", "F2", "F3", "F4", "F5",  "F6",
                                       "F7", "F8", "F9", "F10", "F11", "F12"};
  static const char *const keypad[] = {"Keypad 1", "Keypad 2", "Keypad 3", "Keypad 4",
                                       "Keypad 5", "Keypad 6", "Keypad 7", "Keypad 8",
                                       "Keypad 9", "Keypad 0", "Keypad ."};
  if (scancode >= 58 && scancode <= 69) return f_keys[scancode - 58];
  if (scancode >= 89 && scancode <= 99) return keypad[scancode - 89];
  switch (scancode) {
    case 57: return "CapsLock";
    case 70: return "PrintScreen";
    case 71: return "ScrollLock";
    case 72: return "Pause";
    case 73: return "Insert";
    case 74: return "Home";
    case 75: return "PageUp";
    case 77: return "End";
    case 78: return "PageDown";
    case 79: return "Right";
    case 80: return "Left";
    case 81: return "Down";
    case 82: return "Up";
    case 83: return "Numlock";
    case 84: return "Keypad /";
    case 85: return "Keypad *";
    case 86: return "Keypad -";
    case 87: return "Keypad +";
    case 88: return "Keypad Enter";
    case 103: return "Keypad =";
    case 118: return "Menu";
    case 224: return "Left Ctrl";
    case 225: return "Left Shift";
    case 226: return "Left Alt";
    case 227: return "Left GUI";
    case 228: return "Right Ctrl";
    case 229: return "Right Shift";
    case 230: return "Right Alt";
    case 231: return "Right GUI";
    default: return "";
  }
}

EXPORT const bool *SDL_GetKeyboardState(int *count) {
  if (count) *count = SDL_SCANCODE_COUNT;
  return sdl.keys;
}

EXPORT uint16_t SDL_GetModState(void) { return sdl.mods; }
EXPORT void SDL_SetModState(uint16_t mods) { sdl.mods = mods; }
EXPORT bool SDL_HasKeyboard(void) { return true; }

EXPORT void SDL_ResetKeyboard(void) {
  memset(sdl.keys, 0, sizeof sdl.keys);
  sdl.mods = 0;
}

EXPORT void *SDL_GetKeyboardFocus(void) { return sdl.window && sdl.window->focused ? sdl.window : NULL; }

// Text input: characters the system's keyboard or a hardware one gives, while the game
// asks for text. No composition (preedit) yet.
EXPORT bool SDL_StartTextInput(void *w) {
  (void)w;
  sdl.text_input = 1;
  return true;
}
EXPORT bool SDL_StartTextInputWithProperties(void *w, uint32_t properties) {
  (void)properties;
  return SDL_StartTextInput(w);
}

// Property groups (SDL_PropertiesID): Cleanroom 0.7 passes the text input's kind in one
// to SDL_StartTextInputWithProperties, which reads none of them (the phone's keyboard is
// the system's), and lwjgl3ify makes its window from one (SDL_CreateWindowWithProperties).
// A bounded store: a few groups of a few values, names and texts cut to a fixed length;
// a group or value past the bounds is refused, as SDL refuses one it cannot allocate.
#define MAX_PROPERTY_GROUPS 16
#define MAX_PROPERTIES 32
#define PROPERTY_NAME 64
#define PROPERTY_TEXT 1024
enum { PROPERTY_POINTER = 1, PROPERTY_STRING, PROPERTY_NUMBER, PROPERTY_FLOAT, PROPERTY_BOOLEAN };
typedef struct {
  char name[PROPERTY_NAME];
  int kind;
  int64_t number;
  float decimal;
  bool flag;
  char *text;
  void *pointer;
} property;
typedef struct {
  uint32_t id;
  int count;
  property items[MAX_PROPERTIES];
} property_group;
static struct {
  pthread_mutex_t lock;
  uint32_t last_id;
  property_group groups[MAX_PROPERTY_GROUPS];
} props = {.lock = PTHREAD_MUTEX_INITIALIZER};

// The group of `id`, under props.lock.
static property_group *property_group_of(uint32_t id) {
  if (id == 0) return NULL;
  for (int i = 0; i < MAX_PROPERTY_GROUPS; i++) {
    if (props.groups[i].id == id) return &props.groups[i];
  }
  return NULL;
}

static bool property_group_of_ok(uint32_t id) {
  pthread_mutex_lock(&props.lock);
  bool ok = property_group_of(id) != NULL;
  pthread_mutex_unlock(&props.lock);
  return ok;
}

// The value `name` of `group`, or a new one when `make`, under props.lock.
static property *property_of(property_group *group, const char *name, bool make) {
  if (group == NULL || name == NULL) return NULL;
  size_t length = strnlen(name, PROPERTY_NAME);
  if (length == 0 || length == PROPERTY_NAME) return NULL;
  for (int i = 0; i < group->count; i++) {
    if (strcmp(group->items[i].name, name) == 0) return &group->items[i];
  }
  if (!make || group->count == MAX_PROPERTIES) return NULL;
  property *made = &group->items[group->count++];
  memset(made, 0, sizeof *made);
  memcpy(made->name, name, length + 1);
  return made;
}

static void property_clear(property *item) {
  free(item->text);
  item->text = NULL;
  item->kind = 0;
}

EXPORT uint32_t SDL_CreateProperties(void) {
  pthread_mutex_lock(&props.lock);
  uint32_t id = 0;
  for (int i = 0; i < MAX_PROPERTY_GROUPS && id == 0; i++) {
    if (props.groups[i].id != 0) continue;
    do {
      props.last_id = props.last_id == UINT32_MAX ? 1 : props.last_id + 1;
    } while (property_group_of(props.last_id) != NULL);
    id = props.last_id;
    props.groups[i].id = id;
    props.groups[i].count = 0;
  }
  pthread_mutex_unlock(&props.lock);
  if (id == 0) fail("Too many property groups");
  return id;
}

EXPORT void SDL_DestroyProperties(uint32_t id) {
  pthread_mutex_lock(&props.lock);
  property_group *group = property_group_of(id);
  if (group != NULL) {
    for (int i = 0; i < group->count; i++) property_clear(&group->items[i]);
    group->id = 0;
    group->count = 0;
  }
  pthread_mutex_unlock(&props.lock);
}

// Sets one value; `text` is copied, cut at PROPERTY_TEXT bytes.
static bool property_set(uint32_t id, const char *name, int kind, int64_t number, float decimal,
                         bool flag, const char *text, void *pointer) {
  char *copy = NULL;
  if (kind == PROPERTY_STRING && text != NULL) {
    copy = copy_text(text, PROPERTY_TEXT);
    if (copy == NULL) return fail("Out of memory");
  }
  pthread_mutex_lock(&props.lock);
  property *item = property_of(property_group_of(id), name, true);
  if (item != NULL) {
    property_clear(item);
    // A string or pointer set to NULL takes the value away, as in SDL.
    if ((kind == PROPERTY_STRING && copy == NULL) || (kind == PROPERTY_POINTER && !pointer)) {
      kind = 0;
    }
    item->kind = kind;
    item->number = number;
    item->decimal = decimal;
    item->flag = flag;
    item->text = copy;
    item->pointer = pointer;
    copy = NULL;
  }
  pthread_mutex_unlock(&props.lock);
  free(copy);
  return item != NULL ? true : fail("No room for the property");
}

EXPORT bool SDL_SetBooleanProperty(uint32_t id, const char *name, bool value) {
  return property_set(id, name, PROPERTY_BOOLEAN, 0, 0, value, NULL, NULL);
}
EXPORT bool SDL_SetNumberProperty(uint32_t id, const char *name, int64_t value) {
  return property_set(id, name, PROPERTY_NUMBER, value, 0, false, NULL, NULL);
}
EXPORT bool SDL_SetFloatProperty(uint32_t id, const char *name, float value) {
  return property_set(id, name, PROPERTY_FLOAT, 0, value, false, NULL, NULL);
}
EXPORT bool SDL_SetStringProperty(uint32_t id, const char *name, const char *value) {
  return property_set(id, name, PROPERTY_STRING, 0, 0, false, value, NULL);
}
EXPORT bool SDL_SetPointerProperty(uint32_t id, const char *name, void *value) {
  return property_set(id, name, PROPERTY_POINTER, 0, 0, false, NULL, value);
}

// A copy of the value `name`, kind 0 when there is none.
static property property_get(uint32_t id, const char *name) {
  property out = {0};
  pthread_mutex_lock(&props.lock);
  property *item = property_of(property_group_of(id), name, false);
  if (item != NULL) out = *item;
  pthread_mutex_unlock(&props.lock);
  return out;
}

EXPORT bool SDL_HasProperty(uint32_t id, const char *name) {
  return property_get(id, name).kind != 0;
}
EXPORT bool SDL_GetBooleanProperty(uint32_t id, const char *name, bool fallback) {
  property item = property_get(id, name);
  return item.kind == PROPERTY_BOOLEAN ? item.flag : fallback;
}
EXPORT int64_t SDL_GetNumberProperty(uint32_t id, const char *name, int64_t fallback) {
  property item = property_get(id, name);
  return item.kind == PROPERTY_NUMBER ? item.number : fallback;
}
EXPORT float SDL_GetFloatProperty(uint32_t id, const char *name, float fallback) {
  property item = property_get(id, name);
  return item.kind == PROPERTY_FLOAT ? item.decimal : fallback;
}
// The text stays the group's: valid until its value changes or the group goes, as in SDL.
EXPORT const char *SDL_GetStringProperty(uint32_t id, const char *name, const char *fallback) {
  property item = property_get(id, name);
  return item.kind == PROPERTY_STRING ? item.text : fallback;
}
EXPORT void *SDL_GetPointerProperty(uint32_t id, const char *name, void *fallback) {
  property item = property_get(id, name);
  return item.kind == PROPERTY_POINTER ? item.pointer : fallback;
}

EXPORT bool SDL_StopTextInput(void *w) {
  (void)w;
  sdl.text_input = 0;
  return true;
}
EXPORT bool SDL_TextInputActive(void *w) {
  (void)w;
  return sdl.text_input != 0;
}
EXPORT bool SDL_ClearComposition(void *w) {
  (void)w;
  return true;
}
// Where the game's text field is: the game screen keeps it above the phone's keyboard
// (gamehost_set_text_area). A missing or empty area says none.
EXPORT bool SDL_SetTextInputArea(void *w, const sdl_rect *rect, int cursor) {
  (void)w;
  if (rect && rect->w > 0 && rect->h > 0 && rect->y >= 0 && rect->y <= 1000000 - rect->h) {
    sdl.text_area = *rect;
    sdl.text_cursor = cursor;
    gamehost_set_text_area(rect->y + rect->h);
  } else {
    memset(&sdl.text_area, 0, sizeof sdl.text_area);
    sdl.text_cursor = 0;
    gamehost_set_text_area(-1);
  }
  return true;
}
EXPORT bool SDL_GetTextInputArea(void *w, sdl_rect *rect, int *cursor) {
  (void)w;
  if (rect) *rect = sdl.text_area;
  if (cursor) *cursor = sdl.text_cursor;
  return true;
}
EXPORT bool SDL_HasScreenKeyboardSupport(void) { return false; }
EXPORT bool SDL_ScreenKeyboardShown(void *w) {
  (void)w;
  return false;
}

// ---------------------------------------------------------------------------------------
// Initialisation and the display: the phone's screen.

// A mode at the refresh rate the game screen asked Android for, in whole hertz.
static void set_rate(display_mode *mode) {
  int hz = gamehost_refresh_rate();
  mode->refresh_rate = (float)hz;
  mode->refresh_rate_numerator = hz;
  mode->refresh_rate_denominator = 1;
}

EXPORT bool SDL_Init(uint32_t flags) {
  SDL_GetTicksNS();
  if ((flags & SDL_INIT_VIDEO) && !(sdl.ready & SDL_INIT_VIDEO)) {
    if (!load_egl()) return fail("The game's OpenGL does not load");
    // The screen's size for the display: the activity's window, which is there by now.
    display_mode mode = {DISPLAY_ID, SDL_PIXELFORMAT_XBGR8888, 1920, 1080, 1.0f, 60.0f, 60, 1, NULL};
    set_rate(&mode);
    ANativeWindow *native = gamehost_window_wait(10);
    if (native != NULL) {
      if (ANativeWindow_getWidth(native) > 0) mode.w = ANativeWindow_getWidth(native);
      if (ANativeWindow_getHeight(native) > 0) mode.h = ANativeWindow_getHeight(native);
      gamehost_window_release(native);
    }
    sdl.mode = mode;
    sdl.swap_interval = 1;
    flags |= SDL_INIT_EVENTS;
  }
  sdl.ready |= flags;
  return true;
}

EXPORT bool SDL_InitSubSystem(uint32_t flags) { return SDL_Init(flags); }
EXPORT uint32_t SDL_WasInit(uint32_t flags) { return flags ? sdl.ready & flags : sdl.ready; }
EXPORT void SDL_QuitSubSystem(uint32_t flags) { (void)flags; }
EXPORT bool SDL_IsMainThread(void) { return true; }

EXPORT void SDL_DestroyWindow(void *w);

EXPORT bool SDL_GL_DestroyContext(void *context);

EXPORT void SDL_Quit(void) {
  for (int i = 0; i < MAX_WINDOWS; i++) {
    if (sdl.windows[i] != NULL) SDL_DestroyWindow(sdl.windows[i]);
  }
  for (int i = 0; i < MAX_CONTEXTS; i++) {
    if (sdl.contexts[i] != EGL_NO_CONTEXT) SDL_GL_DestroyContext(sdl.contexts[i]);
  }
  free(sdl.clipboard);
  sdl.clipboard = NULL;
  sdl.count = 0;
  sdl.ready = 0;
}

static bool display_ok(uint32_t id) {
  if (!(sdl.ready & SDL_INIT_VIDEO)) return fail("Video subsystem has not been initialized");
  if (id != DISPLAY_ID) return fail("Invalid display");
  return true;
}

EXPORT uint32_t SDL_GetPrimaryDisplay(void) { return (sdl.ready & SDL_INIT_VIDEO) ? DISPLAY_ID : 0; }

EXPORT uint32_t *SDL_GetDisplays(int *count) {
  if (count) *count = 0;
  if (!display_ok(DISPLAY_ID)) return NULL;
  uint32_t *displays = calloc(2, sizeof *displays);
  if (displays == NULL) return NULL;
  displays[0] = DISPLAY_ID;
  if (count) *count = 1;
  return displays;
}

EXPORT const char *SDL_GetDisplayName(uint32_t id) { return display_ok(id) ? "Screen" : NULL; }

EXPORT bool SDL_GetDisplayBounds(uint32_t id, sdl_rect *rect) {
  if (!display_ok(id)) return false;
  if (rect == NULL) return fail("Parameter 'rect' is invalid");
  *rect = (sdl_rect){0, 0, sdl.mode.w, sdl.mode.h};
  return true;
}

EXPORT bool SDL_GetDisplayUsableBounds(uint32_t id, sdl_rect *rect) {
  return SDL_GetDisplayBounds(id, rect);
}

EXPORT float SDL_GetDisplayContentScale(uint32_t id) { return display_ok(id) ? 1.0f : 0.0f; }

// The screen's mode at the refresh rate the game screen asked Android for.
static const display_mode *mode_now(uint32_t id) {
  if (!display_ok(id)) return NULL;
  set_rate(&sdl.mode);
  return &sdl.mode;
}

EXPORT const display_mode *SDL_GetDesktopDisplayMode(uint32_t id) { return mode_now(id); }

EXPORT const display_mode *SDL_GetCurrentDisplayMode(uint32_t id) { return mode_now(id); }

// One mode: the screen as it is. SDL hands back one block, the list then the modes.
EXPORT display_mode **SDL_GetFullscreenDisplayModes(uint32_t id, int *count) {
  if (count) *count = 0;
  if (!display_ok(id)) return NULL;
  struct {
    display_mode *list[2];
    display_mode mode;
  } *block = calloc(1, sizeof *block);
  if (block == NULL) return NULL;
  set_rate(&sdl.mode);
  block->mode = sdl.mode;
  block->list[0] = &block->mode;
  if (count) *count = 1;
  return block->list;
}

EXPORT bool SDL_GetClosestFullscreenDisplayMode(uint32_t id, int w, int h, float refresh,
                                                bool high_density, display_mode *closest) {
  (void)w, (void)h, (void)refresh, (void)high_density;
  if (!display_ok(id)) return false;
  if (closest == NULL) return fail("Parameter 'closest' is invalid");
  set_rate(&sdl.mode);
  *closest = sdl.mode;
  return true;
}

static window *as_window(void *w);
EXPORT uint32_t SDL_GetDisplayForWindow(void *w) { return as_window(w) ? DISPLAY_ID : 0; }

EXPORT const char *SDL_GetCurrentVideoDriver(void) {
  return (sdl.ready & SDL_INIT_VIDEO) ? "android" : NULL;
}

EXPORT int SDL_GetNumVideoDrivers(void) { return 1; }
EXPORT const char *SDL_GetVideoDriver(int index) { return index == 0 ? "android" : NULL; }

EXPORT const pixel_format_details *SDL_GetPixelFormatDetails(uint32_t format) {
  static const pixel_format_details xbgr = {SDL_PIXELFORMAT_XBGR8888, 24, 4, {0, 0},
                                            0x000000FFu, 0x0000FF00u, 0x00FF0000u, 0,
                                            8, 8, 8, 0, 0, 8, 16, 0};
  static const pixel_format_details abgr = {SDL_PIXELFORMAT_ABGR8888, 32, 4, {0, 0},
                                            0x000000FFu, 0x0000FF00u, 0x00FF0000u, 0xFF000000u,
                                            8, 8, 8, 8, 0, 8, 16, 24};
  if (format == SDL_PIXELFORMAT_XBGR8888) return &xbgr;
  if (format == SDL_PIXELFORMAT_ABGR8888) return &abgr;
  fail("Unknown pixel format");
  return NULL;
}

// Surfaces: only what the game's window icon needs, which the phone does not show.
EXPORT sdl_surface *SDL_CreateSurfaceFrom(int w, int h, uint32_t format, void *pixels, int pitch) {
  if (w < 0 || h < 0 || w > 16384 || h > 16384) {
    fail("Parameter 'width' or 'height' is invalid");
    return NULL;
  }
  sdl_surface *surface = calloc(1, sizeof *surface);
  if (surface == NULL) return NULL;
  surface->flags = 0x2;  // SDL_SURFACE_PREALLOCATED
  surface->format = format;
  surface->w = w;
  surface->h = h;
  surface->pitch = pitch;
  surface->pixels = pixels;
  surface->refcount = 1;
  return surface;
}

// A surface with pixels of its own (Cleanroom's window icon, stage 6): the packed
// formats of 1 to 4 bytes a pixel only, zeroed, at most 16384 on a side.
EXPORT sdl_surface *SDL_CreateSurface(int w, int h, uint32_t format) {
  uint32_t bytes = format & 0xFFu;
  bool fourcc = format != 0 && ((format >> 28) & 0x0Fu) != 1;
  if (fourcc || bytes < 1 || bytes > 4) {
    fail("Unknown pixel format");
    return NULL;
  }
  if (w < 0 || h < 0 || w > 16384 || h > 16384) {
    fail("Parameter 'width' or 'height' is invalid");
    return NULL;
  }
  sdl_surface *surface = calloc(1, sizeof *surface);
  if (surface == NULL) return NULL;
  size_t pitch = (size_t)w * bytes;
  if (w > 0 && h > 0) {
    surface->pixels = calloc((size_t)h, pitch);
    if (surface->pixels == NULL) {
      free(surface);
      return NULL;
    }
  }
  surface->format = format;
  surface->w = w;
  surface->h = h;
  surface->pitch = (int)pitch;
  surface->refcount = 1;
  return surface;
}

EXPORT void SDL_DestroySurface(sdl_surface *surface) {
  if (surface == NULL || --surface->refcount > 0) return;
  if (!(surface->flags & 0x2)) free(surface->pixels);  // not SDL_SURFACE_PREALLOCATED
  free(surface);
}

// Mirrors a surface's pixels in place (lwjgl3ify turns LWJGL 2 cursor images, which are
// bottom-up, this way): SDL_FLIP_HORIZONTAL 1, SDL_FLIP_VERTICAL 2, of 1 to 4 bytes a pixel.
EXPORT bool SDL_FlipSurface(sdl_surface *surface, int flip) {
  if (surface == NULL) return fail("Parameter 'surface' is invalid");
  if (flip < 0 || flip > 3) return fail("Parameter 'flip' is invalid");
  size_t bytes = surface->format & 0xFFu;
  if (bytes < 1 || bytes > 4) return fail("Unknown pixel format");
  if (surface->w <= 0 || surface->h <= 0 || surface->pixels == NULL) return true;
  size_t row = (size_t)surface->w * bytes;
  if (surface->pitch < 0 || (size_t)surface->pitch < row) return fail("Invalid surface pitch");
  size_t pitch = (size_t)surface->pitch;
  unsigned char *pixels = surface->pixels;
  if (flip & 1) {
    for (int y = 0; y < surface->h; y++) {
      unsigned char *line = pixels + (size_t)y * pitch;
      for (size_t l = 0, r = row - bytes; l < r; l += bytes, r -= bytes) {
        unsigned char pixel[4];
        memcpy(pixel, line + l, bytes);
        memcpy(line + l, line + r, bytes);
        memcpy(line + r, pixel, bytes);
      }
    }
  }
  if (flip & 2) {
    unsigned char *spare = malloc(row);
    if (spare == NULL) return fail("Out of memory");
    for (int top = 0, bottom = surface->h - 1; top < bottom; top++, bottom--) {
      unsigned char *a = pixels + (size_t)top * pitch;
      unsigned char *b = pixels + (size_t)bottom * pitch;
      memcpy(spare, a, row);
      memcpy(a, b, row);
      memcpy(b, spare, row);
    }
    free(spare);
  }
  return true;
}

// Our surfaces never need locking: their pixels are always there.
EXPORT bool SDL_LockSurface(sdl_surface *surface) { return surface != NULL; }
EXPORT void SDL_UnlockSurface(sdl_surface *surface) { (void)surface; }

EXPORT bool SDL_AddSurfaceAlternateImage(sdl_surface *surface, sdl_surface *image) {
  (void)image;
  return surface != NULL;
}

// ---------------------------------------------------------------------------------------
// The window.

static window *as_window(void *w) {
  if (w != NULL) {
    for (int i = 0; i < MAX_WINDOWS; i++) {
      if (sdl.windows[i] == w) return (window *)w;
    }
  }
  fail("Invalid window");
  return NULL;
}

static uint32_t screen_id(void) { return sdl.window ? sdl.window->id : 0; }

static int clamp_size(int value) { return value < 1 ? 1 : value > 4096 ? 4096 : value; }

// The screen's window: it takes the activity's surface and the screen's size.
static void take_screen(window *d) {
  sdl.window = d;
  d->hidden = 0;
  d->generation = gamehost_window_generation() - 1;  // follow_window takes it now
  follow_window(d);
  if (d->native == NULL) LOG_ERROR("sdl: the game's window has no screen yet");
  if (d->width == 0 || d->native == NULL) {
    d->width = sdl.mode.w;
    d->height = sdl.mode.h;
  }
  d->cursor_x = (float)d->width / 2.0f;
  d->cursor_y = (float)d->height / 2.0f;
}

EXPORT void *SDL_CreateWindow(const char *title, int w, int h, uint64_t flags) {
  if (!(sdl.ready & SDL_INIT_VIDEO)) {
    fail("Video subsystem has not been initialized");
    return NULL;
  }
  int hidden = (flags & SDL_WINDOW_HIDDEN) != 0;
  if (!hidden && sdl.window != NULL) {
    fail("The phone has one game window on the screen");
    return NULL;
  }
  int slot = -1;
  for (int i = 0; i < MAX_WINDOWS && slot < 0; i++) {
    if (sdl.windows[i] == NULL) slot = i;
  }
  if (slot < 0) {
    fail("Too many windows");
    return NULL;
  }
  int vulkan = (flags & SDL_WINDOW_VULKAN) != 0;
  if (!vulkan && !start_egl()) {
    fail("EGL does not start");
    return NULL;
  }
  window *created = calloc(1, sizeof *created);
  if (created == NULL) return NULL;
  created->title = copy_text(title ? title : "", 1024);
  if (++sdl.last_window_id == 0) sdl.last_window_id = 1;
  created->id = sdl.last_window_id;
  created->focused = 1;
  created->fullscreen = 1;
  created->surface = EGL_NO_SURFACE;
  created->vulkan = vulkan;
  // A Vulkan window's frames do not pass SDL_GL_SwapWindow: it takes the screen's size
  // at once.
  created->settled = vulkan || w <= 0 || h <= 0;
  created->asked_width = clamp_size(w);
  created->asked_height = clamp_size(h);
  sdl.windows[slot] = created;
  if (hidden) {
    created->hidden = 1;
    created->width = clamp_size(w);
    created->height = clamp_size(h);
    follow_window(created);
    if (!vulkan && created->surface == EGL_NO_SURFACE) {
      sdl.windows[slot] = NULL;
      free(created->title);
      free(created);
      fail("No surface for a hidden window");
      return NULL;
    }
  } else {
    take_screen(created);
  }
  return created;
}

// A window from a property group (lwjgl3ify): its title, size and the flags the phone's
// window reads (hidden, Vulkan), from SDL's create properties. Its place, border and
// pixel density do not apply: the game window fills the screen.
EXPORT void *SDL_CreateWindowWithProperties(uint32_t id) {
  if (property_group_of_ok(id) == false) {
    fail("Invalid properties");
    return NULL;
  }
  uint64_t flags = (uint64_t)SDL_GetNumberProperty(id, "SDL.window.create.flags", 0);
  if (SDL_GetBooleanProperty(id, "SDL.window.create.hidden", false)) flags |= SDL_WINDOW_HIDDEN;
  if (SDL_GetBooleanProperty(id, "SDL.window.create.opengl", false)) flags |= SDL_WINDOW_OPENGL;
  if (SDL_GetBooleanProperty(id, "SDL.window.create.vulkan", false)) flags |= SDL_WINDOW_VULKAN;
  int64_t w = SDL_GetNumberProperty(id, "SDL.window.create.width", 0);
  int64_t h = SDL_GetNumberProperty(id, "SDL.window.create.height", 0);
  if (w < 0 || w > 65535 || h < 0 || h > 65535) {
    fail("Window size out of range");
    return NULL;
  }
  // The title is copied by SDL_CreateWindow while the group still holds it.
  pthread_mutex_lock(&props.lock);
  property *title = property_of(property_group_of(id), "SDL.window.create.title", false);
  char *copy = title != NULL && title->kind == PROPERTY_STRING ? copy_text(title->text, 1024) : NULL;
  pthread_mutex_unlock(&props.lock);
  void *made = SDL_CreateWindow(copy ? copy : "", (int)w, (int)h, flags);
  free(copy);
  return made;
}

EXPORT void SDL_DestroyWindow(void *w) {
  window *d = as_window(w);
  if (d == NULL) return;
  if (current == d) {
    egl.MakeCurrent(sdl.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    current = NULL;
    current_context = EGL_NO_CONTEXT;
  }
  if (d->surface != EGL_NO_SURFACE) egl.DestroySurface(sdl.display, d->surface);
  gamehost_window_release(d->native);
  for (int i = 0; i < MAX_WINDOWS; i++) {
    if (sdl.windows[i] == d) sdl.windows[i] = NULL;
  }
  if (sdl.window == d) {
    sdl.window = NULL;
    gamehost_set_grabbed(0);
    // Events of the window it was are dropped with it.
    sdl.count = 0;
  }
  free(d->title);
  free(d);
}

EXPORT uint32_t SDL_GetWindowID(void *w) {
  window *d = as_window(w);
  return d ? d->id : 0;
}

EXPORT void *SDL_GetWindowFromID(uint32_t id) {
  for (int i = 0; i < MAX_WINDOWS && id != 0; i++) {
    if (sdl.windows[i] != NULL && sdl.windows[i]->id == id) return sdl.windows[i];
  }
  return NULL;
}

EXPORT uint64_t SDL_GetWindowFlags(void *w) {
  window *d = as_window(w);
  if (d == NULL) return 0;
  uint64_t flags = (d->vulkan ? SDL_WINDOW_VULKAN : SDL_WINDOW_OPENGL) | SDL_WINDOW_MOUSE_FOCUS;
  if (d->fullscreen) flags |= SDL_WINDOW_FULLSCREEN;
  if (d->focused) flags |= SDL_WINDOW_INPUT_FOCUS;
  if (d->hidden) flags |= SDL_WINDOW_HIDDEN;
  else if (d->native == NULL) flags |= SDL_WINDOW_MINIMIZED;
  if (d->relative) flags |= SDL_WINDOW_MOUSE_RELATIVE_MODE | SDL_WINDOW_MOUSE_GRABBED;
  return flags;
}

// A taskbar's progress bar, which Cleanroom 0.7 sets while the game loads: a phone has
// none, so it is taken and not shown.
EXPORT bool SDL_SetWindowProgressState(void *w, int state) {
  (void)state;
  return as_window(w) != NULL;
}
EXPORT bool SDL_SetWindowProgressValue(void *w, float value) {
  (void)value;
  return as_window(w) != NULL;
}

EXPORT bool SDL_SetWindowTitle(void *w, const char *title) {
  window *d = as_window(w);
  if (d == NULL) return false;
  char *copy = copy_text(title ? title : "", 1024);
  if (copy == NULL) return fail("Out of memory");
  free(d->title);
  d->title = copy;
  return true;
}

EXPORT const char *SDL_GetWindowTitle(void *w) {
  window *d = as_window(w);
  return d ? d->title : "";
}

EXPORT bool SDL_SetWindowIcon(void *w, sdl_surface *icon) {
  (void)icon;
  return as_window(w) != NULL;
}

EXPORT bool SDL_GetWindowPosition(void *w, int *x, int *y) {
  if (x) *x = 0;
  if (y) *y = 0;
  return as_window(w) != NULL;
}

EXPORT bool SDL_GetWindowSize(void *w, int *width, int *height) {
  window *d = as_window(w);
  int asked = d != NULL && !d->hidden && !d->settled;
  if (width) *width = d ? (asked ? d->asked_width : d->width) : 0;
  if (height) *height = d ? (asked ? d->asked_height : d->height) : 0;
  return d != NULL;
}

EXPORT bool SDL_GetWindowSizeInPixels(void *w, int *width, int *height) {
  return SDL_GetWindowSize(w, width, height);
}

EXPORT float SDL_GetWindowPixelDensity(void *w) { return as_window(w) ? 1.0f : 0.0f; }
EXPORT float SDL_GetWindowDisplayScale(void *w) { return as_window(w) ? 1.0f : 0.0f; }

// The game is always full-screen on the phone: placing and sizing the window change
// nothing and succeed, as a window manager that keeps its own layout does.
EXPORT bool SDL_SetWindowPosition(void *w, int x, int y) {
  (void)x, (void)y;
  return as_window(w) != NULL;
}
EXPORT bool SDL_SetWindowSize(void *w, int width, int height) {
  (void)width, (void)height;
  return as_window(w) != NULL;
}
EXPORT bool SDL_SetWindowMinimumSize(void *w, int width, int height) {
  (void)width, (void)height;
  return as_window(w) != NULL;
}
EXPORT bool SDL_SetWindowMaximumSize(void *w, int width, int height) {
  (void)width, (void)height;
  return as_window(w) != NULL;
}
EXPORT bool SDL_SetWindowBordered(void *w, bool bordered) {
  (void)bordered;
  return as_window(w) != NULL;
}
EXPORT bool SDL_SetWindowResizable(void *w, bool resizable) {
  (void)resizable;
  return as_window(w) != NULL;
}
// A hidden window shown takes the screen when no other window has it.
EXPORT bool SDL_ShowWindow(void *w) {
  window *d = as_window(w);
  if (d == NULL) return false;
  if (!d->hidden) return true;
  if (sdl.window != NULL) return fail("The phone has one game window on the screen");
  if (d->vulkan) {
    d->width = 0;
    take_screen(d);
    return true;
  }
  int was_current = current == d;
  if (was_current) egl.MakeCurrent(sdl.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
  if (d->surface != EGL_NO_SURFACE) egl.DestroySurface(sdl.display, d->surface);
  d->surface = EGL_NO_SURFACE;
  d->width = 0;
  take_screen(d);
  if (was_current) egl.MakeCurrent(sdl.display, d->surface, d->surface, current_context);
  return true;
}
EXPORT bool SDL_HideWindow(void *w) { return as_window(w) != NULL; }
EXPORT bool SDL_RaiseWindow(void *w) { return as_window(w) != NULL; }
EXPORT bool SDL_MaximizeWindow(void *w) { return as_window(w) != NULL; }
EXPORT bool SDL_MinimizeWindow(void *w) { return as_window(w) != NULL; }
EXPORT bool SDL_RestoreWindow(void *w) { return as_window(w) != NULL; }
EXPORT bool SDL_SyncWindow(void *w) { return as_window(w) != NULL; }

EXPORT bool SDL_SetWindowFullscreen(void *w, bool fullscreen) {
  window *d = as_window(w);
  if (d == NULL) return false;
  d->fullscreen = fullscreen ? 1 : 0;
  return true;
}

EXPORT bool SDL_SetWindowFullscreenMode(void *w, const display_mode *mode) {
  window *d = as_window(w);
  if (d == NULL) return false;
  d->has_fullscreen_mode = mode != NULL;
  if (mode != NULL) d->fullscreen_mode = sdl.mode;  // the only mode there is
  return true;
}

EXPORT const display_mode *SDL_GetWindowFullscreenMode(void *w) {
  window *d = as_window(w);
  if (d == NULL || !d->has_fullscreen_mode) return NULL;
  return &d->fullscreen_mode;
}

EXPORT bool SDL_SetWindowMouseGrab(void *w, bool grabbed) {
  (void)grabbed;
  return as_window(w) != NULL;
}

EXPORT bool SDL_SetWindowKeyboardGrab(void *w, bool grabbed) {
  (void)grabbed;
  return as_window(w) != NULL;
}

// ---------------------------------------------------------------------------------------
// OpenGL: an OpenGL ES context on which MobileGlues or gl4es gives the game desktop OpenGL.

// The game names LWJGL's OpenGL library, which is MobileGlues or gl4es here; without a
// name, the one the launcher chose.
EXPORT bool SDL_GL_LoadLibrary(const char *path) {
  if (!load_egl()) return fail("The game's OpenGL does not load");
  if (sdl.gl != NULL || path == NULL) return true;
  void *gl = dlopen(path, RTLD_NOW | RTLD_LOCAL);
  if (gl == NULL) return fail("The OpenGL library does not load");
  if (dlsym(gl, "glGetError") == NULL) {
    dlclose(gl);
    return fail("That library has no OpenGL");
  }
  sdl.gl = gl;
  return true;
}

// gl4es belongs to load_egl, which keeps it loaded with the EGL whose lookup points into
// it (egl.glx_get_proc_address), so only a library the game named goes.
EXPORT void SDL_GL_UnloadLibrary(void) {
  if (sdl.gl4es) return;
  if (sdl.gl != NULL) dlclose(sdl.gl);
  sdl.gl = NULL;
}

// As LWJGL's own OpenGL loader on Linux finds functions: GLX's lookup, then the library.
EXPORT sdl_proc SDL_GL_GetProcAddress(const char *name) {
  if (name == NULL || sdl.egl == NULL) return NULL;
  void *found = egl.glx_get_proc_address ? egl.glx_get_proc_address(name) : NULL;
  if (found == NULL && sdl.gl != NULL) found = dlsym(sdl.gl, name);
  if (found == NULL) found = mg_symbol(name);
  if (found == NULL) found = (void *)egl.GetProcAddress(name);
  return (sdl_proc)found;
}

EXPORT sdl_proc SDL_EGL_GetProcAddress(const char *name) {
  return name != NULL && sdl.egl != NULL ? (sdl_proc)egl.GetProcAddress(name) : NULL;
}

EXPORT bool SDL_GL_ExtensionSupported(const char *extension) {
  if (current == NULL || extension == NULL) return false;
  typedef const unsigned char *(*get_stringi_fn)(unsigned, unsigned);
  typedef void (*get_integerv_fn)(unsigned, int *);
  get_stringi_fn get_stringi = (get_stringi_fn)SDL_GL_GetProcAddress("glGetStringi");
  get_integerv_fn get_integerv = (get_integerv_fn)SDL_GL_GetProcAddress("glGetIntegerv");
  if (get_stringi == NULL || get_integerv == NULL) return false;
  int count = 0;
  get_integerv(0x821D, &count);  // GL_NUM_EXTENSIONS
  for (int i = 0; i < count && i < 4096; i++) {
    const unsigned char *name = get_stringi(0x1F03, (unsigned)i);  // GL_EXTENSIONS
    if (name != NULL && strcmp((const char *)name, extension) == 0) return true;
  }
  return false;
}

EXPORT void SDL_GL_ResetAttributes(void) { memset(sdl.gl_attributes, 0, sizeof sdl.gl_attributes); }

EXPORT bool SDL_GL_SetAttribute(int attribute, int value) {
  if (attribute < 0 || attribute >= GL_ATTRIBUTES) return fail("Unknown OpenGL attribute");
  sdl.gl_attributes[attribute] = value;
  return true;
}

// What the context has: what the game asked for (MobileGlues gives desktop OpenGL on top
// of OpenGL ES 3), or gl4es' OpenGL 2.1 with the fixed pipeline, with the buffers EGL chose.
EXPORT bool SDL_GL_GetAttribute(int attribute, int *value) {
  if (value == NULL) return fail("Parameter 'value' is invalid");
  *value = 0;
  if (attribute < 0 || attribute >= GL_ATTRIBUTES) return fail("Unknown OpenGL attribute");
  if (sdl.gl4es && (attribute == SDL_GL_CONTEXT_MAJOR_VERSION ||
                    attribute == SDL_GL_CONTEXT_MINOR_VERSION ||
                    attribute == SDL_GL_CONTEXT_PROFILE_MASK)) {
    // OpenGL 2.1, compatibility profile (SDL_GL_CONTEXT_PROFILE_COMPATIBILITY, 2).
    *value = attribute == SDL_GL_CONTEXT_MAJOR_VERSION ? 2 : attribute == SDL_GL_CONTEXT_MINOR_VERSION ? 1 : 2;
    return true;
  }
  switch (attribute) {
    case 0: case 1: case 2: case 3: *value = 8; break;
    case 4: *value = 32; break;
    case SDL_GL_DOUBLEBUFFER: *value = 1; break;
    case SDL_GL_DEPTH_SIZE: *value = 24; break;
    case 7: *value = 8; break;
    case 15: *value = 1; break;
    case SDL_GL_CONTEXT_MAJOR_VERSION:
      *value = sdl.gl_attributes[attribute] ? sdl.gl_attributes[attribute] : 3;
      break;
    case SDL_GL_CONTEXT_MINOR_VERSION:
      *value = sdl.gl_attributes[SDL_GL_CONTEXT_MAJOR_VERSION] ? sdl.gl_attributes[attribute] : 2;
      break;
    case SDL_GL_CONTEXT_PROFILE_MASK:
      *value = sdl.gl_attributes[attribute] ? sdl.gl_attributes[attribute] : 1;  // core
      break;
    default: *value = sdl.gl_attributes[attribute]; break;
  }
  return true;
}

EXPORT bool SDL_GL_MakeCurrent(void *w, void *context);

static int context_slot(void *context) {
  for (int i = 0; i < MAX_CONTEXTS && context != NULL; i++) {
    if (sdl.contexts[i] == context) return i;
  }
  return -1;
}

// SDL makes a new context current on its window. Contexts share their objects with the
// one current then, when the game asks (SDL_GL_SHARE_WITH_CURRENT_CONTEXT).
EXPORT void *SDL_GL_CreateContext(void *w) {
  window *d = as_window(w);
  if (d == NULL) return NULL;
  int slot = -1;
  for (int i = 0; i < MAX_CONTEXTS && slot < 0; i++) {
    if (sdl.contexts[i] == EGL_NO_CONTEXT) slot = i;
  }
  if (slot < 0) {
    fail("Too many OpenGL contexts");
    return NULL;
  }
  EGLContext share = sdl.gl_attributes[SDL_GL_SHARE_WITH_CURRENT_CONTEXT] ? current_context
                                                                          : EGL_NO_CONTEXT;
  // EGL_CONTEXT_CLIENT_VERSION: OpenGL ES 3 for MobileGlues, 2 for gl4es.
  const EGLint attributes[] = {0x3098, sdl.gl4es ? 2 : 3, EGL_NONE};
  EGLContext context = egl.CreateContext(sdl.display, sdl.config, share, attributes);
  if (context == EGL_NO_CONTEXT) {
    fail("No OpenGL ES context");
    return NULL;
  }
  sdl.contexts[slot] = context;
  if (!SDL_GL_MakeCurrent(d, context)) {
    egl.DestroyContext(sdl.display, context);
    sdl.contexts[slot] = EGL_NO_CONTEXT;
    return NULL;
  }
  return context;
}

EXPORT bool SDL_GL_MakeCurrent(void *w, void *context) {
  if (context == NULL) {
    egl.MakeCurrent(sdl.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    current = NULL;
    current_context = EGL_NO_CONTEXT;
    return true;
  }
  if (context_slot(context) < 0) return fail("Invalid OpenGL context");
  window *d = as_window(w);
  if (d == NULL) return false;
  follow_window(d);
  if (!egl.MakeCurrent(sdl.display, d->surface, d->surface, context)) {
    return fail("The context does not become current");
  }
  current = d;
  current_context = context;
  egl.SwapInterval(sdl.display, sdl.swap_interval);
  return true;
}

EXPORT void *SDL_GL_GetCurrentWindow(void) { return current; }
EXPORT void *SDL_GL_GetCurrentContext(void) { return current_context; }

EXPORT bool SDL_GL_DestroyContext(void *context) {
  int slot = context_slot(context);
  if (slot < 0) return fail("Invalid OpenGL context");
  if (current_context == context) {
    egl.MakeCurrent(sdl.display, EGL_NO_SURFACE, EGL_NO_SURFACE, EGL_NO_CONTEXT);
    current = NULL;
    current_context = EGL_NO_CONTEXT;
  }
  egl.DestroyContext(sdl.display, sdl.contexts[slot]);
  sdl.contexts[slot] = EGL_NO_CONTEXT;
  return true;
}

// Adaptive sync (-1) is not in EGL: SDL then answers false and the game asks again.
EXPORT bool SDL_GL_SetSwapInterval(int interval) {
  if (interval < 0) return fail("Adaptive vsync is not supported");
  if (current == NULL) return fail("No OpenGL context has been made current");
  sdl.swap_interval = interval > 4 ? 4 : interval;
  egl.SwapInterval(sdl.display, sdl.swap_interval);
  return true;
}

EXPORT bool SDL_GL_GetSwapInterval(int *interval) {
  if (interval == NULL) return fail("Parameter 'interval' is invalid");
  *interval = sdl.swap_interval;
  return true;
}

EXPORT bool SDL_GL_SwapWindow(void *w) {
  window *d = as_window(w);
  if (d == NULL) return false;
  if (d->hidden) return true;
  if (current == d) follow_window(d);
  if (d->native == NULL) {
    // Nothing on the screen while the game is in the background: no need to hurry.
    gamehost_frame_shown(0);
    struct timespec pause = {0, 50 * 1000 * 1000};
    nanosleep(&pause, NULL);
    return true;
  }
  gamehost_frame_swapping();
  if (!egl.SwapBuffers(sdl.display, d->surface)) {
    if (!d->swap_failed_logged) {
      EGLint err = egl.GetError();
      LOG_ERROR("sdl: eglSwapBuffers failed: 0x%x", err);
      fprintf(stderr, "sdl: eglSwapBuffers failed: 0x%x\n", err);
      fflush(stderr);
      d->swap_failed_logged = 1;
    }
    // The window went away under the frame: the next call takes the new one.
    d->generation--;
    gamehost_frame_shown(0);
    return true;
  }
  d->swap_failed_logged = 0;
  gamehost_frame_shown(1);
  if (!d->settled) {
    d->settled = 1;
    if (d->width != d->asked_width || d->height != d->asked_height) {
      push_window(SDL_EVENT_WINDOW_RESIZED, d->width, d->height);
      push_window(SDL_EVENT_WINDOW_PIXEL_SIZE_CHANGED, d->width, d->height);
    }
  }
  return true;
}

// Vulkan: the phone's own driver, the
// system's libvulkan.so, never one from the game or a folder it names. LWJGL takes its
// Vulkan functions from this library too (org.lwjgl.vulkan.libname, GameActivity.kt), and
// the game checks that both give one vkGetInstanceProcAddr: ours, below.
//
// The game makes its surface once, but the activity's window comes and goes with the
// screen (background, rotation) and Vulkan cannot move a surface to a new window. So the
// game holds a surface of ours: each call that takes it reaches the driver's surface on
// the window of now, made anew when the window changed. Acquiring an image on a swapchain
// of an older window answers "out of date", and the game makes a new swapchain, on the
// new window; while there is none, the game is told so at once and its frames wait. Each
// image presented counts as a shown frame for the game host, as eglSwapBuffers does.

#define VK_SURFACES 2
#define VK_SWAPCHAINS 8
#define VK_RETIRED 8

typedef struct {
  int used;
  VkSurfaceKHR real;      // on `native`, or VK_NULL_HANDLE while there is no window
  ANativeWindow *native;  // acquired
  uint32_t generation;    // the window's when `real` was made
} vk_surface;

typedef struct {
  VkSwapchainKHR swapchain;
  VkSurfaceKHR real;
  uint32_t generation;
} vk_swapchain;

static struct {
  pthread_mutex_t lock;
  void *library;
  PFN_vkGetInstanceProcAddr instance_proc;
  PFN_vkGetDeviceProcAddr device_proc;
  VkInstance instance;
  PFN_vkCreateAndroidSurfaceKHR create_surface;
  PFN_vkDestroySurfaceKHR destroy_surface;
  PFN_vkGetPhysicalDeviceSurfaceSupportKHR surface_support;
  PFN_vkGetPhysicalDeviceSurfaceCapabilitiesKHR surface_capabilities;
  PFN_vkGetPhysicalDeviceSurfaceFormatsKHR surface_formats;
  PFN_vkGetPhysicalDeviceSurfacePresentModesKHR surface_present_modes;
  PFN_vkCreateSwapchainKHR create_swapchain;
  PFN_vkDestroySwapchainKHR destroy_swapchain;
  PFN_vkAcquireNextImageKHR acquire;
  PFN_vkQueuePresentKHR present;
  PFN_vkEnumerateDeviceExtensionProperties device_extensions;
  PFN_vkCreateDevice create_device;
  PFN_vkGetPhysicalDeviceProperties2 properties2;
  PFN_vkGetPhysicalDeviceProperties2 properties2_khr;
  vk_surface surfaces[VK_SURFACES];
  vk_swapchain swapchains[VK_SWAPCHAINS];
  // Surfaces of windows gone, kept until no swapchain is made on them.
  VkSurfaceKHR retired[VK_RETIRED];
} vk = {.lock = PTHREAD_MUTEX_INITIALIZER};

// Whether the activity has a window now.
static int vk_window_there(int wait_seconds) {
  ANativeWindow *now = gamehost_window_wait(wait_seconds);
  gamehost_window_release(now);
  return now != NULL;
}

static void vk_pause(void) {
  struct timespec pause = {0, 50 * 1000 * 1000};
  nanosleep(&pause, NULL);
}

// One of ours, or NULL for a handle we never gave (the driver then answers for it).
static vk_surface *vk_ours(VkSurfaceKHR handle) {
  for (int i = 0; i < VK_SURFACES; i++) {
    if (vk.surfaces[i].used && (VkSurfaceKHR)(uintptr_t)&vk.surfaces[i] == handle)
      return &vk.surfaces[i];
  }
  return NULL;
}

static int vk_in_use(VkSurfaceKHR real) {
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (vk.swapchains[i].swapchain != VK_NULL_HANDLE && vk.swapchains[i].real == real) return 1;
  }
  return 0;
}

// A driver's surface no swapchain is made on goes now; one still in use waits.
static void vk_retire(VkSurfaceKHR real) {
  if (real == VK_NULL_HANDLE) return;
  if (!vk_in_use(real)) {
    vk.destroy_surface(vk.instance, real, NULL);
    return;
  }
  for (int i = 0; i < VK_RETIRED; i++) {
    if (vk.retired[i] == VK_NULL_HANDLE) {
      vk.retired[i] = real;
      return;
    }
  }
  // More windows gone than kept: the oldest goes, as a lost window's surface.
  vk.destroy_surface(vk.instance, vk.retired[0], NULL);
  memmove(&vk.retired[0], &vk.retired[1], sizeof vk.retired[0] * (VK_RETIRED - 1));
  vk.retired[VK_RETIRED - 1] = real;
}

static void vk_sweep(void) {
  for (int i = 0; i < VK_RETIRED; i++) {
    if (vk.retired[i] != VK_NULL_HANDLE && !vk_in_use(vk.retired[i])) {
      vk.destroy_surface(vk.instance, vk.retired[i], NULL);
      vk.retired[i] = VK_NULL_HANDLE;
    }
  }
}

// The driver's surface on the window of now: VK_NULL_HANDLE while there is none.
static VkSurfaceKHR vk_current(vk_surface *s) {
  uint32_t generation = gamehost_window_generation();
  if (s->real != VK_NULL_HANDLE && s->generation == generation) return s->real;
  vk_retire(s->real);
  s->real = VK_NULL_HANDLE;
  gamehost_window_release(s->native);
  s->native = gamehost_window_wait(0);
  s->generation = generation;
  if (s->native == NULL || vk.create_surface == NULL) return VK_NULL_HANDLE;
  VkAndroidSurfaceCreateInfoKHR info = {
      .sType = VK_STRUCTURE_TYPE_ANDROID_SURFACE_CREATE_INFO_KHR,
      .window = s->native,
  };
  VkSurfaceKHR made = VK_NULL_HANDLE;
  if (vk.create_surface(vk.instance, &info, NULL, &made) != VK_SUCCESS) {
    LOG_ERROR("sdl: no Vulkan surface on the game's window");
    return VK_NULL_HANDLE;
  }
  s->real = made;
  return made;
}

static VkSurfaceKHR vk_real(VkSurfaceKHR handle) {
  vk_surface *s = vk_ours(handle);
  return s ? vk_current(s) : handle;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_support(VkPhysicalDevice device,
                                                         uint32_t family, VkSurfaceKHR surface,
                                                         VkBool32 *supported) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE
                        ? VK_ERROR_SURFACE_LOST_KHR
                        : vk.surface_support(device, family, real, supported);
  pthread_mutex_unlock(&vk.lock);
  return result;
}

// How the swapchains fare, said on the game's output after 300 and 3000 frames: frames
// shown, how many of them and of the acquires Android called suboptimal, and how many
// swapchains the game made. A swapchain made again for every suboptimal frame shows here
// as many swapchains (the screen's turn below was one cause), and the phone lab reads it.
static atomic_int vk_frames, vk_suboptimal, vk_suboptimal_acquired, vk_made;

static void vk_count(VkResult result) {
  if (result == VK_SUBOPTIMAL_KHR) atomic_fetch_add(&vk_suboptimal, 1);
  if (result != VK_SUCCESS && result != VK_SUBOPTIMAL_KHR) return;
  int frames = atomic_fetch_add(&vk_frames, 1) + 1;
  if (frames != 300 && frames != 3000) return;
  printf("gamehost: vulkan frames %d, suboptimal %d, suboptimal acquires %d, swapchains %d\n",
         frames, atomic_load(&vk_suboptimal), atomic_load(&vk_suboptimal_acquired),
         atomic_load(&vk_made));
  fflush(stdout);
}

// The screen's turn: a landscape game on a phone whose screen stands upright
// reads a currentTransform of 90 or 270 degrees, with the extents of the upright screen.
// The game passes that transform on as its swapchain's preTransform, telling Android its
// frames are already turned, but it draws them as it would on a computer: the picture came
// out sideways. So the game reads no turn and the extents of the screen as it shows, and
// its swapchain says no turn (vk_create_swapchain): Android turns the frames itself.
static void vk_upright(VkSurfaceCapabilitiesKHR *c) {
  VkSurfaceTransformFlagBitsKHR turn = c->currentTransform;
  if (turn & (VK_SURFACE_TRANSFORM_ROTATE_90_BIT_KHR | VK_SURFACE_TRANSFORM_ROTATE_270_BIT_KHR |
              VK_SURFACE_TRANSFORM_HORIZONTAL_MIRROR_ROTATE_90_BIT_KHR |
              VK_SURFACE_TRANSFORM_HORIZONTAL_MIRROR_ROTATE_270_BIT_KHR)) {
    VkExtent2D e = c->currentExtent;
    // 0xFFFFFFFF in both means the swapchain sets the size: nothing to turn.
    if (e.width != UINT32_MAX) c->currentExtent = (VkExtent2D){e.height, e.width};
    e = c->minImageExtent;
    c->minImageExtent = (VkExtent2D){e.height, e.width};
    e = c->maxImageExtent;
    c->maxImageExtent = (VkExtent2D){e.height, e.width};
  }
  c->currentTransform = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
  c->supportedTransforms |= VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_capabilities(
    VkPhysicalDevice device, VkSurfaceKHR surface, VkSurfaceCapabilitiesKHR *capabilities) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE
                        ? VK_ERROR_SURFACE_LOST_KHR
                        : vk.surface_capabilities(device, real, capabilities);
  pthread_mutex_unlock(&vk.lock);
  if (result == VK_ERROR_SURFACE_LOST_KHR) vk_pause();
  if (result == VK_SUCCESS && capabilities != NULL) vk_upright(capabilities);
  return result;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_formats(VkPhysicalDevice device,
                                                         VkSurfaceKHR surface, uint32_t *count,
                                                         VkSurfaceFormatKHR *formats) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE ? VK_ERROR_SURFACE_LOST_KHR
                                           : vk.surface_formats(device, real, count, formats);
  pthread_mutex_unlock(&vk.lock);
  return result;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_surface_present_modes(VkPhysicalDevice device,
                                                               VkSurfaceKHR surface,
                                                               uint32_t *count,
                                                               VkPresentModeKHR *modes) {
  pthread_mutex_lock(&vk.lock);
  VkSurfaceKHR real = vk_real(surface);
  VkResult result = real == VK_NULL_HANDLE
                        ? VK_ERROR_SURFACE_LOST_KHR
                        : vk.surface_present_modes(device, real, count, modes);
  pthread_mutex_unlock(&vk.lock);
  return result;
}

static VKAPI_ATTR void VKAPI_CALL vk_destroy_surface(VkInstance instance, VkSurfaceKHR surface,
                                                     const VkAllocationCallbacks *allocator) {
  pthread_mutex_lock(&vk.lock);
  vk_surface *s = vk_ours(surface);
  if (s == NULL) {
    if (surface != VK_NULL_HANDLE && vk.destroy_surface != NULL)
      vk.destroy_surface(instance, surface, allocator);
  } else {
    vk_retire(s->real);
    vk_sweep();
    gamehost_window_release(s->native);
    memset(s, 0, sizeof *s);
  }
  pthread_mutex_unlock(&vk.lock);
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_create_swapchain(VkDevice device,
                                                          const VkSwapchainCreateInfoKHR *info,
                                                          const VkAllocationCallbacks *allocator,
                                                          VkSwapchainKHR *swapchain) {
  if (info == NULL || swapchain == NULL) return VK_ERROR_INITIALIZATION_FAILED;
  pthread_mutex_lock(&vk.lock);
  VkSwapchainCreateInfoKHR mine = *info;
  // No turn of the game's own (vk_upright): Android turns its frames for the screen.
  mine.preTransform = VK_SURFACE_TRANSFORM_IDENTITY_BIT_KHR;
  vk_surface *s = vk_ours(info->surface);
  mine.surface = s ? vk_current(s) : info->surface;
  if (mine.surface == VK_NULL_HANDLE) {
    pthread_mutex_unlock(&vk.lock);
    vk_pause();
    return VK_ERROR_SURFACE_LOST_KHR;
  }
  // An old swapchain hands its images over only on its own window.
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (mine.oldSwapchain != VK_NULL_HANDLE && vk.swapchains[i].swapchain == mine.oldSwapchain &&
        vk.swapchains[i].real != mine.surface)
      mine.oldSwapchain = VK_NULL_HANDLE;
  }
  int slot = -1;
  for (int i = 0; i < VK_SWAPCHAINS && slot < 0; i++) {
    if (vk.swapchains[i].swapchain == VK_NULL_HANDLE) slot = i;
  }
  VkResult result = slot < 0 ? VK_ERROR_OUT_OF_HOST_MEMORY
                             : vk.create_swapchain(device, &mine, allocator, swapchain);
  if (result == VK_SUCCESS) {
    atomic_fetch_add(&vk_made, 1);
    vk.swapchains[slot].swapchain = *swapchain;
    vk.swapchains[slot].real = mine.surface;
    vk.swapchains[slot].generation = s ? s->generation : gamehost_window_generation();
  }
  pthread_mutex_unlock(&vk.lock);
  return result;
}

static VKAPI_ATTR void VKAPI_CALL vk_destroy_swapchain(VkDevice device, VkSwapchainKHR swapchain,
                                                       const VkAllocationCallbacks *allocator) {
  pthread_mutex_lock(&vk.lock);
  vk.destroy_swapchain(device, swapchain, allocator);
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (swapchain != VK_NULL_HANDLE && vk.swapchains[i].swapchain == swapchain)
      memset(&vk.swapchains[i], 0, sizeof vk.swapchains[i]);
  }
  vk_sweep();
  pthread_mutex_unlock(&vk.lock);
}

// The window went between two checks: Android lost the surface under a swapchain the game
// still draws on (the app sent to the background mid-frame). Games 26.x make their
// swapchain again on OUT_OF_DATE, while they stop with a crash report on SURFACE_LOST
// ("Render Frame", VK_ERROR_SURFACE_LOST_KHR: Failed to present image). Told OUT_OF_DATE,
// the game asks for the surface again, and vk_current waits for the next window.
static VkResult vk_lost_as_out_of_date(VkResult result) {
  if (result != VK_ERROR_SURFACE_LOST_KHR) return result;
  static atomic_int told;
  if (!atomic_exchange(&told, 1)) {
    fputs("gamehost: vulkan surface lost under a swapchain, told out of date\n", stdout);
    fflush(stdout);
  }
  return VK_ERROR_OUT_OF_DATE_KHR;
}

// The driver's surfaces under these swapchains are made again on the next ask, on the
// window there is then: one Android lost stays lost even when the window stays the same.
// The game drops its swapchain before it asks (configure), so the window is free again.
static void vk_forget_surfaces(const VkSwapchainKHR *swapchains, uint32_t count) {
  if (swapchains == NULL) return;
  pthread_mutex_lock(&vk.lock);
  uint32_t stale = gamehost_window_generation() - 1;
  for (uint32_t c = 0; c < count; c++) {
    for (int i = 0; i < VK_SWAPCHAINS; i++) {
      if (swapchains[c] == VK_NULL_HANDLE || vk.swapchains[i].swapchain != swapchains[c]) continue;
      vk.swapchains[i].generation = stale;
      for (int j = 0; j < VK_SURFACES; j++) {
        if (vk.surfaces[j].used && vk.surfaces[j].real == vk.swapchains[i].real)
          vk.surfaces[j].generation = stale;
      }
    }
  }
  pthread_mutex_unlock(&vk.lock);
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_acquire(VkDevice device, VkSwapchainKHR swapchain,
                                                 uint64_t timeout, VkSemaphore semaphore,
                                                 VkFence fence, uint32_t *index) {
  pthread_mutex_lock(&vk.lock);
  int stale = 0;
  for (int i = 0; i < VK_SWAPCHAINS; i++) {
    if (vk.swapchains[i].swapchain == swapchain &&
        vk.swapchains[i].generation != gamehost_window_generation())
      stale = 1;
  }
  pthread_mutex_unlock(&vk.lock);
  if (stale) {
    // The window changed or went: a new swapchain, once there is one to make it on.
    if (!vk_window_there(0)) {
      gamehost_frame_shown(0);
      vk_pause();
    }
    return VK_ERROR_OUT_OF_DATE_KHR;
  }
  VkResult got = vk.acquire(device, swapchain, timeout, semaphore, fence, index);
  if (got == VK_SUBOPTIMAL_KHR) {
    atomic_fetch_add(&vk_suboptimal_acquired, 1);
    got = VK_SUCCESS;  // as in vk_present: the image is good to draw on
  }
  if (got == VK_ERROR_SURFACE_LOST_KHR) vk_forget_surfaces(&swapchain, 1);
  return vk_lost_as_out_of_date(got);
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_present(VkQueue queue, const VkPresentInfoKHR *info) {
  // Where the frame's work ends, for the performance hint, as before eglSwapBuffers.
  gamehost_frame_swapping();
  VkResult result = vk.present(queue, info);
  vk_count(result);
  // The swapchain says no turn on a turned screen (vk_upright), so Android calls every
  // frame suboptimal, and the game made its swapchain again after each one (the phone lab:
  // 3000 swapchains in 3000 frames). A change of window or size is told by the window's
  // generation (vk_acquire), so suboptimal alone asks nothing of the game here.
  // The per-swapchain answers too: a game that reads them sees the same.
  if (info != NULL && info->pResults != NULL) {
    for (uint32_t i = 0; i < info->swapchainCount; i++) {
      if (info->pResults[i] == VK_SUBOPTIMAL_KHR) info->pResults[i] = VK_SUCCESS;
    }
  }
  if (result == VK_SUBOPTIMAL_KHR) result = VK_SUCCESS;
  int lost = result == VK_ERROR_SURFACE_LOST_KHR;
  if (info != NULL && info->pResults != NULL) {
    for (uint32_t i = 0; i < info->swapchainCount; i++) {
      lost |= info->pResults[i] == VK_ERROR_SURFACE_LOST_KHR;
      info->pResults[i] = vk_lost_as_out_of_date(info->pResults[i]);
    }
  }
  if (lost && info != NULL) vk_forget_surfaces(info->pSwapchains, info->swapchainCount);
  result = vk_lost_as_out_of_date(result);
  if (result != VK_SUCCESS && result != VK_SUBOPTIMAL_KHR) {
    // Nothing reached the screen (the window went, the device was lost): the frame clock
    // must not count it as shown, as after a failed eglSwapBuffers.
    gamehost_frame_shown(0);
  } else {
    gamehost_frame_shown(1);
    // The launcher's black-screen clock (src-tauri/src/phone_vulkan.rs) waits for
    // this line, once a game, on the game's own output.
    static atomic_int told;
    if (!atomic_exchange(&told, 1)) {
      fputs("gamehost: first frame on vulkan\n", stdout);
      fflush(stdout);
    }
  }
  return result;
}

// The game asks for VK_EXT_vertex_attribute_divisor by name. Newer drivers (Mali-G720)
// carry only its promoted twin, VK_KHR_vertex_attribute_divisor: the same features and
// pipeline structs under the same structure types, and a properties struct of its own.
// On such a device the stand-in lists the EXT name too, asks for the KHR one when the
// game makes its device, and fills the EXT properties from the KHR ones.
#define VK_DIVISOR_EXT "VK_EXT_vertex_attribute_divisor"
#define VK_DIVISOR_KHR "VK_KHR_vertex_attribute_divisor"
#define VK_DIVISOR_PROPERTIES_EXT ((VkStructureType)1000190000)
#define VK_DIVISOR_PROPERTIES_KHR ((VkStructureType)1000525000)
#define VK_MAX_LISTED 4096

typedef struct {
  VkStructureType sType;
  void *pNext;
  uint32_t maxVertexAttribDivisor;
  VkBool32 supportsNonZeroFirstInstance;
} vk_divisor_khr;

typedef struct {
  VkStructureType sType;
  void *pNext;
  uint32_t maxVertexAttribDivisor;
} vk_divisor_ext;

// The device's own extensions (malloc'd, `*count` long), or NULL.
static VkExtensionProperties *vk_listed(VkPhysicalDevice device, uint32_t *count) {
  *count = 0;
  uint32_t total = 0;
  if (vk.device_extensions(device, NULL, &total, NULL) != VK_SUCCESS || total == 0 ||
      total > VK_MAX_LISTED)
    return NULL;
  VkExtensionProperties *list = calloc(total, sizeof *list);
  if (list == NULL) return NULL;
  uint32_t got = total;
  VkResult r = vk.device_extensions(device, NULL, &got, list);
  if ((r != VK_SUCCESS && r != VK_INCOMPLETE) || got > total) {
    free(list);
    return NULL;
  }
  *count = got;
  return list;
}

static int vk_has(const VkExtensionProperties *list, uint32_t count, const char *name) {
  for (uint32_t i = 0; i < count; i++)
    if (strncmp(list[i].extensionName, name, VK_MAX_EXTENSION_NAME_SIZE) == 0) return 1;
  return 0;
}

// Whether the device has the KHR divisor and not the EXT one.
static int vk_divisor_twin(VkPhysicalDevice device) {
  if (vk.device_extensions == NULL) return 0;
  uint32_t count;
  VkExtensionProperties *list = vk_listed(device, &count);
  if (list == NULL) return 0;
  int twin = vk_has(list, count, VK_DIVISOR_KHR) && !vk_has(list, count, VK_DIVISOR_EXT);
  free(list);
  return twin;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_device_extensions(VkPhysicalDevice device,
                                                           const char *layer, uint32_t *count,
                                                           VkExtensionProperties *properties) {
  if (layer != NULL || count == NULL) return vk.device_extensions(device, layer, count, properties);
  uint32_t total;
  VkExtensionProperties *list = vk_listed(device, &total);
  if (list == NULL) return vk.device_extensions(device, layer, count, properties);
  int twin = vk_has(list, total, VK_DIVISOR_KHR) && !vk_has(list, total, VK_DIVISOR_EXT);
  uint32_t all = total + (twin ? 1u : 0u);
  if (properties == NULL) {
    *count = all;
    free(list);
    return VK_SUCCESS;
  }
  uint32_t n = *count < all ? *count : all;
  for (uint32_t i = 0; i < n; i++) {
    if (i < total) {
      properties[i] = list[i];
    } else {
      memset(&properties[i], 0, sizeof properties[i]);
      snprintf(properties[i].extensionName, sizeof properties[i].extensionName, "%s",
               VK_DIVISOR_EXT);
      properties[i].specVersion = 3;
    }
  }
  *count = n;
  free(list);
  return n < all ? VK_INCOMPLETE : VK_SUCCESS;
}

static VKAPI_ATTR VkResult VKAPI_CALL vk_create_device(VkPhysicalDevice physical,
                                                      const VkDeviceCreateInfo *info,
                                                      const VkAllocationCallbacks *allocator,
                                                      VkDevice *device) {
  if (info == NULL || info->enabledExtensionCount == 0 || info->enabledExtensionCount > 256 ||
      !vk_divisor_twin(physical))
    return vk.create_device(physical, info, allocator, device);
  const char *names[256];
  for (uint32_t i = 0; i < info->enabledExtensionCount; i++) {
    const char *name = info->ppEnabledExtensionNames[i];
    names[i] = name != NULL && strcmp(name, VK_DIVISOR_EXT) == 0 ? VK_DIVISOR_KHR : name;
  }
  VkDeviceCreateInfo renamed = *info;
  renamed.ppEnabledExtensionNames = names;
  return vk.create_device(physical, &renamed, allocator, device);
}

static void vk_divisor_properties(PFN_vkGetPhysicalDeviceProperties2 real,
                                  VkPhysicalDevice device, VkPhysicalDeviceProperties2 *out) {
  real(device, out);
  vk_divisor_ext *wanted = NULL;
  for (VkBaseOutStructure *at = (VkBaseOutStructure *)out->pNext; at != NULL; at = at->pNext)
    if (at->sType == VK_DIVISOR_PROPERTIES_EXT) wanted = (vk_divisor_ext *)at;
  if (wanted == NULL || wanted->maxVertexAttribDivisor != 0 || !vk_divisor_twin(device)) return;
  vk_divisor_khr khr = {.sType = VK_DIVISOR_PROPERTIES_KHR};
  VkPhysicalDeviceProperties2 ask = {.sType = VK_STRUCTURE_TYPE_PHYSICAL_DEVICE_PROPERTIES_2,
                                     .pNext = &khr};
  real(device, &ask);
  wanted->maxVertexAttribDivisor = khr.maxVertexAttribDivisor;
}

static VKAPI_ATTR void VKAPI_CALL vk_properties2(VkPhysicalDevice device,
                                                 VkPhysicalDeviceProperties2 *out) {
  vk_divisor_properties(vk.properties2, device, out);
}

static VKAPI_ATTR void VKAPI_CALL vk_properties2_khr(VkPhysicalDevice device,
                                                     VkPhysicalDeviceProperties2 *out) {
  vk_divisor_properties(vk.properties2_khr, device, out);
}

static PFN_vkVoidFunction vk_device_wrapped(const char *name, PFN_vkVoidFunction real) {
  if (real == NULL) return NULL;
  if (strcmp(name, "vkCreateSwapchainKHR") == 0) {
    vk.create_swapchain = (PFN_vkCreateSwapchainKHR)real;
    return (PFN_vkVoidFunction)vk_create_swapchain;
  }
  if (strcmp(name, "vkDestroySwapchainKHR") == 0) {
    vk.destroy_swapchain = (PFN_vkDestroySwapchainKHR)real;
    return (PFN_vkVoidFunction)vk_destroy_swapchain;
  }
  if (strcmp(name, "vkAcquireNextImageKHR") == 0) {
    vk.acquire = (PFN_vkAcquireNextImageKHR)real;
    return (PFN_vkVoidFunction)vk_acquire;
  }
  if (strcmp(name, "vkQueuePresentKHR") == 0) {
    vk.present = (PFN_vkQueuePresentKHR)real;
    return (PFN_vkVoidFunction)vk_present;
  }
  return real;
}

static VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vk_get_device_proc(VkDevice device,
                                                                   const char *name) {
  if (name == NULL || vk.device_proc == NULL) return NULL;
  if (strcmp(name, "vkGetDeviceProcAddr") == 0) return (PFN_vkVoidFunction)vk_get_device_proc;
  return vk_device_wrapped(name, vk.device_proc(device, name));
}

EXPORT VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance,
                                                                      const char *name);

static int vk_load(void) {
  if (vk.instance_proc != NULL) return 1;
  // The system's loader by its name: Android finds the one public library.
  vk.library = dlopen("libvulkan.so", RTLD_NOW | RTLD_LOCAL);
  if (vk.library == NULL) return 0;
  vk.instance_proc = (PFN_vkGetInstanceProcAddr)dlsym(vk.library, "vkGetInstanceProcAddr");
  if (vk.instance_proc == NULL) {
    dlclose(vk.library);
    vk.library = NULL;
    return 0;
  }
  return 1;
}

EXPORT VKAPI_ATTR PFN_vkVoidFunction VKAPI_CALL vkGetInstanceProcAddr(VkInstance instance,
                                                                      const char *name) {
  if (name == NULL || !vk_load()) return NULL;
  if (strcmp(name, "vkGetInstanceProcAddr") == 0) return (PFN_vkVoidFunction)vkGetInstanceProcAddr;
  PFN_vkVoidFunction real = vk.instance_proc(instance, name);
  if (real == NULL || instance == VK_NULL_HANDLE) return real;
  // The functions that take our surface, or a swapchain on it.
  if (strcmp(name, "vkGetDeviceProcAddr") == 0) {
    vk.device_proc = (PFN_vkGetDeviceProcAddr)real;
    return (PFN_vkVoidFunction)vk_get_device_proc;
  }
  if (strcmp(name, "vkDestroySurfaceKHR") == 0) {
    vk.destroy_surface = (PFN_vkDestroySurfaceKHR)real;
    return (PFN_vkVoidFunction)vk_destroy_surface;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfaceSupportKHR") == 0) {
    vk.surface_support = (PFN_vkGetPhysicalDeviceSurfaceSupportKHR)real;
    return (PFN_vkVoidFunction)vk_surface_support;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfaceCapabilitiesKHR") == 0) {
    vk.surface_capabilities = (PFN_vkGetPhysicalDeviceSurfaceCapabilitiesKHR)real;
    return (PFN_vkVoidFunction)vk_surface_capabilities;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfaceFormatsKHR") == 0) {
    vk.surface_formats = (PFN_vkGetPhysicalDeviceSurfaceFormatsKHR)real;
    return (PFN_vkVoidFunction)vk_surface_formats;
  }
  if (strcmp(name, "vkGetPhysicalDeviceSurfacePresentModesKHR") == 0) {
    vk.surface_present_modes = (PFN_vkGetPhysicalDeviceSurfacePresentModesKHR)real;
    return (PFN_vkVoidFunction)vk_surface_present_modes;
  }
  if (strcmp(name, "vkEnumerateDeviceExtensionProperties") == 0) {
    vk.device_extensions = (PFN_vkEnumerateDeviceExtensionProperties)real;
    return (PFN_vkVoidFunction)vk_device_extensions;
  }
  if (strcmp(name, "vkCreateDevice") == 0) {
    vk.create_device = (PFN_vkCreateDevice)real;
    return (PFN_vkVoidFunction)vk_create_device;
  }
  if (strcmp(name, "vkGetPhysicalDeviceProperties2") == 0) {
    vk.properties2 = (PFN_vkGetPhysicalDeviceProperties2)real;
    return (PFN_vkVoidFunction)vk_properties2;
  }
  if (strcmp(name, "vkGetPhysicalDeviceProperties2KHR") == 0) {
    vk.properties2_khr = (PFN_vkGetPhysicalDeviceProperties2)real;
    return (PFN_vkVoidFunction)vk_properties2_khr;
  }
  return vk_device_wrapped(name, real);
}

EXPORT bool SDL_Vulkan_LoadLibrary(const char *path) {
  // LWJGL names this library itself; any other path is not taken.
  (void)path;
  return vk_load() ? true : fail("The phone has no Vulkan driver");
}
EXPORT void SDL_Vulkan_UnloadLibrary(void) {}
EXPORT sdl_proc SDL_Vulkan_GetVkGetInstanceProcAddr(void) {
  if (!vk_load()) {
    fail("The phone has no Vulkan driver");
    return NULL;
  }
  return (sdl_proc)vkGetInstanceProcAddr;
}
EXPORT const char *const *SDL_Vulkan_GetInstanceExtensions(uint32_t *count) {
  static const char *const extensions[] = {"VK_KHR_surface", "VK_KHR_android_surface"};
  if (count) *count = 2;
  return extensions;
}
EXPORT bool SDL_Vulkan_CreateSurface(void *w, void *instance, const void *allocator,
                                     void *surface) {
  (void)allocator;  // the driver's surfaces are made anew; the game's own allocator stays out
  window *d = as_window(w);
  if (d == NULL) return false;
  if (!d->vulkan) return fail("The window was not created with SDL_WINDOW_VULKAN");
  // Checked before the screen is taken: a call that fails leaves it free.
  if (instance == NULL || surface == NULL) return fail("Parameter 'instance' is invalid");
  if (!vk_load()) return fail("The phone has no Vulkan driver");
  // 26.4 makes its window hidden and its surface before showing it. A Vulkan window has
  // nowhere to draw but the screen (no pbuffer), so it takes the screen, as SDL_ShowWindow
  // would, once the surface is made: a call that fails leaves the screen free.
  if (d->hidden && sdl.window != NULL) return fail("The phone has one game window on the screen");
  pthread_mutex_lock(&vk.lock);
  VkInstance vi = (VkInstance)instance;
  if (vk.instance != VK_NULL_HANDLE && vk.instance != vi) {
    // A game that ended its instance and made another (a renderer made again in the same
    // process) starts afresh once nothing of the old one is left: no surface of ours and
    // no swapchain. A retired surface still kept was the old instance's, which may be gone
    // already, so it is let go rather than destroyed through it.
    int left = 0;
    for (int i = 0; i < VK_SURFACES; i++) left |= vk.surfaces[i].used;
    for (int i = 0; i < VK_SWAPCHAINS; i++) left |= vk.swapchains[i].swapchain != VK_NULL_HANDLE;
    if (left) {
      pthread_mutex_unlock(&vk.lock);
      return fail("One Vulkan instance at a time on the phone");
    }
    memset(vk.retired, 0, sizeof vk.retired);
    vk.instance = VK_NULL_HANDLE;
    vk.create_surface = NULL;
    vk.destroy_surface = NULL;
  }
  // The instance is kept only once a surface is made from it: vk_current makes the
  // surface with vk.instance, so it is set for the try and put back on a refusal.
  VkInstance was_instance = vk.instance;
  PFN_vkCreateAndroidSurfaceKHR was_create = vk.create_surface;
  vk.create_surface =
      (PFN_vkCreateAndroidSurfaceKHR)vk.instance_proc(vi, "vkCreateAndroidSurfaceKHR");
  if (vk.destroy_surface == NULL)
    vk.destroy_surface = (PFN_vkDestroySurfaceKHR)vk.instance_proc(vi, "vkDestroySurfaceKHR");
  vk_surface *s = NULL;
  for (int i = 0; i < VK_SURFACES && s == NULL; i++) {
    if (!vk.surfaces[i].used) s = &vk.surfaces[i];
  }
  if (s == NULL || vk.create_surface == NULL || vk.destroy_surface == NULL) {
    vk.create_surface = was_create;
    pthread_mutex_unlock(&vk.lock);
    return fail("No Vulkan surface for the game's window");
  }
  s->used = 1;
  vk.instance = vi;
  // The window it starts on: the game's first frame waits for it a little.
  vk_window_there(10);
  if (vk_current(s) == VK_NULL_HANDLE) {
    gamehost_window_release(s->native);
    s->native = NULL;
    s->used = 0;
    vk.instance = was_instance;
    vk.create_surface = was_create;
    pthread_mutex_unlock(&vk.lock);
    return fail("No Vulkan surface for the game's window");
  }
  *(VkSurfaceKHR *)surface = (VkSurfaceKHR)(uintptr_t)s;
  pthread_mutex_unlock(&vk.lock);
  if (d->hidden) {
    d->width = 0;
    take_screen(d);
  }
  return true;
}
EXPORT void SDL_Vulkan_DestroySurface(void *instance, uint64_t surface, const void *allocator) {
  vk_destroy_surface((VkInstance)instance, (VkSurfaceKHR)(uintptr_t)surface,
                     (const VkAllocationCallbacks *)allocator);
}
// Every queue of an Android device presents (the platform's own rule).
EXPORT bool SDL_Vulkan_GetPresentationSupport(void *instance, void *device, uint32_t family) {
  (void)instance, (void)device, (void)family;
  return vk_load();
}

// ---------------------------------------------------------------------------------------
// Mouse and touch.

static void motion(window *w, float x, float y, float dx, float dy) {
  w->cursor_x = x;
  w->cursor_y = y;
  sdl_event *event = push(SDL_EVENT_MOUSE_MOTION);
  event->motion.window = screen_id();
  event->motion.state = w->buttons;
  event->motion.x = x;
  event->motion.y = y;
  event->motion.xrel = dx;
  event->motion.yrel = dy;
}

static void button(window *w, uint8_t which, bool down) {
  uint32_t mask = 1u << (which - 1);
  if (down == ((w->buttons & mask) != 0)) return;
  if (down) {
    w->buttons |= mask;
  } else {
    w->buttons &= ~mask;
  }
  sdl_event *event = push(down ? SDL_EVENT_MOUSE_BUTTON_DOWN : SDL_EVENT_MOUSE_BUTTON_UP);
  event->button.window = screen_id();
  event->button.button = which;
  event->button.down = down;
  event->button.clicks = 1;
  event->button.x = w->cursor_x;
  event->button.y = w->cursor_y;
}

// The host's buttons are GLFW's (0 left, 1 right, 2 middle); SDL's are 1 left, 2 middle,
// 3 right.
static uint8_t sdl_button(int host_button) {
  switch (host_button) {
    case 1: return 3;
    case 2: return 2;
    default: return host_button >= 3 && host_button <= 7 ? (uint8_t)(host_button + 1) : 1;
  }
}

static void pointer(window *w, const struct gamehost_event *e) {
  int touch = e->code == 0;
  if (touch && w->relative) {
    // While the game hides the cursor (looking around), a finger moves it by how far it
    // moved, and taps nothing: the touch controls of stage 4 come on top of this.
    if (e->action == 0) {
      w->touching = 1;
    } else if (e->action == 2 && w->touching) {
      float dx = e->x - w->touch_x, dy = e->y - w->touch_y;
      motion(w, w->cursor_x + dx, w->cursor_y + dy, dx, dy);
    } else if (e->action == 1) {
      w->touching = 0;
    }
    w->touch_x = e->x;
    w->touch_y = e->y;
    return;
  }
  // A place on the screen is a smaller one in a smaller frame; a move while the
  // cursor is held stays the finger's or the mouse's own.
  float scale_x, scale_y;
  gamehost_frame_scale(&scale_x, &scale_y);
  float x = e->x * scale_x, y = e->y * scale_y;
  if (w->relative && e->action == 2) {
    float dx = e->x - w->touch_x, dy = e->y - w->touch_y;
    motion(w, w->cursor_x + dx, w->cursor_y + dy, dx, dy);
  } else if (!w->relative && (x != w->cursor_x || y != w->cursor_y)) {
    motion(w, x, y, x - w->cursor_x, y - w->cursor_y);
  }
  w->touch_x = e->x;
  w->touch_y = e->y;
  // A finger is the left button; a mouse says which.
  uint8_t which = touch ? 1 : sdl_button(e->button);
  if (e->action == 0) button(w, which, true);
  if (e->action == 1) button(w, which, false);
}

EXPORT uint32_t SDL_GetMouseState(float *x, float *y) {
  window *w = sdl.window;
  if (x) *x = w ? w->cursor_x : 0;
  if (y) *y = w ? w->cursor_y : 0;
  return w ? w->buttons : 0;
}

// The window fills the screen at 0,0: the global position is the window's.
EXPORT uint32_t SDL_GetGlobalMouseState(float *x, float *y) { return SDL_GetMouseState(x, y); }

EXPORT uint32_t SDL_GetRelativeMouseState(float *x, float *y) {
  if (x) *x = 0;
  if (y) *y = 0;
  return sdl.window ? sdl.window->buttons : 0;
}

EXPORT void SDL_WarpMouseInWindow(void *w, float x, float y) {
  window *d = w ? as_window(w) : sdl.window;
  if (d == NULL || !(x == x) || !(y == y)) return;
  d->cursor_x = x;
  d->cursor_y = y;
}

EXPORT bool SDL_WarpMouseGlobal(float x, float y) {
  SDL_WarpMouseInWindow(NULL, x, y);
  return sdl.window != NULL;
}

EXPORT bool SDL_SetWindowRelativeMouseMode(void *w, bool enabled) {
  window *d = as_window(w);
  if (d == NULL) return false;
  d->relative = enabled ? 1 : 0;
  d->touching = 0;
  if (d == sdl.window) gamehost_set_grabbed(d->relative);
  return true;
}

EXPORT bool SDL_GetWindowRelativeMouseMode(void *w) {
  window *d = as_window(w);
  return d != NULL && d->relative;
}

EXPORT bool SDL_HasMouse(void) { return true; }
EXPORT void *SDL_GetMouseFocus(void) { return sdl.window; }
EXPORT bool SDL_CaptureMouse(bool enabled) {
  (void)enabled;
  return true;
}

// Cursors: nothing is drawn here, but the touch controls draw their arrow in the shape the
// game asks for: one token for each of the host's shapes, a game's own picture is
// the arrow. SDL's system cursors in the order of SDL_SystemCursor.
static char cursor_tokens[GAMEHOST_CURSOR_SHAPES];
static char *cursor_now = &cursor_tokens[GAMEHOST_CURSOR_ARROW];

static int system_shape(int id) {
  switch (id) {
    case 1: return GAMEHOST_CURSOR_IBEAM;        // SDL_SYSTEM_CURSOR_TEXT
    case 3: return GAMEHOST_CURSOR_CROSSHAIR;    // SDL_SYSTEM_CURSOR_CROSSHAIR
    case 5:                                      // SDL_SYSTEM_CURSOR_NWSE_RESIZE
    case 6:                                      // SDL_SYSTEM_CURSOR_NESW_RESIZE
    case 9: return GAMEHOST_CURSOR_RESIZE_ALL;   // SDL_SYSTEM_CURSOR_MOVE
    case 7: return GAMEHOST_CURSOR_RESIZE_EW;    // SDL_SYSTEM_CURSOR_EW_RESIZE
    case 8: return GAMEHOST_CURSOR_RESIZE_NS;    // SDL_SYSTEM_CURSOR_NS_RESIZE
    case 10: return GAMEHOST_CURSOR_NOT_ALLOWED; // SDL_SYSTEM_CURSOR_NOT_ALLOWED
    case 11: return GAMEHOST_CURSOR_HAND;        // SDL_SYSTEM_CURSOR_POINTER
    default: return GAMEHOST_CURSOR_ARROW;
  }
}

EXPORT void *SDL_CreateSystemCursor(int id) { return &cursor_tokens[system_shape(id)]; }
EXPORT void *SDL_CreateCursor(const uint8_t *data, const uint8_t *mask, int w, int h, int x, int y) {
  (void)data, (void)mask, (void)w, (void)h, (void)x, (void)y;
  return &cursor_tokens[GAMEHOST_CURSOR_ARROW];
}
EXPORT void *SDL_CreateColorCursor(sdl_surface *surface, int x, int y) {
  (void)surface, (void)x, (void)y;
  return &cursor_tokens[GAMEHOST_CURSOR_ARROW];
}
EXPORT void *SDL_GetDefaultCursor(void) { return &cursor_tokens[GAMEHOST_CURSOR_ARROW]; }
EXPORT void *SDL_GetCursor(void) { return cursor_now; }
EXPORT bool SDL_SetCursor(void *cursor) {
  // NULL asks to show the cursor that is set again.
  char *token = cursor;
  if (token >= cursor_tokens && token < cursor_tokens + GAMEHOST_CURSOR_SHAPES) cursor_now = token;
  else if (token != NULL) cursor_now = &cursor_tokens[GAMEHOST_CURSOR_ARROW];
  gamehost_set_cursor_shape((int)(cursor_now - cursor_tokens));
  return true;
}
EXPORT void SDL_DestroyCursor(void *cursor) { (void)cursor; }
EXPORT bool SDL_ShowCursor(void) { return true; }
EXPORT bool SDL_HideCursor(void) { return true; }
EXPORT bool SDL_CursorVisible(void) { return false; }

// ---------------------------------------------------------------------------------------
// Events from the activity.

static void key(const struct gamehost_event *e) {
  uint32_t scancode = scancode_of(e->code);
  bool down = e->action != 1;
  sdl.mods = mods_of(e->mods);
  if (scancode != 0) sdl.keys[scancode] = down;
  sdl_event *event = push(down ? SDL_EVENT_KEY_DOWN : SDL_EVENT_KEY_UP);
  event->key.window = screen_id();
  event->key.scancode = scancode;
  event->key.key = key_of(scancode);
  event->key.mod = sdl.mods;
  event->key.raw = (uint16_t)(e->code & 0xFFFF);
  event->key.down = down;
  event->key.repeat = e->action == 2;
}

static void text(uint32_t point) {
  if (!sdl.text_input || point == 0 || point > 0x10FFFF || (point >= 0xD800 && point <= 0xDFFF)) {
    return;
  }
  sdl_event *event = push(SDL_EVENT_TEXT_INPUT);
  event->text.window = screen_id();
  char *out = sdl.texts[(sdl.head + sdl.count - 1) % QUEUE];
  if (point < 0x80) {
    out[0] = (char)point;
    out[1] = '\0';
  } else if (point < 0x800) {
    out[0] = (char)(0xC0 | (point >> 6));
    out[1] = (char)(0x80 | (point & 0x3F));
    out[2] = '\0';
  } else if (point < 0x10000) {
    out[0] = (char)(0xE0 | (point >> 12));
    out[1] = (char)(0x80 | ((point >> 6) & 0x3F));
    out[2] = (char)(0x80 | (point & 0x3F));
    out[3] = '\0';
  } else {
    out[0] = (char)(0xF0 | (point >> 18));
    out[1] = (char)(0x80 | ((point >> 12) & 0x3F));
    out[2] = (char)(0x80 | ((point >> 6) & 0x3F));
    out[3] = (char)(0x80 | (point & 0x3F));
    out[4] = '\0';
  }
}

// Lets go of every key and button the game still holds: after the host dropped input, and
// when the game loses focus (the release would go to whatever has it then).
static void release_all(window *w) {
  for (uint32_t scancode = 0; scancode < SDL_SCANCODE_COUNT; scancode++) {
    if (!sdl.keys[scancode]) continue;
    sdl.keys[scancode] = false;
    sdl_event *event = push(SDL_EVENT_KEY_UP);
    event->key.window = screen_id();
    event->key.scancode = scancode;
    event->key.key = key_of(scancode);
  }
  for (uint8_t which = 1; which <= 8; which++) button(w, which, false);
  w->touching = 0;
  sdl.mods = 0;
}

static void dispatch(window *w, const struct gamehost_event *e) {
  switch (e->type) {
    case GAMEHOST_KEY:
      key(e);
      break;
    case GAMEHOST_CHAR:
      text((uint32_t)e->code);
      break;
    case GAMEHOST_POINTER:
      pointer(w, e);
      break;
    case GAMEHOST_SCROLL: {
      sdl_event *event = push(SDL_EVENT_MOUSE_WHEEL);
      event->wheel.window = screen_id();
      event->wheel.x = e->x;
      event->wheel.y = e->y;
      event->wheel.mouse_x = w->cursor_x;
      event->wheel.mouse_y = w->cursor_y;
      event->wheel.integer_x = (int32_t)e->x;
      event->wheel.integer_y = (int32_t)e->y;
      break;
    }
    case GAMEHOST_FOCUS:
      w->focused = e->action != 0;
      if (!w->focused) release_all(w);
      push_window(w->focused ? SDL_EVENT_WINDOW_FOCUS_GAINED : SDL_EVENT_WINDOW_FOCUS_LOST, 0, 0);
      break;
    case GAMEHOST_RELEASE_ALL:
      release_all(w);
      break;
    case GAMEHOST_CLOSE:
      push_window(SDL_EVENT_WINDOW_CLOSE_REQUESTED, 0, 0);
      break;
    default:
      break;
  }
}

EXPORT void SDL_PumpEvents(void) {
  window *w = sdl.window;
  if (w == NULL) return;
  if (current == w || w->vulkan) follow_window(w);
  struct gamehost_event event;
  // A bounded number at a time, so a flood of input cannot hold the game's frame.
  for (int i = 0; i < 512 && gamehost_poll_event(&event); i++) dispatch(w, &event);
}

static bool in_range(uint32_t type, uint32_t min, uint32_t max) { return type >= min && type <= max; }

EXPORT bool SDL_PollEvent(sdl_event *event) {
  if (sdl.count == 0) SDL_PumpEvents();
  if (sdl.count == 0) return false;
  if (event != NULL) {
    unsigned slot = sdl.head;
    *event = sdl.events[slot];
    if (event->type == SDL_EVENT_TEXT_INPUT) {
      // The text stays the library's until the next poll, as SDL's own does.
      memcpy(sdl.polled_text, sdl.texts[slot], TEXT);
      event->text.text = sdl.polled_text;
    }
    sdl.head = (sdl.head + 1) % QUEUE;
    sdl.count--;
  }
  return true;
}

EXPORT bool SDL_WaitEventTimeout(sdl_event *event, int32_t ms) {
  if (SDL_PollEvent(event)) return true;
  if (ms == 0) return false;
  gamehost_wait_event(ms < 0 ? -1.0 : (double)ms / 1000.0);
  return SDL_PollEvent(event);
}

EXPORT bool SDL_WaitEvent(sdl_event *event) {
  while (!SDL_WaitEventTimeout(event, -1)) {
  }
  return true;
}

// lwjgl3ify's event loop: SDL_PumpEvents, then every event at once with SDL_GETEVENT.
// Peeked or got text events point at texts kept until the next peek, get or poll.
static char peeked_texts[QUEUE][TEXT];
EXPORT int SDL_PeepEvents(sdl_event *events, int count, int action, uint32_t min, uint32_t max) {
  enum { ADD = 0, PEEK = 1, GET = 2 };
  if (action == ADD) {
    // As SDL_PushEvent: only the game's own quit.
    int added = 0;
    for (int i = 0; events != NULL && i < count; i++) {
      if (events[i].type != SDL_EVENT_QUIT) {
        fail("Only a quit event can be pushed on the phone");
        return -1;
      }
      push(SDL_EVENT_QUIT);
      added++;
    }
    return added;
  }
  if (action != PEEK && action != GET) {
    fail("Parameter 'action' is invalid");
    return -1;
  }
  if (count < 0) {
    fail("Parameter 'numevents' is invalid");
    return -1;
  }
  // With no array SDL only counts the events in the range.
  if (events == NULL) action = PEEK;
  int taken = 0;
  unsigned kept = 0;
  unsigned total = sdl.count;
  for (unsigned i = 0; i < total; i++) {
    unsigned from = (sdl.head + i) % QUEUE;
    bool match = in_range(sdl.events[from].type, min, max) && (events == NULL || taken < count);
    if (match) {
      if (events != NULL) {
        events[taken] = sdl.events[from];
        if (events[taken].type == SDL_EVENT_TEXT_INPUT) {
          memcpy(peeked_texts[taken], sdl.texts[from], TEXT);
          events[taken].text.text = peeked_texts[taken];
        }
      }
      taken++;
      if (action == GET) continue;
    }
    unsigned to = (sdl.head + kept) % QUEUE;
    if (to != from) {
      sdl.events[to] = sdl.events[from];
      memcpy(sdl.texts[to], sdl.texts[from], TEXT);
    }
    kept++;
  }
  sdl.count = kept;
  return taken;
}

EXPORT bool SDL_HasEvents(uint32_t min, uint32_t max) {
  for (unsigned i = 0; i < sdl.count; i++) {
    if (in_range(sdl.events[(sdl.head + i) % QUEUE].type, min, max)) return true;
  }
  return false;
}

EXPORT bool SDL_HasEvent(uint32_t type) { return SDL_HasEvents(type, type); }

// Drops the events in the range, keeping the rest in order (with their texts).
EXPORT void SDL_FlushEvents(uint32_t min, uint32_t max) {
  unsigned kept = 0;
  for (unsigned i = 0; i < sdl.count; i++) {
    unsigned from = (sdl.head + i) % QUEUE;
    if (in_range(sdl.events[from].type, min, max)) continue;
    unsigned to = (sdl.head + kept) % QUEUE;
    if (to != from) {
      sdl.events[to] = sdl.events[from];
      memcpy(sdl.texts[to], sdl.texts[from], TEXT);
    }
    kept++;
  }
  sdl.count = kept;
}

EXPORT void SDL_FlushEvent(uint32_t type) { SDL_FlushEvents(type, type); }

EXPORT void *SDL_GetWindowFromEvent(const sdl_event *event) {
  if (event == NULL || sdl.window == NULL) return NULL;
  uint32_t type = event->type;
  int has_window = in_range(type, 0x202, 0x2FF) || in_range(type, 0x300, 0x303) ||
                   in_range(type, 0x400, 0x403) ||
                   in_range(type, SDL_EVENT_DROP_FILE, SDL_EVENT_DROP_POSITION);
  if (!has_window) return NULL;
  return SDL_GetWindowFromID(event->window.window);
}

// The game's own events: a quit asked by the game (none else are expected).
EXPORT bool SDL_PushEvent(sdl_event *event) {
  if (event == NULL) return fail("Parameter 'event' is invalid");
  if (event->type == SDL_EVENT_QUIT) {
    push(SDL_EVENT_QUIT);
    return true;
  }
  return fail("Only a quit event can be pushed on the phone");
}

EXPORT bool SDL_EventEnabled(uint32_t type) {
  (void)type;
  return true;
}
EXPORT void SDL_SetEventEnabled(uint32_t type, bool enabled) { (void)type, (void)enabled; }

// ---------------------------------------------------------------------------------------
// The clipboard: the game's own, and what it copies also
// goes to the system's; the system's comes in only when the player pasted.
static uint32_t pasted_seen;

static void take_pasted(void) {
  char *pasted = gamehost_clipboard_pasted(&pasted_seen);
  if (pasted == NULL) return;
  free(sdl.clipboard);
  sdl.clipboard = pasted;
}

EXPORT bool SDL_SetClipboardText(const char *text_) {
  char *copy = copy_text(text_ ? text_ : "", 1 << 16);
  if (copy == NULL) return fail("Out of memory");
  free(sdl.clipboard);
  sdl.clipboard = copy;
  gamehost_clipboard_copy(copy);
  return true;
}

// Always a copy the caller frees with SDL_free, empty when there is nothing.
EXPORT char *SDL_GetClipboardText(void) {
  take_pasted();
  return copy_text(sdl.clipboard ? sdl.clipboard : "", 1 << 16);
}

EXPORT bool SDL_HasClipboardText(void) {
  take_pasted();
  return sdl.clipboard != NULL && sdl.clipboard[0] != '\0';
}
EXPORT bool SDL_ClearClipboardData(void) {
  free(sdl.clipboard);
  sdl.clipboard = NULL;
  return true;
}
EXPORT bool SDL_SetPrimarySelectionText(const char *text_) {
  (void)text_;
  return fail("No primary selection on the phone");
}
EXPORT char *SDL_GetPrimarySelectionText(void) { return copy_text("", 1); }
EXPORT bool SDL_HasPrimarySelectionText(void) { return false; }
