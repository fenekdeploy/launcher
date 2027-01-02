// The game process's host (stage 3c): starts our Java runtime
// inside the app's `:game` process and hands the game the screen.
//
// Android's runtime (ART) loads this library for GameActivity. The game's Java runtime
// (HotSpot) is a second VM in the same process: this library dlopens its libjvm from the
// runtime's own folder and calls JNI_CreateJavaVM itself, on a thread of its own, with the
// options the activity gives and nothing else. The JDK's `java` launcher (libjli) is not
// used: it also reads JDK_JAVA_OPTIONS and @argument files, and expects a program to exec.
//
// The game reaches the screen through plain C functions (gamehost_window and the rest),
// which LWJGL calls by address: no JNI between the game's VM and this library.

#define _GNU_SOURCE
#include <android/log.h>
#include <android/native_window.h>
#include <android/native_window_jni.h>
#include <dirent.h>
#include <dlfcn.h>
#include <errno.h>
#include <fcntl.h>
#include <jni.h>
#include <malloc.h>
#include <pthread.h>
#include <sched.h>
#include <signal.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/resource.h>
#include <sys/syscall.h>
#include <time.h>
#include <ucontext.h>
#include <unistd.h>

#include "gamehost.h"
#include "libraries.h"

#define TAG "game"
#define LOG(...) __android_log_print(ANDROID_LOG_INFO, TAG, __VA_ARGS__)
#define LOG_ERROR(...) __android_log_print(ANDROID_LOG_ERROR, TAG, __VA_ARGS__)

// Bounds on what the activity may pass: a game's command line is a few hundred options at
// most. One option may be long (a modded game's -Djava.class.path runs to tens of
// kilobytes), the whole command line stays within MAX_TOTAL.
#define MAX_OPTIONS 512
#define MAX_ARGS 512
#define MAX_TEXT (256 * 1024)
#define MAX_TOTAL (1024 * 1024)
// The main thread's stack: the game's render thread is this thread.
#define MAIN_STACK (8u * 1024u * 1024u)
// How long gamehost_window() waits for the activity's surface.
#define WINDOW_WAIT_SECONDS 10
// How long the activity waits for the game to let go of a surface that goes.
#define WINDOW_LEAVE_SECONDS 1.0

#define EXPORT __attribute__((visibility("default")))

// ---------------------------------------------------------------------------------------
// The screen and the input. The activity sets and clears the window as its surface comes
// and goes, and queues the player's input; the game takes both from the functions in
// gamehost.h, on its own thread.

static pthread_mutex_t state_lock = PTHREAD_MUTEX_INITIALIZER;
// Made in monotonic_waits below, as the library loads.
static pthread_cond_t state_changed;
static ANativeWindow *window;
static uint32_t window_generation;
// How many times the game holds a window it took (gamehost_window_wait) now.
static unsigned window_taken;
// A ring of the input not yet taken; when it is full, new input is dropped.
#define EVENTS 1024
static struct gamehost_event events[EVENTS];
static unsigned events_head, events_count;
static int woken;
// Kept apart from the ring: never dropped. -1 while there is nothing new.
static int pending_focus = -1;
static int pending_close, dropped_input;
// Whether the player ever left the game for good: no wait for a window after that.
static int closed;
// Whether this process's game was started here (GameHost.start).
static atomic_bool started;

static void set_window(ANativeWindow *next) {
  pthread_mutex_lock(&state_lock);
  if (window != NULL) ANativeWindow_release(window);
  window = next;
  window_generation++;
  uint32_t change = window_generation;
  pthread_cond_broadcast(&state_changed);
  pthread_mutex_unlock(&state_lock);
  // Numbers only: each time the screen gives the game a window or takes it away.
  LOG("host: window %d, change %u", next != NULL, change);
}

static void deadline(struct timespec *until, double seconds) {
  clock_gettime(CLOCK_MONOTONIC, until);
  double whole = (double)(long)seconds;
  until->tv_sec += (time_t)whole;
  until->tv_nsec += (long)((seconds - whole) * 1e9);
  if (until->tv_nsec >= 1000000000L) {
    until->tv_sec += 1;
    until->tv_nsec -= 1000000000L;
  }
}

// The game draws on the window from a thread of its own, and Android takes the window's
// buffers away once the activity's surfaceDestroyed returns: a frame begun by then ended
// in the driver on a Galaxy S8 (libutils' RefBase::incStrong under glClear). So
// that call waits here until the game lets go of it, which it does at the end of its frame,
// but no longer than WINDOW_LEAVE_SECONDS: a game that loads may show no frame for minutes.
static void wait_window_left(void) {
  struct timespec from, until, now;
  clock_gettime(CLOCK_MONOTONIC, &from);
  deadline(&until, WINDOW_LEAVE_SECONDS);
  pthread_mutex_lock(&state_lock);
  while (window == NULL && window_taken > 0) {
    if (pthread_cond_timedwait(&state_changed, &state_lock, &until) == ETIMEDOUT) break;
  }
  unsigned left = window_taken;
  pthread_mutex_unlock(&state_lock);
  clock_gettime(CLOCK_MONOTONIC, &now);
  long waited = (now.tv_sec - from.tv_sec) * 1000 + (now.tv_nsec - from.tv_nsec) / 1000000;
  LOG("host: window left in %ld ms, still held %u", waited, left);
}

static void push_event(const struct gamehost_event *event) {
  pthread_mutex_lock(&state_lock);
  if (event->type == GAMEHOST_FOCUS) {
    pending_focus = event->action;
  } else if (event->type == GAMEHOST_CLOSE) {
    pending_close = 1;
    closed = 1;
  } else if (events_count < EVENTS) {
    events[(events_head + events_count) % EVENTS] = *event;
    events_count++;
  } else {
    // A key or button let go of here would stay held in the game: it lets go of all.
    dropped_input = 1;
  }
  pthread_cond_broadcast(&state_changed);
  pthread_mutex_unlock(&state_lock);
}

static pthread_cond_t pump_finished;

// The waits with a time limit count it on the clock that runs since boot, not on the
// phone's clock, which the player or the network can set back or forward in the middle.
__attribute__((constructor)) static void monotonic_waits(void) {
  pthread_condattr_t attr;
  pthread_condattr_init(&attr);
  pthread_condattr_setclock(&attr, CLOCK_MONOTONIC);
  pthread_cond_init(&state_changed, &attr);
  pthread_cond_init(&pump_finished, &attr);
  pthread_condattr_destroy(&attr);
}

// Whether this copy of the library is the one the game screen talks to: only that one
// started the game. A second copy, which the linker loads for the game's stand-ins when it
// takes them for a library apart from the app (Android 8 to 10 before LWJGL's dlopen was
// a plain call), never gets the screen's window or the player's input:
// the game would start and draw nothing. Said once, into the game's output (a report
// carries it) and Android's log.
static void one_copy(void) {
  static atomic_int said;
  if (atomic_load(&started) || atomic_exchange(&said, 1)) return;
  LOG_ERROR("host: a second copy of the game host");
  fprintf(stderr, "host: a second copy of the game host\n");
  fflush(stderr);
}

EXPORT ANativeWindow *gamehost_window_wait(int wait_seconds) {
  one_copy();
  struct timespec until;
  deadline(&until, wait_seconds > 0 ? wait_seconds : 0);
  pthread_mutex_lock(&state_lock);
  while (window == NULL) {
    if (pthread_cond_timedwait(&state_changed, &state_lock, &until) == ETIMEDOUT) break;
  }
  ANativeWindow *result = window;
  if (result != NULL) {
    ANativeWindow_acquire(result);
    window_taken++;
  }
  pthread_mutex_unlock(&state_lock);
  return result;
}

EXPORT ANativeWindow *gamehost_window(void) { return gamehost_window_wait(WINDOW_WAIT_SECONDS); }

EXPORT void gamehost_window_release(ANativeWindow *taken) {
  if (taken == NULL) return;
  ANativeWindow_release(taken);
  pthread_mutex_lock(&state_lock);
  if (window_taken > 0) window_taken--;
  pthread_cond_broadcast(&state_changed);
  pthread_mutex_unlock(&state_lock);
}

EXPORT uint32_t gamehost_window_generation(void) {
  pthread_mutex_lock(&state_lock);
  uint32_t generation = window_generation;
  pthread_mutex_unlock(&state_lock);
  return generation;
}

EXPORT int gamehost_poll_event(struct gamehost_event *event) {
  pthread_mutex_lock(&state_lock);
  int taken = 1;
  if (pending_close) {
    *event = (struct gamehost_event){.type = GAMEHOST_CLOSE};
    pending_close = 0;
  } else if (pending_focus >= 0) {
    *event = (struct gamehost_event){.type = GAMEHOST_FOCUS, .action = pending_focus};
    pending_focus = -1;
  } else if (dropped_input && events_count == 0) {
    *event = (struct gamehost_event){.type = GAMEHOST_RELEASE_ALL};
    dropped_input = 0;
  } else if (events_count == 0) {
    taken = 0;
  } else {
    *event = events[events_head];
    events_head = (events_head + 1) % EVENTS;
    events_count--;
  }
  pthread_mutex_unlock(&state_lock);
  return taken;
}

EXPORT void gamehost_wait_event(double seconds) {
  struct timespec until;
  if (seconds >= 0) deadline(&until, seconds > 3600 ? 3600 : seconds);
  pthread_mutex_lock(&state_lock);
  uint32_t generation = window_generation;
  while (events_count == 0 && !woken && !pending_close && pending_focus < 0 && !dropped_input &&
         generation == window_generation) {
    if (seconds < 0) {
      pthread_cond_wait(&state_changed, &state_lock);
    } else if (pthread_cond_timedwait(&state_changed, &state_lock, &until) == ETIMEDOUT) {
      break;
    }
  }
  woken = 0;
  pthread_mutex_unlock(&state_lock);
}

EXPORT int gamehost_wait_shown(void) {
  pthread_mutex_lock(&state_lock);
  while (window == NULL && !closed) pthread_cond_wait(&state_changed, &state_lock);
  int shown = window != NULL;
  pthread_mutex_unlock(&state_lock);
  return shown;
}

static atomic_int grabbed;

static pthread_mutex_t clipboard_lock = PTHREAD_MUTEX_INITIALIZER;
static char *copied;          // what the game copied last, for the system's clipboard
static uint32_t copied_count;  // goes up with each copy
static char *pasted;          // what the player pasted last, from the system's clipboard
static uint32_t pasted_count;

// A copy of at most GAMEHOST_CLIPBOARD_MAX bytes, cut at a whole UTF-8 character.
static char *clip_text(const char *text, size_t length) {
  if (length > GAMEHOST_CLIPBOARD_MAX) {
    length = GAMEHOST_CLIPBOARD_MAX;
    while (length > 0 && ((unsigned char)text[length] & 0xC0) == 0x80) length--;
  }
  char *copy = malloc(length + 1);
  if (copy == NULL) return NULL;
  memcpy(copy, text, length);
  copy[length] = '\0';
  return copy;
}

EXPORT void gamehost_clipboard_copy(const char *text) {
  if (text == NULL) return;
  char *copy = clip_text(text, strnlen(text, GAMEHOST_CLIPBOARD_MAX + 1));
  if (copy == NULL) return;
  pthread_mutex_lock(&clipboard_lock);
  free(copied);
  copied = copy;
  copied_count++;
  pthread_mutex_unlock(&clipboard_lock);
}

EXPORT char *gamehost_clipboard_pasted(uint32_t *seen) {
  char *copy = NULL;
  pthread_mutex_lock(&clipboard_lock);
  if (pasted != NULL && *seen != pasted_count) {
    copy = clip_text(pasted, strlen(pasted));
    *seen = pasted_count;
  }
  pthread_mutex_unlock(&clipboard_lock);
  return copy;
}

// Links and folders the game asks to open, as
// UTF-16, oldest first: 26.x through SDL_OpenURL (android/game/sdl), older games through
// "xdg-open" or java.awt.Desktop, which our Java runtimes hand here (android/jre/*/open.diff,
// AndroidOpen). The game screen takes them on its frames; a game that asks faster than
// that loses the newest, which only a mod would do.
#define LINKS_WAITING 4
static pthread_mutex_t link_lock = PTHREAD_MUTEX_INITIALIZER;
static jchar *links[LINKS_WAITING];
static jsize link_lengths[LINKS_WAITING];
static int link_count;

// 0 when taken, 1 when refused (empty, longer than GAMEHOST_LINK_MAX, a control
// character, too many waiting). Takes the text it is given.
static int queue_link(jchar *text, jsize length) {
  int refused = length <= 0 || length > GAMEHOST_LINK_MAX;
  for (jsize i = 0; !refused && i < length; i++) refused = text[i] < 0x20 || text[i] == 0x7F;
  pthread_mutex_lock(&link_lock);
  if (!refused && link_count < LINKS_WAITING) {
    links[link_count] = text;
    link_lengths[link_count] = length;
    link_count++;
    text = NULL;
  } else {
    refused = 1;
  }
  pthread_mutex_unlock(&link_lock);
  free(text);
  return refused;
}

EXPORT int gamehost_open_link(const char *target) {
  if (target == NULL) return 1;
  size_t bytes = strnlen(target, GAMEHOST_LINK_MAX * 4 + 1);
  if (bytes == 0 || bytes > GAMEHOST_LINK_MAX * 4) return 1;
  jchar *text = malloc(bytes * sizeof(jchar));
  if (text == NULL) return 1;
  // UTF-8 to UTF-16; a broken sequence is refused.
  jsize length = 0;
  for (size_t i = 0; i < bytes;) {
    unsigned char c = (unsigned char)target[i];
    uint32_t point;
    size_t more;
    if (c < 0x80) {
      point = c;
      more = 0;
    } else if ((c & 0xE0) == 0xC0) {
      point = c & 0x1Fu;
      more = 1;
    } else if ((c & 0xF0) == 0xE0) {
      point = c & 0x0Fu;
      more = 2;
    } else if ((c & 0xF8) == 0xF0) {
      point = c & 0x07u;
      more = 3;
    } else {
      free(text);
      return 1;
    }
    if (more > bytes - 1 - i) {  // cut off at the end
      free(text);
      return 1;
    }
    for (size_t k = 1; k <= more; k++) {
      unsigned char next = (unsigned char)target[i + k];
      if ((next & 0xC0) != 0x80) {
        free(text);
        return 1;
      }
      point = (point << 6) | (next & 0x3Fu);
    }
    static const uint32_t least[] = {0, 0x80, 0x800, 0x10000};
    if (point < least[more] || point > 0x10FFFF || (point >= 0xD800 && point <= 0xDFFF)) {
      free(text);
      return 1;
    }
    if (point >= 0x10000) {
      point -= 0x10000;
      text[length++] = (jchar)(0xD800 + (point >> 10));
      text[length++] = (jchar)(0xDC00 + (point & 0x3FFu));
    } else {
      text[length++] = (jchar)point;
    }
    i += more + 1;
  }
  return queue_link(text, length);
}

// AndroidOpen.open in our Java runtimes (android/jre/*/open.diff), registered on the
// game's VM when it starts: 0 when taken, 1 when refused.
static jint JNICALL android_open(JNIEnv *env, jclass clazz, jstring target) {
  (void)clazz;
  if (target == NULL) return 1;
  jsize length = (*env)->GetStringLength(env, target);
  if (length <= 0 || length > GAMEHOST_LINK_MAX) return 1;
  jchar *text = malloc((size_t)length * sizeof(jchar));
  if (text == NULL) return 1;
  (*env)->GetStringRegion(env, target, 0, length, text);
  return queue_link(text, length);
}

// AndroidOpen.ready: the host is here.
static jint JNICALL android_open_ready(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  return 1;
}

// Java 8 has AndroidOpen in sun.misc, the later ones in jdk.internal.misc. A runtime
// without it (built before open.diff) opens nothing, as before.
static void register_android_open(JNIEnv *env) {
  static const char *const names[] = {"jdk/internal/misc/AndroidOpen", "sun/misc/AndroidOpen"};
  static const JNINativeMethod methods[] = {
      {"open", "(Ljava/lang/String;)I", (void *)android_open},
      {"ready", "()I", (void *)android_open_ready},
  };
  for (size_t i = 0; i < sizeof(names) / sizeof(names[0]); i++) {
    jclass type = (*env)->FindClass(env, names[i]);
    if (type == NULL) {
      (*env)->ExceptionClear(env);
      continue;
    }
    jint registered = (*env)->RegisterNatives(env, type, methods, 2);
    (*env)->DeleteLocalRef(env, type);
    if (registered == JNI_OK) {
      LOG("links from the game go to the game screen");
      return;
    }
    (*env)->ExceptionClear(env);
  }
  LOG("this Java runtime cannot hand links to the game screen");
}

// ProcessImpl.forkAndExec of Java 17, 21 and 25: refused before anything is forked.
static jint JNICALL no_program(JNIEnv *env, jobject self, jint mode, jbyteArray helper,
                               jbyteArray program, jbyteArray args, jint arg_count,
                               jbyteArray environment, jint environment_count, jbyteArray folder,
                               jintArray files, jboolean one_output) {
  (void)self, (void)mode, (void)helper, (void)program, (void)args, (void)arg_count;
  (void)environment, (void)environment_count, (void)folder, (void)files, (void)one_output;
  jclass refused = (*env)->FindClass(env, "java/io/IOException");
  if (refused != NULL) (*env)->ThrowNew(env, refused, "error=13, Permission denied");
  return -1;
}

// These Javas start every program through their own jspawnhelper, and Android 10 and newer
// refuse to run it from the app's data, so a start always ends in an IOException. The fork
// before it can hang instead: where ARM code runs through a translation (a Chromebook with
// an Intel processor, Google's emulator), the child never reached the exec, and the game
// waited for it before its title screen (1.21.4 and 26.4.1, whose oshi asks programs about
// the processor and the graphics). So the same answer comes with no fork. Java 8 starts the
// system's own programs without a helper and keeps its way: its ProcessImpl has no such
// method.
static void refuse_programs(JNIEnv *env) {
  if (android_get_device_api_level() < 29) return;
  static const JNINativeMethod method = {"forkAndExec", "(I[B[B[BI[BI[B[IZ)I", (void *)no_program};
  jclass type = (*env)->FindClass(env, "java/lang/ProcessImpl");
  if (type != NULL && (*env)->RegisterNatives(env, type, &method, 1) == JNI_OK)
    LOG("programs the game starts are refused at once");
  if (type != NULL) (*env)->DeleteLocalRef(env, type);
  (*env)->ExceptionClear(env);
}

static pthread_mutex_t gamepad_lock = PTHREAD_MUTEX_INITIALIZER;
static struct gamehost_gamepad gamepad_now;
// When the game last asked for the gamepad's state, in seconds since boot (0: never).
static atomic_llong gamepad_asked;

static long long seconds_now(void) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  return (long long)now.tv_sec;
}

EXPORT int gamehost_gamepad(struct gamehost_gamepad *out, int by_game) {
  pthread_mutex_lock(&gamepad_lock);
  *out = gamepad_now;
  pthread_mutex_unlock(&gamepad_lock);
  if (by_game && out->connected) atomic_store(&gamepad_asked, seconds_now());
  return out->connected;
}

EXPORT void gamehost_set_grabbed(int value) { atomic_store(&grabbed, value ? 1 : 0); }

static atomic_int cursor_shape;

EXPORT void gamehost_set_cursor_shape(int shape) {
  atomic_store(&cursor_shape, shape >= 0 && shape < GAMEHOST_CURSOR_SHAPES ? shape : GAMEHOST_CURSOR_ARROW);
}

// The frame's scale on each side (gamehost.h), in 1/65536ths: the activity sets it
// with its surface's size.
#define FRAME_ONE 65536
static atomic_int frame_x = FRAME_ONE, frame_y = FRAME_ONE;

EXPORT void gamehost_frame_scale(float *x, float *y) {
  if (x) *x = (float)atomic_load(&frame_x) / FRAME_ONE;
  if (y) *y = (float)atomic_load(&frame_y) / FRAME_ONE;
}

// A side's scale from the activity, bounded: anything not from a quarter to one is one.
static int frame_part(jfloat value) {
  return value == value && value >= 0.25f && value <= 1.0f ? (int)(value * FRAME_ONE + 0.5f)
                                                           : FRAME_ONE;
}

// The bottom of the game's text field (gamehost.h), -1 for none, and how far the game
// screen lifted the picture over the phone's keyboard, in the screen's pixels: a touch on
// the screen is that much lower in the picture.
static atomic_int text_area_bottom = -1;
static atomic_int lift_px = 0;

EXPORT void gamehost_set_text_area(int bottom) {
  atomic_store(&text_area_bottom, bottom >= 0 && bottom <= 1000000 ? bottom : -1);
}

// ---------------------------------------------------------------------------------------
// The game's frames (stage 4): how long each took, in the format of the computer's
// frame counter (mod/agents/frames), so the launcher reads them the same way
// (src-tauri/src/frames.rs). Bins of 0.1 ms up to a second, the last one for longer frames; after a
// minute of warm-up from the first frame (the loading screens), `<run>/frames.json` gets
// the frames since then, every ten seconds and as the game ends. Only counts go there,
// and the seconds the frames took: the time the game was away from the screen is not
// game time, and a frame counts for at most a second, like the last bin.

#define FRAME_BINS 10000
#define FRAME_STEP_NANOS 100000LL
#define FRAME_WARM_UP_NANOS 60000000000LL
#define FRAME_EVERY_SECONDS 10
// {"version":1,"seconds":S,"step":100000,"bins":[[i,n],...]} for every bin at most.
#define FRAME_REPORT_MAX (FRAME_BINS * 30 + 128)

static _Atomic uint64_t frame_bins[FRAME_BINS];
// When the last frame was shown; 0 before the first and while the game is away.
static _Atomic int64_t frame_last;
// The time the counted frames took, in nanoseconds, each at most a second.
static _Atomic int64_t frame_shown_nanos;
static char *frames_path;
static pthread_mutex_t frames_lock = PTHREAD_MUTEX_INITIALIZER;
static int64_t frames_first = -1, frames_base_shown;
static uint64_t *frames_base;

static int write_all(int fd, const char *data, size_t length);

static int64_t frame_clock(void) {
  struct timespec now;
  clock_gettime(CLOCK_MONOTONIC, &now);
  return (int64_t)now.tv_sec * 1000000000LL + (int64_t)now.tv_nsec;
}

// The last half minute for the phone's FPS counter: in slices of a quarter
// second, each with its number, how many frames went to the screen in it and the
// longest of them in 0.1 ms. Only the thread that shows frames writes; the counter reads
// a slice by its number, and a slice of another number is one with no frames.
#define FRAME_SLICES 120
#define FRAME_SLICE_NANOS 250000000LL

static _Atomic int64_t slice_number[FRAME_SLICES];
static _Atomic uint32_t slice_frames[FRAME_SLICES];
static _Atomic uint32_t slice_longest[FRAME_SLICES];

static void frame_sliced(int64_t now, int64_t took) {
  int64_t number = now / FRAME_SLICE_NANOS;
  int i = (int)(number % FRAME_SLICES);
  if (atomic_load_explicit(&slice_number[i], memory_order_relaxed) != number) {
    atomic_store_explicit(&slice_frames[i], 0, memory_order_relaxed);
    atomic_store_explicit(&slice_longest[i], 0, memory_order_relaxed);
    atomic_store_explicit(&slice_number[i], number, memory_order_release);
  }
  atomic_fetch_add_explicit(&slice_frames[i], 1, memory_order_relaxed);
  if (took > 0) {
    int64_t tenths = took / FRAME_STEP_NANOS;
    uint32_t longest = tenths > UINT32_MAX ? UINT32_MAX : (uint32_t)tenths;
    if (longest > atomic_load_explicit(&slice_longest[i], memory_order_relaxed)) {
      atomic_store_explicit(&slice_longest[i], longest, memory_order_relaxed);
    }
  }
}
static void pace_frame(int64_t now, int64_t last);

// The whole run's frames for the game screen's "stopped on the start screen" note
// (GameHost.swaps): how many a stand-in began to send to the screen, how many of them
// arrived, how many times the game had no window to draw on or the screen refused the
// frame, and since when a frame is on its way (0: none is). A start screen that never
// goes is then told apart: the game never drew, it never got its window, or the screen
// took no frame.
static _Atomic uint32_t swaps_begun, swaps_shown, swaps_unshown;
static _Atomic int64_t swap_open_since;

EXPORT void gamehost_frame_shown(int shown) {
  atomic_store_explicit(&swap_open_since, 0, memory_order_relaxed);
  if (!shown) {
    atomic_fetch_add_explicit(&swaps_unshown, 1, memory_order_relaxed);
    atomic_store_explicit(&frame_last, 0, memory_order_relaxed);
    return;
  }
  atomic_fetch_add_explicit(&swaps_shown, 1, memory_order_relaxed);
  int64_t now = frame_clock();
  int64_t last = atomic_exchange_explicit(&frame_last, now, memory_order_relaxed);
  frame_sliced(now, last > 0 ? now - last : 0);
  if (last <= 0) return;
  int64_t bin = (now - last) / FRAME_STEP_NANOS;
  if (bin < 0) bin = 0;
  if (bin >= FRAME_BINS) bin = FRAME_BINS - 1;
  atomic_fetch_add_explicit(&frame_bins[bin], 1, memory_order_relaxed);
  int64_t took = now - last;
  if (took > FRAME_BINS * FRAME_STEP_NANOS) took = FRAME_BINS * FRAME_STEP_NANOS;
  if (took > 0) atomic_fetch_add_explicit(&frame_shown_nanos, took, memory_order_relaxed);
  pace_frame(now, last);
}

// ---------------------------------------------------------------------------------------
// Steady frames on the phone: the screen's refresh rate the activity chose, the
// frame's work time reported to Android's performance hints (Android 13 and newer), and
// the drawing thread on the processor's big cores. The activity says which of the last
// two it allows now (none while the phone is very hot, or the update server turned them
// off for this phone); this side does them on the drawing thread, where the frames are.

// What the activity allows (GameHost.pace): the frame hint, the big cores, the background
// threads out of the way.
#define GAMEHOST_PACE_HINT 1
#define GAMEHOST_PACE_CORES 2
#define GAMEHOST_PACE_THREADS 4

static atomic_int refresh_hz = 60;
static atomic_int pace_allowed;
// The thread that drew the last frame.
static atomic_int frames_thread;
// When this frame's swap began, on the drawing thread; 0 when the stand-in never said.
static _Atomic int64_t swapping_at;

EXPORT int gamehost_refresh_rate(void) { return atomic_load(&refresh_hz); }

EXPORT void gamehost_frame_swapping(void) {
  int64_t now = frame_clock();
  atomic_store_explicit(&swapping_at, now, memory_order_relaxed);
  atomic_fetch_add_explicit(&swaps_begun, 1, memory_order_relaxed);
  atomic_store_explicit(&swap_open_since, now, memory_order_relaxed);
}

// Android's performance hints, looked up by name: the NDK has them from Android 13 (API
// 33), above the app's lowest Android. Opaque handles.
static struct {
  int looked;
  void *(*manager)(void);
  void *(*create)(void *manager, const int32_t *threads, size_t count, int64_t target);
  int (*update)(void *session, int64_t target);
  int (*report)(void *session, int64_t actual);
  void (*close)(void *session);
} hint;
// Only the drawing thread touches these.
static void *hint_session;
static int64_t hint_target;
static int hint_failed;

static int hint_look(void) {
  if (hint.looked) return hint.report != NULL;
  hint.looked = 1;
  void *android = dlopen("libandroid.so", RTLD_NOW | RTLD_LOCAL);
  if (android == NULL) return 0;
  *(void **)&hint.manager = dlsym(android, "APerformanceHint_getManager");
  *(void **)&hint.create = dlsym(android, "APerformanceHint_createSession");
  *(void **)&hint.update = dlsym(android, "APerformanceHint_updateTargetWorkDuration");
  *(void **)&hint.report = dlsym(android, "APerformanceHint_reportActualWorkDuration");
  *(void **)&hint.close = dlsym(android, "APerformanceHint_closeSession");
  if (hint.manager == NULL || hint.create == NULL || hint.update == NULL ||
      hint.report == NULL || hint.close == NULL) {
    hint.report = NULL;
    return 0;
  }
  return 1;
}

static void hint_frame(int allowed, int64_t target, int64_t work) {
  if (!allowed) {
    if (hint_session != NULL) {
      hint.close(hint_session);
      hint_session = NULL;
      LOG("pace: hint off");
    }
    return;
  }
  if (hint_failed) return;
  if (hint_session == NULL) {
    if (!hint_look()) {
      hint_failed = 1;
      LOG("pace: no hint on this Android");
      return;
    }
    void *manager = hint.manager();
    int32_t thread = (int32_t)gettid();
    hint_session = manager != NULL ? hint.create(manager, &thread, 1, target) : NULL;
    if (hint_session == NULL) {
      hint_failed = 1;
      LOG("pace: the hint session was refused");
      return;
    }
    hint_target = target;
    LOG("pace: hint on, %lld us a frame", (long long)(target / 1000));
  } else if (target != hint_target) {
    hint.update(hint_session, target);
    hint_target = target;
    LOG("pace: hint %lld us a frame", (long long)(target / 1000));
  }
  // A frame's work is at least a tenth of a millisecond and at most a second; anything
  // else is a pause, not a frame.
  if (work >= 100000LL && work <= 1000000000LL) hint.report(hint_session, work);
}

// The cores whose top speed is above the slowest cores' (`/sys/devices/system/cpu/
// cpu<n>/cpufreq/cpuinfo_max_freq`, at most 64 cores, 32 bytes a file, as smooth.rs reads
// them): the big ones. 0 when every core is as fast, or none could be read.
static int big_cores(cpu_set_t *out) {
  long top[64];
  long slowest = 0, fastest = 0;
  for (int n = 0; n < 64; n++) {
    top[n] = 0;
    char path[96], text[32];
    snprintf(path, sizeof path, "/sys/devices/system/cpu/cpu%d/cpufreq/cpuinfo_max_freq", n);
    int fd = open(path, O_RDONLY | O_CLOEXEC);
    if (fd < 0) continue;
    ssize_t got = read(fd, text, sizeof text - 1);
    close(fd);
    if (got <= 0) continue;
    text[got] = 0;
    long khz = strtol(text, NULL, 10);
    if (khz < 100000 || khz > 10000000) continue;
    top[n] = khz;
    if (slowest == 0 || khz < slowest) slowest = khz;
    if (khz > fastest) fastest = khz;
  }
  if (fastest == slowest) return 0;
  CPU_ZERO(out);
  int count = 0;
  for (int n = 0; n < 64; n++) {
    if (top[n] > slowest) {
      CPU_SET(n, out);
      count++;
    }
  }
  return count;
}

// Every core the phone has, not the ones the asking thread may use now: a game hidden for a
// moment is held on the small cores by Android.
static int every_core(cpu_set_t *out) {
  CPU_ZERO(out);
  long cores = sysconf(_SC_NPROCESSORS_CONF);
  for (int n = 0; n < 64 && n < cores; n++) CPU_SET(n, out);
  return CPU_COUNT(out);
}

// Android refused the big cores: a hidden game's threads are held on others, so it is asked
// again this many frames later, and no more than CORES_TRIES times.
#define CORES_AGAIN 300
#define CORES_TRIES 10

// Android forgets the choice as the game leaves the screen and comes back, on the phones of
// the lab (Android 9 and 14): every so many frames it is looked at and made again.
#define CORES_LOOK 60

// Only the drawing thread touches these.
static int cores_pinned, cores_failed, cores_wait, cores_tried;
static cpu_set_t cores_kept;

static void drawing_seen(void);

static void cores_frame(int allowed) {
  if (!allowed) {
    if (cores_pinned) {
      cores_pinned = 0;
      cpu_set_t all;
      if (every_core(&all) > 0 && sched_setaffinity(0, sizeof all, &all) == 0) LOG("pace: any core");
    }
    return;
  }
  if (cores_failed) return;
  if (cores_wait > 0) {
    cores_wait--;
    return;
  }
  if (cores_pinned) {
    cores_wait = CORES_LOOK;
    cpu_set_t now;
    if (sched_getaffinity(0, sizeof now, &now) != 0 || CPU_EQUAL(&now, &cores_kept)) return;
    cores_pinned = 0;
  }
  cpu_set_t big;
  int count = big_cores(&big);
  if (count == 0) {
    cores_failed = 1;
    LOG("pace: no big cores to keep to");
    return;
  }
  if (sched_setaffinity(0, sizeof big, &big) != 0) {
    int error = errno;
    // EPERM: this Android forbids the call. EINVAL: it keeps the thread to other cores now.
    if (error == EINVAL && ++cores_tried < CORES_TRIES) cores_wait = CORES_AGAIN;
    else cores_failed = 1;
    LOG("pace: the big cores were refused, error %d, %s", error, cores_failed ? "for good" : "asked again later");
    return;
  }
  // What Android left of them, if not all.
  if (sched_getaffinity(0, sizeof cores_kept, &cores_kept) != 0) cores_kept = big;
  cores_pinned = 1;
  cores_wait = CORES_LOOK;
  cores_tried = 0;
  unsigned long long mask = 0;
  for (int n = 0; n < 64; n++) {
    if (CPU_ISSET(n, &big)) mask |= 1ULL << n;
  }
  LOG("pace: big cores %llx of %d", mask, count);
}

static void pace_frame(int64_t now, int64_t last) {
  atomic_store_explicit(&frames_thread, (int)gettid(), memory_order_relaxed);
  int allowed = atomic_load(&pace_allowed);
  int hz = atomic_load(&refresh_hz);
  int64_t began = atomic_exchange_explicit(&swapping_at, 0, memory_order_relaxed);
  // The frame's work: from the last frame shown until its own swap began. Without a
  // swap's start the time would hold the wait for the screen, which is not work.
  int64_t work = last > 0 && began > last && began <= now ? began - last : 0;
  hint_frame(allowed & GAMEHOST_PACE_HINT, 1000000000LL / hz, work);
  cores_frame(allowed & GAMEHOST_PACE_CORES);
  drawing_seen();
}

// The frames since the warm-up, written whole before it is in place.
static void write_frames(void) {
  if (frames_path == NULL) return;
  pthread_mutex_lock(&frames_lock);
  static uint64_t bins[FRAME_BINS];
  uint64_t total = 0;
  for (int i = 0; i < FRAME_BINS; i++) {
    bins[i] = atomic_load_explicit(&frame_bins[i], memory_order_relaxed);
    total += bins[i];
  }
  int64_t shown = atomic_load_explicit(&frame_shown_nanos, memory_order_relaxed);
  int64_t now = frame_clock();
  char *text = NULL, *part = NULL;
  if (frames_base == NULL) {
    if (total > 0 && frames_first < 0) frames_first = now;
    if (total > 0 && now - frames_first >= FRAME_WARM_UP_NANOS) {
      frames_base = malloc(sizeof bins);
      if (frames_base != NULL) {
        memcpy(frames_base, bins, sizeof bins);
        frames_base_shown = shown;
      }
    }
    goto done;
  }
  text = malloc(FRAME_REPORT_MAX);
  if (text == NULL || asprintf(&part, "%s.part", frames_path) < 0) goto done;
  int length = snprintf(text, FRAME_REPORT_MAX,
                        "{\"version\":1,\"seconds\":%lld,\"step\":%lld,\"bins\":[",
                        (long long)((shown - frames_base_shown) / 1000000000LL), FRAME_STEP_NANOS);
  int any = 0;
  for (int i = 0; i < FRAME_BINS && length > 0 && length < FRAME_REPORT_MAX; i++) {
    uint64_t count = bins[i] > frames_base[i] ? bins[i] - frames_base[i] : 0;
    if (count == 0) continue;
    length += snprintf(text + length, (size_t)(FRAME_REPORT_MAX - length), "%s[%d,%llu]",
                       any ? "," : "", i, (unsigned long long)count);
    any = 1;
  }
  if (!any || length <= 0 || length >= FRAME_REPORT_MAX - 2) goto done;
  length += snprintf(text + length, (size_t)(FRAME_REPORT_MAX - length), "]}");
  int fd = open(part, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC | O_NOFOLLOW, 0600);
  if (fd < 0) goto done;
  int whole = write_all(fd, text, (size_t)length) == 0;
  close(fd);
  if (whole) rename(part, frames_path);
done:
  free(text);
  free(part);
  pthread_mutex_unlock(&frames_lock);
}

static void *frames_watch(void *arg) {
  (void)arg;
  for (;;) {
    sleep(FRAME_EVERY_SECONDS);
    write_frames();
  }
  return NULL;
}

EXPORT void gamehost_wake(void) {
  pthread_mutex_lock(&state_lock);
  woken = 1;
  pthread_cond_broadcast(&state_changed);
  pthread_mutex_unlock(&state_lock);
}

// ---------------------------------------------------------------------------------------
// The game's standard output and error. A game the launcher started writes them into its
// run's folder (game.out), which the launcher's core follows and redacts; the system log
// gets them, a line at a time under the tag "game", only when the activity asks (the phone
// lab's check, and debug builds).

// The run's folder's files, or NULL for the lab's check.
static char *output_path, *exit_path;
static int log_output = 1;
// game.out stops growing here: a game that floods its output cannot fill the phone.
#define MAX_OUTPUT (64L * 1024 * 1024)

static pthread_mutex_t pump_lock = PTHREAD_MUTEX_INITIALIZER;
static int pump_running;

static int write_all(int fd, const char *data, size_t length) {
  while (length > 0) {
    ssize_t wrote = write(fd, data, length);
    if (wrote < 0 && errno == EINTR) continue;
    if (wrote <= 0) return -1;
    data += wrote;
    length -= (size_t)wrote;
  }
  return 0;
}

static void *pump_output(void *arg) {
  int fd = (int)(intptr_t)arg;
  int out = -1;
  long written = 0;
  if (output_path != NULL) {
    out = open(output_path, O_WRONLY | O_CREAT | O_APPEND | O_CLOEXEC | O_NOFOLLOW, 0600);
    if (out < 0) LOG_ERROR("the game's output file does not open");
  }
  char line[1024];
  size_t used = 0;
  for (;;) {
    char chunk[4096];
    ssize_t got = read(fd, chunk, sizeof chunk);
    if (got < 0 && errno == EINTR) continue;
    if (got <= 0) break;
    if (out >= 0 && written < MAX_OUTPUT) {
      size_t room = (size_t)(MAX_OUTPUT - written);
      size_t length = (size_t)got < room ? (size_t)got : room;
      write_all(out, chunk, length);
      written += (long)length;
      if (written >= MAX_OUTPUT) {
        static const char cut[] = "\n[the game's output is cut here: it reached 64 MB]\n";
        write_all(out, cut, sizeof cut - 1);
      }
    }
    if (!log_output) continue;
    for (ssize_t i = 0; i < got; i++) {
      char c = chunk[i];
      if (c == '\n' || used == sizeof line - 1) {
        line[used] = '\0';
        __android_log_write(ANDROID_LOG_INFO, TAG, line);
        used = 0;
        if (c == '\n') continue;
      }
      line[used++] = c;
    }
  }
  if (log_output && used > 0) {
    line[used] = '\0';
    __android_log_write(ANDROID_LOG_INFO, TAG, line);
  }
  if (out >= 0) close(out);
  close(fd);
  pthread_mutex_lock(&pump_lock);
  pump_running = 0;
  pthread_cond_broadcast(&pump_finished);
  pthread_mutex_unlock(&pump_lock);
  return NULL;
}

static int redirect_output(void) {
  int pipe_fds[2];
  if (pipe2(pipe_fds, O_CLOEXEC) != 0) return -1;
  setvbuf(stdout, NULL, _IOLBF, 0);
  setvbuf(stderr, NULL, _IONBF, 0);
  // dup2 leaves the copies without O_CLOEXEC: they are the process's own output.
  if (dup2(pipe_fds[1], STDOUT_FILENO) < 0 || dup2(pipe_fds[1], STDERR_FILENO) < 0) {
    close(pipe_fds[0]);
    close(pipe_fds[1]);
    return -1;
  }
  close(pipe_fds[1]);
  pump_running = 1;
  pthread_t pump;
  if (pthread_create(&pump, NULL, pump_output, (void *)(intptr_t)pipe_fds[0]) != 0) {
    pump_running = 0;
    close(pipe_fds[0]);
    return -1;
  }
  pthread_detach(pump);
  return 0;
}

// Lets the pump write what is still in the pipe, for at most two seconds: the output's
// last lines (a crash's report) are what the launcher needs most.
static void drain_output(void) {
  fflush(stdout);
  fflush(stderr);
  int null_fd = open("/dev/null", O_WRONLY | O_CLOEXEC);
  if (null_fd < 0) return;
  // The pipe's last writers go: the pump then reads to its end.
  dup2(null_fd, STDOUT_FILENO);
  dup2(null_fd, STDERR_FILENO);
  close(null_fd);
  struct timespec until;
  deadline(&until, 2);
  pthread_mutex_lock(&pump_lock);
  while (pump_running) {
    if (pthread_cond_timedwait(&pump_finished, &pump_lock, &until) == ETIMEDOUT) break;
  }
  pthread_mutex_unlock(&pump_lock);
}

// The exit code for the launcher, written whole before it is in place.
static void write_exit(int code) {
  if (exit_path == NULL) return;
  char *part = NULL;
  if (asprintf(&part, "%s.part", exit_path) < 0) return;
  int fd = open(part, O_WRONLY | O_CREAT | O_TRUNC | O_CLOEXEC | O_NOFOLLOW, 0600);
  if (fd >= 0) {
    char text[16];
    int length = snprintf(text, sizeof text, "%d\n", code);
    if (length > 0) write_all(fd, text, (size_t)length);
    fsync(fd);
    close(fd);
    rename(part, exit_path);
  }
  free(part);
}

// ---------------------------------------------------------------------------------------
// The game's VM.

struct launch {
  char *jvm;          // <java home>/lib/server/libjvm.so (Java 8: lib/aarch64/server)
  char *main_class;   // with dots
  int option_count;
  char **options;
  int arg_count;
  char **args;
};

static void finish(int code) {
  write_frames();
  drain_output();
  write_exit(code);
  LOG("game exit %d", code);
  // Not exit(): the process also holds Android's runtime, whose static destructors do not
  // expect to run while its threads still do. The game process has nothing to save.
  _exit(code);
}

// System.exit() and the VM's own aborts end here.
static void JNICALL vm_exit(jint code) { finish((int)code); }
static void JNICALL vm_abort(void) { finish(134); }

// ---------------------------------------------------------------------------------------
// Java stacks on request. Android's own runtime takes SIGQUIT in an app's process, so the
// VM's thread dump never comes; instead a thread here prints Java threads' names, states
// and frames to the output, as `"name" STATE` and `\tat frame` lines. Class and method
// names only. The phone lab's builds (log_output) ask by creating `<run>/game.stacks` and
// get every thread; the game screen asks when the player stops a game that never left
// its start screen (GameHost.stacks) and gets the threads that draw and start the game,
// so a player's report says where the game stood.

static char *stacks_path;
// `<run>/game.render`: the debug build's look at where the drawing threads are, every few
// seconds (GameActivity), printed like the game screen's short answer.
static char *render_path;
// The game screen asked (1), and how many times its answer was printed.
static atomic_int stacks_asked;
static atomic_int stacks_printed;

// The threads a short answer names: the one that draws and the ones that start the game.
static int draws_or_starts(const char *name) {
  return name != NULL && (strcmp(name, "Render thread") == 0 || strcmp(name, "main") == 0 ||
                          strncmp(name, "Client", 6) == 0);
}

static jobject call_object(JNIEnv *env, jobject on, const char *class_name, const char *name,
                           const char *signature) {
  jclass type = (*env)->FindClass(env, class_name);
  if (type == NULL) return NULL;
  jmethodID method = (*env)->GetMethodID(env, type, name, signature);
  (*env)->DeleteLocalRef(env, type);
  return method ? (*env)->CallObjectMethod(env, on, method) : NULL;
}

// A Java string's text, then a newline.
static void print_string(JNIEnv *env, FILE *to, const char *before, jobject text) {
  const char *chars = text ? (*env)->GetStringUTFChars(env, (jstring)text, NULL) : NULL;
  fprintf(to, "%s%s\n", before, chars ? chars : "?");
  if (chars) (*env)->ReleaseStringUTFChars(env, (jstring)text, chars);
}

// How the game's main thread ended by an error, on standard error, past the game's own
// System.err: a loader puts its logger there, and an error thrown while the VM describes
// the first one is lost (reports of Forge 1.12.2 that end at `Exception in thread "main" `).
// The text, the frames, then the suppressed errors and the cause, as Java prints them; `left`
// errors at most in all, since errors may name each other.
static void print_thrown(JNIEnv *env, jthrowable thrown, const char *before, int depth, int *left) {
  if (thrown == NULL || depth > 8 || *left <= 0 || (*env)->PushLocalFrame(env, 32) != JNI_OK) {
    (*env)->ExceptionClear(env);
    return;
  }
  *left -= 1;
  jobject text = call_object(env, thrown, "java/lang/Throwable", "toString", "()Ljava/lang/String;");
  if ((*env)->ExceptionCheck(env)) {
    // Its own words failed: its class's name.
    (*env)->ExceptionClear(env);
    text = call_object(env, (*env)->GetObjectClass(env, thrown), "java/lang/Class", "getName",
                       "()Ljava/lang/String;");
    (*env)->ExceptionClear(env);
  }
  print_string(env, stderr, before, text);
  jobjectArray frames = (jobjectArray)call_object(env, thrown, "java/lang/Throwable", "getStackTrace",
                                                  "()[Ljava/lang/StackTraceElement;");
  (*env)->ExceptionClear(env);
  jsize count = frames ? (*env)->GetArrayLength(env, frames) : 0;
  for (jsize i = 0; i < count && i < 64; i++) {
    jobject frame = (*env)->GetObjectArrayElement(env, frames, i);
    jobject line = frame ? call_object(env, frame, "java/lang/Object", "toString", "()Ljava/lang/String;") : NULL;
    (*env)->ExceptionClear(env);
    print_string(env, stderr, "\tat ", line);
    if (line) (*env)->DeleteLocalRef(env, line);
    if (frame) (*env)->DeleteLocalRef(env, frame);
  }
  jobjectArray others = (jobjectArray)call_object(env, thrown, "java/lang/Throwable", "getSuppressed",
                                                  "()[Ljava/lang/Throwable;");
  (*env)->ExceptionClear(env);
  jsize more = others ? (*env)->GetArrayLength(env, others) : 0;
  for (jsize i = 0; i < more && i < 8; i++) {
    jthrowable other = (jthrowable)(*env)->GetObjectArrayElement(env, others, i);
    print_thrown(env, other, "\tSuppressed: ", depth + 1, left);
    if (other) (*env)->DeleteLocalRef(env, other);
  }
  jthrowable cause = (jthrowable)call_object(env, thrown, "java/lang/Throwable", "getCause",
                                             "()Ljava/lang/Throwable;");
  (*env)->ExceptionClear(env);
  print_thrown(env, cause, "Caused by: ", depth + 1, left);
  (*env)->PopLocalFrame(env, NULL);
}

static void print_stacks(JNIEnv *env, int every) {
  jclass thread_class = (*env)->FindClass(env, "java/lang/Thread");
  jmethodID all = thread_class ? (*env)->GetStaticMethodID(env, thread_class, "getAllStackTraces",
                                                           "()Ljava/util/Map;")
                               : NULL;
  jobject map = all ? (*env)->CallStaticObjectMethod(env, thread_class, all) : NULL;
  jobject entries = map ? call_object(env, map, "java/util/Map", "entrySet", "()Ljava/util/Set;") : NULL;
  jobjectArray list = entries ? (jobjectArray)call_object(env, entries, "java/util/Set", "toArray",
                                                          "()[Ljava/lang/Object;")
                              : NULL;
  if (list == NULL) {
    (*env)->ExceptionClear(env);
    printf("Java stacks: none came\n");
    fflush(stdout);
    return;
  }
  jsize count = (*env)->GetArrayLength(env, list);
  printf("Java stacks of %d threads\n", (int)count);
  for (jsize i = 0; i < count && i < 256; i++) {
    jobject entry = (*env)->GetObjectArrayElement(env, list, i);
    jobject thread = call_object(env, entry, "java/util/Map$Entry", "getKey", "()Ljava/lang/Object;");
    jobjectArray frames = (jobjectArray)call_object(env, entry, "java/util/Map$Entry", "getValue",
                                                    "()Ljava/lang/Object;");
    jobject name = thread ? call_object(env, thread, "java/lang/Thread", "getName", "()Ljava/lang/String;") : NULL;
    jobject state = thread ? call_object(env, thread, "java/lang/Thread", "getState",
                                         "()Ljava/lang/Thread$State;")
                           : NULL;
    jobject state_name = state ? call_object(env, state, "java/lang/Enum", "name", "()Ljava/lang/String;") : NULL;
    const char *chars = name ? (*env)->GetStringUTFChars(env, (jstring)name, NULL) : NULL;
    const char *word = state_name ? (*env)->GetStringUTFChars(env, (jstring)state_name, NULL) : NULL;
    int wanted = every || draws_or_starts(chars);
    if (wanted) printf("\"%s\" %s\n", chars ? chars : "?", word ? word : "?");
    if (chars) (*env)->ReleaseStringUTFChars(env, (jstring)name, chars);
    if (word) (*env)->ReleaseStringUTFChars(env, (jstring)state_name, word);
    jsize depth = frames && wanted ? (*env)->GetArrayLength(env, frames) : 0;
    for (jsize f = 0; f < depth && f < (every ? 24 : 40); f++) {
      jobject frame = (*env)->GetObjectArrayElement(env, frames, f);
      jobject text = frame ? call_object(env, frame, "java/lang/Object", "toString", "()Ljava/lang/String;") : NULL;
      print_string(env, stdout, "\tat ", text);
      if (text) (*env)->DeleteLocalRef(env, text);
      if (frame) (*env)->DeleteLocalRef(env, frame);
    }
    (*env)->ExceptionClear(env);
    (*env)->DeleteLocalRef(env, entry);
  }
  printf("Java stacks end\n");
  fflush(stdout);
}

static void *stacks_watch(void *arg) {
  JavaVM *vm = (JavaVM *)arg;
  for (;;) {
    struct timespec pause = {0, 250 * 1000 * 1000};
    nanosleep(&pause, NULL);
    int screen = atomic_exchange(&stacks_asked, 0);
    int lab = !screen && stacks_path != NULL && access(stacks_path, F_OK) == 0;
    if (!screen && !lab && render_path != NULL && access(render_path, F_OK) == 0) {
      unlink(render_path);
      screen = 2;
    }
    if (!screen && !lab) continue;
    if (lab) unlink(stacks_path);
    JNIEnv *env = NULL;
    JavaVMAttachArgs attach = {.version = JNI_VERSION_1_6, .name = "stacks-watch", .group = NULL};
    if ((*vm)->AttachCurrentThreadAsDaemon(vm, &env, &attach) == JNI_OK) {
      (*env)->PushLocalFrame(env, 4096);
      print_stacks(env, lab);
      (*env)->PopLocalFrame(env, NULL);
    }
    if (screen == 1) atomic_fetch_add(&stacks_printed, 1);
  }
  return NULL;
}

static void watch_stacks(JavaVM *vm) {
  size_t length = exit_path ? strlen(exit_path) : 0;
  // `<run>/game.exit` → `<run>/game.stacks`, for the lab's builds only.
  if (log_output && length >= 5 &&
      asprintf(&stacks_path, "%.*s.stacks", (int)(length - 5), exit_path) < 0) {
    stacks_path = NULL;
  }
  if (log_output && length >= 5 &&
      asprintf(&render_path, "%.*s.render", (int)(length - 5), exit_path) < 0) {
    render_path = NULL;
  }
  pthread_t watch;
  if (pthread_create(&watch, NULL, stacks_watch, vm) == 0) pthread_detach(watch);
}

// ---------------------------------------------------------------------------------------
// Where the drawing thread spends its time in native code: the graphics layer, the phone's
// driver or the C library, which Java's frames do not tell. Only on a Test Lab run that
// asks (LabPlay's NATIVE_LOOKS, debug builds): GameActivity makes `<run>/game.native`, and
// for as long as it is there a signal stops the drawing thread fifty times a second to note
// its own frames. Once a minute the commonest are printed, as library+offset and the
// nearest exported name: code places only, no data.

#define LOOK_FRAMES 8
#define LOOK_KINDS 1024

static char *native_path;
static atomic_int drawing_thread;
// Where the drawing thread's stack is: the frames are read no further.
static _Atomic uintptr_t drawing_stack_start, drawing_stack_end;

struct look {
  uintptr_t at[LOOK_FRAMES];
  int count;
};
// One look at a time: the asking thread sets it to 1, the signal's handler to 3 while it
// notes the frames and to 2 when they are ready. A signal that comes after its asker gave
// up finds no 1 and leaves.
static atomic_int look_state;
static struct look look_now;

// On the drawing thread, each frame: which one it is, and once what draws under it.
static void drawing_seen(void) {
  if (!log_output || atomic_load_explicit(&drawing_thread, memory_order_relaxed) == (int)gettid()) return;
  pthread_attr_t attr;
  void *base = NULL;
  size_t size = 0;
  if (pthread_getattr_np(pthread_self(), &attr) != 0) return;
  pthread_attr_getstack(&attr, &base, &size);
  pthread_attr_destroy(&attr);
  atomic_store(&drawing_stack_start, (uintptr_t)base);
  atomic_store(&drawing_stack_end, (uintptr_t)base + size);
  atomic_store(&drawing_thread, (int)gettid());
  // The phone's own OpenGL ES, under MobileGlues; none draws a Vulkan game.
  void *gles = dlopen("libGLESv2.so", RTLD_NOW | RTLD_LOCAL);
  const unsigned char *(*text)(unsigned) =
      gles ? (const unsigned char *(*)(unsigned))dlsym(gles, "glGetString") : NULL;
  const unsigned char *renderer = text ? text(0x1F01) : NULL;
  const unsigned char *version = text ? text(0x1F02) : NULL;
  LOG("phone OpenGL ES: %.120s, %.120s", renderer ? (const char *)renderer : "none",
      version ? (const char *)version : "none");
}

// A return address without the signature newer processors put in its top bits.
static uintptr_t plain_address(uintptr_t signed_address) {
#ifdef __aarch64__
  register uintptr_t x30 __asm__("x30") = signed_address;
  __asm__("hint #7" : "+r"(x30));  // xpaclri, nothing on an older processor
  return x30;
#else
  return signed_address;
#endif
}

// Only plain memory in here: it runs wherever the drawing thread was.
static void look_taken(int signal, siginfo_t *info, void *context) {
  (void)signal;
  (void)info;
  int asked = 1;
  if (!atomic_compare_exchange_strong(&look_state, &asked, 3)) return;
  look_now.count = 0;
#ifdef __aarch64__
  const mcontext_t *at = &((ucontext_t *)context)->uc_mcontext;
  uintptr_t end = atomic_load(&drawing_stack_end);
  uintptr_t low = at->sp, frame = at->regs[29];
  // Taken while another signal's handler ran on a stack of its own: no frames to follow.
  if (low < atomic_load(&drawing_stack_start)) frame = 0;
  look_now.at[look_now.count++] = at->pc;
  // The caller of a function that keeps no frame, such as a copy; else an older address.
  look_now.at[look_now.count++] = plain_address(at->regs[30]);
  // Each frame begins with the caller's frame and the return address. Compiled Java keeps
  // other things in the register: what is no higher place of this stack ends the walk.
  while (look_now.count < LOOK_FRAMES && frame >= low && frame % 8 == 0 && end >= 16 && frame <= end - 16) {
    uintptr_t next = ((const uintptr_t *)frame)[0], back = ((const uintptr_t *)frame)[1];
    if (back == 0) break;
    look_now.at[look_now.count++] = plain_address(back);
    if (next <= frame) break;
    low = frame + 16;
    frame = next;
  }
#else
  (void)context;
#endif
  atomic_store(&look_state, 2);
}

// The start of the exported function a place is in, or of its kilobyte: looks at one loop
// count as one place.
static uintptr_t same_place(uintptr_t at) {
  Dl_info in;
  if (dladdr((void *)at, &in) != 0 && in.dli_saddr != NULL && at - (uintptr_t)in.dli_saddr < 4096) {
    return (uintptr_t)in.dli_saddr;
  }
  return at & ~(uintptr_t)1023;
}

static void print_place(uintptr_t at) {
  Dl_info in;
  if (dladdr((void *)at, &in) == 0 || in.dli_fname == NULL) {
    printf(" java");
    return;
  }
  const char *name = strrchr(in.dli_fname, '/');
  printf(" %.40s+%lx", name ? name + 1 : in.dli_fname, (unsigned long)(at - (uintptr_t)in.dli_fbase));
  if (in.dli_sname != NULL) printf("(%.60s)", in.dli_sname);
}

struct look_kind {
  struct look look;
  int seen;
};

static int more_seen(const void *a, const void *b) {
  return ((const struct look_kind *)b)->seen - ((const struct look_kind *)a)->seen;
}

static void print_looks(struct look_kind *kinds, int count, int looks, int missed) {
  qsort(kinds, (size_t)count, sizeof *kinds, more_seen);
  printf("native looks: %d, %d missed\n", looks, missed);
  for (int i = 0; i < count && i < 24; i++) {
    printf("native look: %d", kinds[i].seen);
    for (int f = 0; f < kinds[i].look.count; f++) print_place(kinds[i].look.at[f]);
    printf("\n");
  }
  fflush(stdout);
}

static void *native_watch(void *arg) {
  (void)arg;
  struct look_kind *kinds = calloc(LOOK_KINDS, sizeof *kinds);
  if (kinds == NULL) return NULL;
  struct sigaction take;
  memset(&take, 0, sizeof take);
  take.sa_sigaction = look_taken;
  take.sa_flags = SA_SIGINFO | SA_ONSTACK | SA_RESTART;
  sigemptyset(&take.sa_mask);
  int count = 0, looks = 0, missed = 0, ready = 0;
  int64_t since = frame_clock();
  for (;;) {
    struct timespec pause = {0, (ready ? 20 : 500) * 1000 * 1000};
    nanosleep(&pause, NULL);
    int thread = atomic_load(&drawing_thread);
    if (thread == 0 || (!ready && access(native_path, F_OK) != 0)) continue;
    if (!ready) {
      // Neither runtime uses SIGPROF.
      if (sigaction(SIGPROF, &take, NULL) != 0) break;
      ready = 1;
      since = frame_clock();
    }
    atomic_store(&look_state, 1);
    if (syscall(SYS_tgkill, getpid(), thread, SIGPROF) != 0) break;
    int64_t asked = frame_clock();
    while (atomic_load(&look_state) != 2 && frame_clock() - asked < 100000000LL) {
      struct timespec moment = {0, 200 * 1000};
      nanosleep(&moment, NULL);
    }
    int waiting = 1;
    if (atomic_compare_exchange_strong(&look_state, &waiting, 0)) {
      missed++;
    } else {
      // Being noted right now: the handler only copies a few words.
      while (atomic_load(&look_state) != 2) {
        struct timespec moment = {0, 200 * 1000};
        nanosleep(&moment, NULL);
      }
      looks++;
      if (look_now.count > 0) look_now.at[0] = same_place(look_now.at[0]);
      int i = 0;
      while (i < count && (kinds[i].look.count != look_now.count ||
                           memcmp(kinds[i].look.at, look_now.at,
                                  sizeof(uintptr_t) * (size_t)look_now.count) != 0)) {
        i++;
      }
      if (i == count && count < LOOK_KINDS) kinds[count++] = (struct look_kind){look_now, 0};
      if (i < count) kinds[i].seen++;
      atomic_store(&look_state, 0);
    }
    if (frame_clock() - since >= 60000000000LL) {
      print_looks(kinds, count, looks, missed);
      count = looks = missed = 0;
      since = frame_clock();
    }
  }
  free(kinds);
  return NULL;
}

static void watch_native(void) {
  size_t length = exit_path ? strlen(exit_path) : 0;
  if (!log_output || length < 5 || asprintf(&native_path, "%.*s.native", (int)(length - 5), exit_path) < 0) return;
  pthread_t watch;
  if (pthread_create(&watch, NULL, native_watch, NULL) == 0) pthread_detach(watch);
}

// ---------------------------------------------------------------------------------------
// The game's background threads out of the drawing thread's way. On a weak phone
// Java's compilers, the collector's concurrent threads and the chunk workers take the big
// cores from the drawing thread for minutes. While the activity allows it they run at a
// lower priority and, while the game is played, on the small cores; the drawing thread and
// the world's own server run at a higher one, and the server on any core (it inherits the
// big ones from the drawing thread that starts it). Loading screens and menus leave the
// background every core: a world opens slower without them. An app may give its own
// threads such priorities.

#define THREADS_LOW 10
#define THREADS_HIGH (-10)
// Fewer small cores than this hold no background work: the chunks would wait.
#define THREADS_SMALL_CORES 4
#define THREADS_LOOK_SECONDS 2
// How many looks in a row without the captured mouse are a menu, not the inventory.
#define THREADS_MENU_LOOKS 5

enum thread_kind { THREAD_OTHER, THREAD_BACKGROUND, THREAD_SERVER };

static enum thread_kind thread_kind(const char *name) {
  // Linux keeps 15 letters of a name.
  static const char *const background[] = {"C1 Compiler", "C2 Compiler", "G1 Conc",
                                           "G1 Main",     "G1 Refine",   "Worker-Main",
                                           "Chunk Render",  // Sodium's chunk builders
                                           NULL};
  for (int i = 0; background[i] != NULL; i++) {
    if (strncmp(name, background[i], strlen(background[i])) == 0) return THREAD_BACKGROUND;
  }
  return strncmp(name, "Server thread", 13) == 0 ? THREAD_SERVER : THREAD_OTHER;
}

// A thread starts with the priority of the one that makes it: what the drawing thread or
// the server started (a mod's workers) would run as high as they do. Android's own threads
// that high (its interface's drawing) and the driver's commands stay.
static int inherited_high(int thread, const char *name) {
  static const char *const stay[] = {"RenderThread", "hwui", "binder", "gl-commands", NULL};
  if (thread == getpid()) return 0;
  for (int i = 0; stay[i] != NULL; i++) {
    if (strncmp(name, stay[i], strlen(stay[i])) == 0) return 0;
  }
  return getpriority(PRIO_PROCESS, (id_t)thread) == THREADS_HIGH;
}

// One look at every thread: new ones come all the time. `on` 0 puts them back.
static void threads_look(int on, const cpu_set_t *all, const cpu_set_t *big, const cpu_set_t *background) {
  int drawing = atomic_load_explicit(&frames_thread, memory_order_relaxed);
  // What Android leaves of the big cores now (one may be switched off): the drawing thread's
  // own choice, as it is read back.
  cpu_set_t kept = *big, held, both;
  if (drawing > 0 && sched_getaffinity(drawing, sizeof held, &held) == 0) {
    CPU_AND(&both, &held, big);
    if (CPU_COUNT(&held) > 0 && CPU_EQUAL(&both, &held)) kept = held;
  }
  DIR *tasks = opendir("/proc/self/task");
  if (tasks == NULL) return;
  for (struct dirent *task; (task = readdir(tasks)) != NULL;) {
    int thread = atoi(task->d_name);
    if (thread <= 0) continue;
    char path[64], name[32];
    snprintf(path, sizeof path, "/proc/self/task/%d/comm", thread);
    int comm = open(path, O_RDONLY | O_CLOEXEC);
    if (comm < 0) continue;
    ssize_t length = read(comm, name, sizeof name - 1);
    close(comm);
    if (length <= 0) continue;
    name[length] = 0;
    // A thread that ended meanwhile, or a call the phone refuses, changes nothing.
    enum thread_kind kind = thread_kind(name);
    if (kind == THREAD_BACKGROUND) {
      setpriority(PRIO_PROCESS, (id_t)thread, on ? THREADS_LOW : 0);
      sched_setaffinity(thread, sizeof *background, background);
    } else if (kind == THREAD_SERVER) {
      setpriority(PRIO_PROCESS, (id_t)thread, on ? THREADS_HIGH : 0);
      sched_setaffinity(thread, sizeof *all, all);
    } else if (thread == drawing) {
      setpriority(PRIO_PROCESS, (id_t)thread, on ? THREADS_HIGH : 0);
    } else {
      if (inherited_high(thread, name)) setpriority(PRIO_PROCESS, (id_t)thread, 0);
      // The big cores are the drawing thread's own choice: what it started (the sound, the
      // network, a mod's workers) has them from it.
      cpu_set_t cores;
      if (CPU_COUNT(&kept) > 0 && sched_getaffinity(thread, sizeof cores, &cores) == 0 && CPU_EQUAL(&cores, &kept)) {
        sched_setaffinity(thread, sizeof *all, all);
      }
    }
  }
  closedir(tasks);
}

static void *threads_watch(void *arg) {
  (void)arg;
  cpu_set_t all, big, small;
  if (every_core(&all) == 0) return NULL;
  small = all;
  CPU_ZERO(&big);
  if (big_cores(&big) > 0) {
    for (int n = 0; n < 64; n++) {
      if (CPU_ISSET(n, &big)) CPU_CLR(n, &small);
    }
  }
  if (CPU_COUNT(&small) < THREADS_SMALL_CORES) small = all;
  int was_on = 0, was_played = 0, menu_looks = THREADS_MENU_LOOKS;
  for (;;) {
    struct timespec pause = {THREADS_LOOK_SECONDS, 0};
    nanosleep(&pause, NULL);
    int on = (atomic_load(&pace_allowed) & GAMEHOST_PACE_THREADS) != 0;
    if (atomic_load(&grabbed)) menu_looks = 0;
    else if (menu_looks < THREADS_MENU_LOOKS) menu_looks++;
    int played = menu_looks < THREADS_MENU_LOOKS;
    if (!on && !was_on) continue;
    threads_look(on, &all, &big, on && played ? &small : &all);
    if (on != was_on || played != was_played) {
      LOG("pace: background threads %s", !on ? "as they are" : played ? "low, small cores" : "low");
    }
    was_on = on;
    was_played = played;
  }
}

static void watch_threads(void) {
  pthread_t watch;
  if (pthread_create(&watch, NULL, threads_watch, NULL) == 0) pthread_detach(watch);
}

typedef jint(JNICALL *create_vm_fn)(JavaVM **, void **, void *);

// HotSpot keeps a fault handler it finds already in place and calls it before its own
// fatal-error report ("signal chaining"). In an app's process that handler is Android's
// crash dumper, which ends the process: the VM never wrote its fatal-error file
// (hs_err_pid*.log, the faulting library, function and the Java frames), on any phone
// (phone lab test jvm-crash, 2026-12-21). So the game's VM finds none. The call goes
// through Android's signal chain (libsigchain interposes sigaction for every library, the
// VM's own calls too), so Android's runtime keeps its own first look at a fault in its
// code; only the handler behind it is cleared. After the report the VM ends through
// vm_abort, and Android still records the end of the process.
static void leave_faults_to_the_vm(void) {
  static const int faults[] = {SIGSEGV, SIGBUS, SIGILL, SIGFPE};
  struct sigaction none;
  memset(&none, 0, sizeof none);
  none.sa_handler = SIG_DFL;
  sigemptyset(&none.sa_mask);
  for (size_t i = 0; i < sizeof faults / sizeof faults[0]; i++) {
    if (sigaction(faults[i], &none, NULL) != 0) LOG_ERROR("fault handler %d stays", faults[i]);
  }
}

// Android answers a system call it does not allow apps with SIGSYS, which ends the
// process: a mod that asks through JNA for something a computer has (C2ME on 26.3 did)
// took the whole game with it. Here such a call fails as on a kernel that lacks it
// (ENOSYS), which programs for Linux expect, so the mod's own error handling decides.
// The call stays refused: nothing Android forbids becomes possible.
static void refuse_the_call(int signal, siginfo_t *info, void *context) {
#ifdef __aarch64__
  if (info->si_code == SYS_SECCOMP) {
    // Into the game's log, once a number: only write() is safe in a signal handler.
    static atomic_ullong said[8];
    unsigned call = (unsigned)info->si_syscall;
    if (call < 512) {
      unsigned long long bit = 1ULL << (call % 64);
      if (!(atomic_fetch_or(&said[call / 64], bit) & bit)) {
        char line[] = "Launcher: Android refused system call 000, the game goes on\n";
        char *digits = strstr(line, "000");
        digits[0] = (char)('0' + call / 100);
        digits[1] = (char)('0' + call / 10 % 10);
        digits[2] = (char)('0' + call % 10);
        int kept = errno;
        ssize_t written = write(STDOUT_FILENO, line, sizeof line - 1);
        (void)written;
        errno = kept;
      }
    }
    // The call's result; the thread goes on after the call.
    ((ucontext_t *)context)->uc_mcontext.regs[0] = (unsigned long long)-ENOSYS;
    return;
  }
#else
  (void)info;
  (void)context;
#endif
  // Sent by someone, not a refused call: it ends the process as it would have.
  struct sigaction none;
  memset(&none, 0, sizeof none);
  none.sa_handler = SIG_DFL;
  sigemptyset(&none.sa_mask);
  sigaction(signal, &none, NULL);
  raise(signal);
}

static void outlive_refused_calls(void) {
  struct sigaction refused;
  memset(&refused, 0, sizeof refused);
  refused.sa_sigaction = refuse_the_call;
  refused.sa_flags = SA_SIGINFO | SA_ONSTACK | SA_RESTART;
  sigemptyset(&refused.sa_mask);
  if (sigaction(SIGSYS, &refused, NULL) != 0) LOG_ERROR("refused calls still end the game");
}

// Whether the processor refuses DC ZVA, the instruction that zeroes a block of memory
// (DZP, bit 4 of DCZID_EL0). The ARM translation of Intel Chromebooks answers so.
static int refuses_block_zeroing(void) {
#if defined(__aarch64__)
  unsigned long long dczid;
  __asm__("mrs %0, DCZID_EL0" : "=r"(dczid));
  return (dczid & 0x10) != 0;
#else
  return 0;
#endif
}

// Java 17 and newer come here without the windows part of AWT, so their AWT must stay
// headless. A mod that wants its own dialogs sets java.awt.headless to false (Distant
// Horizons, before the title screen), and the first picture read through ImageIO then ends
// in an UnsatisfiedLinkError for libawt_xawt.so. AWT reads the property once, so it is asked
// before the game's first class. Java 8 has windows of its own (GameActivity's awtOptions).
static void keep_awt_headless(JNIEnv *env, const struct launch *launch) {
  int headless = 0;
  for (int i = 0; i < launch->option_count; i++)
    if (strcmp(launch->options[i], "-Djava.awt.headless=true") == 0) headless = 1;
  if (!headless) return;
  jclass type = (*env)->FindClass(env, "java/awt/GraphicsEnvironment");
  jmethodID asked = type ? (*env)->GetStaticMethodID(env, type, "isHeadless", "()Z") : NULL;
  if (asked == NULL || !(*env)->CallStaticBooleanMethod(env, type, asked))
    LOG_ERROR("AWT does not stay without windows");
  if (type != NULL) (*env)->DeleteLocalRef(env, type);
  (*env)->ExceptionClear(env);
}

static int run(struct launch *launch) {
  // From Android 11, bionic puts a tag in the top byte of heap pointers and aborts a free()
  // of a pointer whose tag was lost. HotSpot 17 and 21 keep some native addresses in fewer
  // bits (on mali-new, Java 21's VM Thread aborted 2 s in: "Pointer tag ... was
  // truncated"), so the game's VM gets untagged heap pointers from here on, before libjvm
  // loads. Java 8 does the same in its own os::init (android/jre/8/build.sh). Below
  // Android 11 there is no tagging and mallopt answers 0.
  mallopt(M_BIONIC_SET_HEAP_TAGGING_LEVEL, M_HEAP_TAGGING_LEVEL_NONE);
  void *libjvm = dlopen(launch->jvm, RTLD_NOW | RTLD_LOCAL);
  if (libjvm == NULL) {
    LOG_ERROR("the Java runtime does not load: %s", dlerror());
    return 2;
  }
  create_vm_fn create_vm = (create_vm_fn)dlsym(libjvm, "JNI_CreateJavaVM");
  if (create_vm == NULL) {
    LOG_ERROR("the Java runtime has no JNI_CreateJavaVM");
    return 2;
  }

  JavaVMOption *options = calloc((size_t)launch->option_count + 3, sizeof *options);
  if (options == NULL) return 2;
  for (int i = 0; i < launch->option_count; i++) options[i].optionString = launch->options[i];
  options[launch->option_count].optionString = "exit";
  options[launch->option_count].extraInfo = (void *)vm_exit;
  options[launch->option_count + 1].optionString = "abort";
  options[launch->option_count + 1].extraInfo = (void *)vm_abort;
  int option_count = launch->option_count + 2;
  // HotSpot 17, 21 and 25 take a refused DC ZVA for blocks of 0 bytes (`0 <= _zva_length`,
  // vm_version_aarch64.hpp; put right in newer OpenJDK) and end at the start with "Field
  // too big for insn". Told not to use it, they start; Java 8 knows the option too.
  if (refuses_block_zeroing()) options[option_count++].optionString = "-XX:-UseBlockZeroing";

  JavaVMInitArgs init = {
      // JNI 1.8: the newest version all four of the phone's Javas (8, 17, 21, 25) take;
      // Java 8 answers JNI_EVERSION (-3) to JNI 10. Android's jni.h names only up to 1.6.
      .version = 0x00010008,
      .nOptions = option_count,
      .options = options,
      // An option the runtime does not know is an error, not ignored.
      .ignoreUnrecognized = JNI_FALSE,
  };
  JavaVM *vm = NULL;
  JNIEnv *env = NULL;
  leave_faults_to_the_vm();
  outlive_refused_calls();
  jint created = create_vm(&vm, (void **)&env, &init);
  free(options);
  if (created != JNI_OK) {
    LOG_ERROR("the Java runtime does not start (%d)", (int)created);
    return 2;
  }
  watch_stacks(vm);
  watch_native();
  watch_threads();
  register_android_open(env);
  refuse_programs(env);
  keep_awt_headless(env, launch);
  int watched = libraries_watch(env, launch->jvm);
  if (watched > 0) LOG("Android's own builds of mods' libraries: %d", watched);
  if (watched < 0) LOG_ERROR("this Java runtime loads mods' libraries only as they come");

  int code = 1;
  // The main class through the system class loader, as the `java` launcher does.
  jclass loader_class = (*env)->FindClass(env, "java/lang/ClassLoader");
  jmethodID system_loader =
      loader_class ? (*env)->GetStaticMethodID(env, loader_class, "getSystemClassLoader",
                                               "()Ljava/lang/ClassLoader;")
                   : NULL;
  jmethodID load_class =
      loader_class ? (*env)->GetMethodID(env, loader_class, "loadClass",
                                         "(Ljava/lang/String;)Ljava/lang/Class;")
                   : NULL;
  jobject loader =
      system_loader ? (*env)->CallStaticObjectMethod(env, loader_class, system_loader) : NULL;
  jstring name = loader ? (*env)->NewStringUTF(env, launch->main_class) : NULL;
  jclass main_class =
      name && load_class ? (jclass)(*env)->CallObjectMethod(env, loader, load_class, name)
                         : NULL;
  jmethodID main = main_class ? (*env)->GetStaticMethodID(env, main_class, "main",
                                                          "([Ljava/lang/String;)V")
                              : NULL;
  jclass string_class = main ? (*env)->FindClass(env, "java/lang/String") : NULL;
  jobjectArray args =
      string_class ? (*env)->NewObjectArray(env, launch->arg_count, string_class, NULL) : NULL;
  for (int i = 0; args != NULL && i < launch->arg_count; i++) {
    jstring arg = (*env)->NewStringUTF(env, launch->args[i]);
    if (arg == NULL) {
      args = NULL;
      break;
    }
    (*env)->SetObjectArrayElement(env, args, i, arg);
    (*env)->DeleteLocalRef(env, arg);
  }
  if (args != NULL) {
    (*env)->CallStaticVoidMethod(env, main_class, main, args);
    code = (*env)->ExceptionCheck(env) ? 1 : 0;
  } else {
    LOG_ERROR("the main class does not start");
  }
  jthrowable thrown = (*env)->ExceptionOccurred(env);
  if (thrown != NULL) {
    (*env)->ExceptionClear(env);
    int left = 32;
    print_thrown(env, thrown, "Exception in thread \"main\" ", 0, &left);
    (*env)->DeleteLocalRef(env, thrown);
  }
  // Waits for the game's other threads, as the `java` launcher does: the main thread
  // first leaves the VM, so its Thread ends and a thread waiting on it (a pipe's writer
  // checks that its reader is alive: Forge's installer steps) sees it gone.
  (*vm)->DetachCurrentThread(vm);
  (*vm)->DestroyJavaVM(vm);
  return code;
}

static void *main_thread(void *arg) {
  finish(run((struct launch *)arg));
  return NULL;
}

// ---------------------------------------------------------------------------------------
// From GameActivity (to/fenek/launcher/game/GameHost.kt), on ART's side.

// Environment variables the game process may be given; everything else stays as Android
// set it. The JVM's own option variables are removed: the activity's options are the
// whole command line.
static const char *const allowed_env[] = {"MG_DIR_PATH",     "HOME",            "TMPDIR",
                                          "LAUNCHER_GL",     "LIBGL_NOPSA",     "LAUNCHER_HIDDEN",
                                          "LAUNCHER_MESA",   "LAUNCHER_LWJGL2", "LAUNCHER_UPLOADS",
                                          "LAUNCHER_ZINK_TILES", "LAUNCHER_GL_LIBRARY",
                                          "LAUNCHER_GL_THREAD",
                                          LIBRARIES_ENV,
                                          NULL};
// gl4es takes other libraries and a shader archive's folder from these; Mesa and the
// Vulkan loader take drivers, layers and libraries from the rest, which only the window
// stand-in sets, for our own Mesa (src-tauri/src/phone_mesa.rs, REFUSED_ENV).
static const char *const removed_env[] = {"JAVA_TOOL_OPTIONS",
                                          "_JAVA_OPTIONS",
                                          "JDK_JAVA_OPTIONS",
                                          "CLASSPATH",
                                          "JAVA_HOME",
                                          "LD_PRELOAD",
                                          "LD_LIBRARY_PATH",
                                          "MG_ANGLE_DIR",
                                          "LIBGL_GLES",
                                          "LIBGL_EGL",
                                          "LIBGL_PSA_FOLDER",
                                          "ZINK_ICD_PATH",
                                          "VK_ICD_FILENAMES",
                                          "VK_DRIVER_FILES",
                                          "VK_ADD_DRIVER_FILES",
                                          "VK_LAYER_PATH",
                                          "VK_ADD_LAYER_PATH",
                                          "VK_INSTANCE_LAYERS",
                                          "MESA_LOADER_DRIVER_OVERRIDE",
                                          "MESA_ANDROID_ZINK_NO_DRM",
                                          "LIBGL_DRIVERS_PATH",
                                          NULL};

// What the copies of one start took so far, against MAX_TOTAL.
static size_t copied_total;

static char *copy_string(JNIEnv *env, jstring value) {
  if (value == NULL) return NULL;
  jsize length = (*env)->GetStringUTFLength(env, value);
  if (length < 0 || length > MAX_TEXT || copied_total + (size_t)length > MAX_TOTAL) return NULL;
  copied_total += (size_t)length;
  const char *chars = (*env)->GetStringUTFChars(env, value, NULL);
  if (chars == NULL) return NULL;
  char *copy = strndup(chars, (size_t)length);
  (*env)->ReleaseStringUTFChars(env, value, chars);
  // Modified UTF-8 has no NUL byte inside, so a shorter string means a cut.
  if (copy != NULL && strlen(copy) != (size_t)length) {
    free(copy);
    return NULL;
  }
  return copy;
}

// Every element of a String[] copied, or NULL; at most `limit` of them.
static char **copy_strings(JNIEnv *env, jobjectArray values, int limit, int *count) {
  if (values == NULL) return NULL;
  jsize length = (*env)->GetArrayLength(env, values);
  if (length < 0 || length > limit) return NULL;
  char **copy = calloc((size_t)length + 1, sizeof *copy);
  if (copy == NULL) return NULL;
  for (jsize i = 0; i < length; i++) {
    jstring value = (jstring)(*env)->GetObjectArrayElement(env, values, i);
    copy[i] = copy_string(env, value);
    if (value != NULL) (*env)->DeleteLocalRef(env, value);
    if (copy[i] == NULL) {
      for (jsize j = 0; j < i; j++) free(copy[j]);
      free(copy);
      return NULL;
    }
  }
  *count = (int)length;
  return copy;
}

static int set_env(char **pairs, int count) {
  for (int i = 0; removed_env[i] != NULL; i++) unsetenv(removed_env[i]);
  for (int i = 0; i < count; i++) {
    char *equals = strchr(pairs[i], '=');
    if (equals == NULL) return -1;
    *equals = '\0';
    int allowed = 0;
    for (int j = 0; allowed_env[j] != NULL; j++) allowed |= strcmp(pairs[i], allowed_env[j]) == 0;
    int failed = !allowed || setenv(pairs[i], equals + 1, 1) != 0;
    *equals = '=';
    if (failed) return -1;
  }
  return 0;
}

// Starts the game's VM once per process. 0 when its thread runs; otherwise the game did
// not start (and its reason is in the log).
JNIEXPORT jint JNICALL Java_to_fenek_launcher_game_GameHost_start(
    JNIEnv *env, jclass clazz, jstring java_home, jobjectArray environment,
    jobjectArray jvm_options, jstring main_class, jobjectArray game_args, jstring working_dir,
    jstring run_dir, jboolean log_to_system) {
  (void)clazz;
  if (atomic_exchange(&started, true)) {
    LOG_ERROR("the game already runs in this process");
    return 1;
  }
  struct launch *launch = calloc(1, sizeof *launch);
  char *home = copy_string(env, java_home);
  int env_count = 0;
  char **env_pairs = copy_strings(env, environment, 16, &env_count);
  if (launch == NULL || home == NULL || home[0] != '/' || env_pairs == NULL) {
    LOG_ERROR("the game's runtime or environment is not right");
    return 1;
  }
  launch->main_class = copy_string(env, main_class);
  launch->options = copy_strings(env, jvm_options, MAX_OPTIONS, &launch->option_count);
  launch->args = copy_strings(env, game_args, MAX_ARGS, &launch->arg_count);
  if (launch->main_class == NULL || launch->options == NULL || launch->args == NULL ||
      asprintf(&launch->jvm, "%s/lib/server/libjvm.so", home) < 0) {
    LOG_ERROR("the game's command line is not right");
    return 1;
  }
  // Java 8 keeps its VM a folder deeper, under the processor's name.
  if (access(launch->jvm, R_OK) != 0) {
    free(launch->jvm);
    launch->jvm = NULL;
    if (asprintf(&launch->jvm, "%s/lib/aarch64/server/libjvm.so", home) < 0) {
      LOG_ERROR("the game's command line is not right");
      return 1;
    }
  }
  free(home);
  // A game the launcher started: its folder, and its run's files (gamehost.h's
  // neighbour GameActivity.kt checked both are the app's own).
  if (working_dir != NULL) {
    char *work = copy_string(env, working_dir);
    int moved = work != NULL && work[0] == '/' && chdir(work) == 0;
    free(work);
    if (!moved) {
      LOG_ERROR("the game's folder is not right");
      return 1;
    }
  }
  if (run_dir != NULL) {
    char *run = copy_string(env, run_dir);
    int named = run != NULL && run[0] == '/' && asprintf(&output_path, "%s/game.out", run) > 0 &&
                asprintf(&exit_path, "%s/game.exit", run) > 0 &&
                asprintf(&frames_path, "%s/frames.json", run) > 0;
    free(run);
    if (!named) {
      LOG_ERROR("the game's run folder is not right");
      return 1;
    }
  }
  log_output = log_to_system ? 1 : 0;
  if (set_env(env_pairs, env_count) != 0) {
    LOG_ERROR("the game's environment is not right");
    return 1;
  }
  for (int i = 0; i < env_count; i++) free(env_pairs[i]);
  free(env_pairs);
  if (redirect_output() != 0) LOG_ERROR("the game's output stays out of the log");
  if (frames_path != NULL) {
    pthread_t frames;
    if (pthread_create(&frames, NULL, frames_watch, NULL) == 0) pthread_detach(frames);
  }

  pthread_attr_t attr;
  pthread_attr_init(&attr);
  pthread_attr_setstacksize(&attr, MAIN_STACK);
  pthread_attr_setdetachstate(&attr, PTHREAD_CREATE_DETACHED);
  pthread_t thread;
  int failed = pthread_create(&thread, &attr, main_thread, launch);
  pthread_attr_destroy(&attr);
  if (failed != 0) {
    LOG_ERROR("the game's thread does not start");
    return 1;
  }
  pthread_setname_np(thread, "game-main");
  return 0;
}

// The activity's surface, or null when it is gone.
JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_setSurface(JNIEnv *env, jclass clazz,
                                                                  jobject surface) {
  (void)clazz;
  set_window(surface != NULL ? ANativeWindow_fromSurface(env, surface) : NULL);
  if (surface == NULL) wait_window_left();
}

// The player's input, from the activity's thread. Bounded here, whatever the activity sends.
static int32_t bounded(jint value, int32_t low, int32_t high) {
  return value < low ? low : value > high ? high : (int32_t)value;
}

static float finite(jfloat value) {
  return value == value && value > -1e7f && value < 1e7f ? value : 0.0f;
}

JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_key(JNIEnv *env, jclass clazz,
                                                           jint code, jint action, jint mods) {
  (void)env;
  (void)clazz;
  struct gamehost_event event = {.type = GAMEHOST_KEY,
                                 .code = bounded(code, 0, 1023),
                                 .action = bounded(action, 0, 2),
                                 .mods = mods};
  push_event(&event);
}

JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_text(JNIEnv *env, jclass clazz,
                                                            jint codepoint) {
  (void)env;
  (void)clazz;
  if (codepoint < 0x20 || codepoint > 0x10ffff || (codepoint >= 0xd800 && codepoint <= 0xdfff) ||
      codepoint == 0x7f) {
    return;
  }
  struct gamehost_event event = {.type = GAMEHOST_CHAR, .code = codepoint};
  push_event(&event);
}

JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_pointer(JNIEnv *env, jclass clazz,
                                                               jint action, jint source,
                                                               jint button, jfloat x,
                                                               jfloat y) {
  (void)env;
  (void)clazz;
  struct gamehost_event event = {.type = GAMEHOST_POINTER,
                                 .action = bounded(action, 0, 2),
                                 .code = bounded(source, 0, 1),
                                 .button = bounded(button, 0, 7),
                                 .x = finite(x),
                                 .y = finite(y) + (float)atomic_load(&lift_px)};
  push_event(&event);
}

// How far the picture is lifted over the keyboard, from the game screen; bounded to the
// screen's size.
JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_lift(JNIEnv *env, jclass clazz, jint pixels) {
  (void)env;
  (void)clazz;
  atomic_store(&lift_px, bounded(pixels, 0, 100000));
}

// The bottom of the game's text field in the window's pixels, or -1 (gamehost.h).
JNIEXPORT jint JNICALL Java_to_fenek_launcher_game_GameHost_textArea(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  return atomic_load(&text_area_bottom);
}

// The frame's size against the screen's on each side, as the activity set it.
JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_frame(JNIEnv *env, jclass clazz, jfloat x,
                                                             jfloat y) {
  (void)env;
  (void)clazz;
  atomic_store(&frame_x, frame_part(x));
  atomic_store(&frame_y, frame_part(y));
}

// The screen's refresh rate the activity asked for, and which of the frame hint, the big
// cores and the background threads' lower priority it allows now. A rate outside 30 to 240 Hz is 60.
JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_pace(JNIEnv *env, jclass clazz,
                                                            jint hz, jint allowed) {
  (void)env;
  (void)clazz;
  atomic_store(&refresh_hz, hz >= 30 && hz <= 240 ? (int)hz : 60);
  atomic_store(&pace_allowed, (int)allowed & (GAMEHOST_PACE_HINT | GAMEHOST_PACE_CORES | GAMEHOST_PACE_THREADS));
}

JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_scroll(JNIEnv *env, jclass clazz,
                                                              jfloat x, jfloat y) {
  (void)env;
  (void)clazz;
  struct gamehost_event event = {.type = GAMEHOST_SCROLL, .x = finite(x), .y = finite(y)};
  push_event(&event);
}

JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_focus(JNIEnv *env, jclass clazz,
                                                             jboolean focused) {
  (void)env;
  (void)clazz;
  struct gamehost_event event = {.type = GAMEHOST_FOCUS, .action = focused ? 1 : 0};
  push_event(&event);
}

JNIEXPORT jboolean JNICALL Java_to_fenek_launcher_game_GameHost_grabbed(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  return atomic_load(&grabbed) ? JNI_TRUE : JNI_FALSE;
}

JNIEXPORT jint JNICALL Java_to_fenek_launcher_game_GameHost_cursorShape(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  return atomic_load(&cursor_shape);
}

// The gamepad from the activity: whether one is connected, its buttons and its axes,
// bounded here whatever the activity sends.
JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_gamepad(JNIEnv *env, jclass clazz,
                                                               jboolean connected,
                                                               jint buttons, jfloatArray axes) {
  (void)clazz;
  struct gamehost_gamepad next = {.connected = connected ? 1 : 0,
                                  .buttons = (uint32_t)buttons & ((1u << GAMEHOST_GAMEPAD_BUTTONS) - 1)};
  for (int i = 0; i < GAMEHOST_GAMEPAD_AXES; i++) next.axes[i] = i >= 4 ? -1.0f : 0.0f;
  if (axes != NULL && next.connected) {
    jsize length = (*env)->GetArrayLength(env, axes);
    jfloat values[GAMEHOST_GAMEPAD_AXES];
    jsize taken = length < GAMEHOST_GAMEPAD_AXES ? length : GAMEHOST_GAMEPAD_AXES;
    (*env)->GetFloatArrayRegion(env, axes, 0, taken, values);
    for (jsize i = 0; i < taken; i++) {
      float value = values[i];
      next.axes[i] = value == value ? (value < -1.0f ? -1.0f : value > 1.0f ? 1.0f : value) : 0.0f;
    }
  }
  if (!next.connected) next.buttons = 0;
  pthread_mutex_lock(&gamepad_lock);
  gamepad_now = next;
  pthread_mutex_unlock(&gamepad_lock);
}

// Whether the game asked for the gamepad in the last three seconds: a controller mod
// reads it itself, so the game screen's own gamepad controls step aside.
JNIEXPORT jboolean JNICALL Java_to_fenek_launcher_game_GameHost_gamepadRead(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  long long asked = atomic_load(&gamepad_asked);
  return asked != 0 && seconds_now() - asked <= 3 ? JNI_TRUE : JNI_FALSE;
}

// The last half minute of frames for the FPS counter, oldest first: per slice of a
// quarter second its frames, then its longest frame in 0.1 ms, into `out` (two ints a
// slice, as many slices as fit, the newest of them being the slice now running). The
// slices it filled; 0 for no room.
JNIEXPORT jint JNICALL Java_to_fenek_launcher_game_GameHost_frames(JNIEnv *env, jclass clazz,
                                                              jintArray out) {
  (void)clazz;
  if (out == NULL) return 0;
  jsize room = (*env)->GetArrayLength(env, out) / 2;
  if (room <= 0) return 0;
  if (room > FRAME_SLICES) room = FRAME_SLICES;
  jint values[FRAME_SLICES * 2];
  int64_t newest = frame_clock() / FRAME_SLICE_NANOS;
  for (jsize k = 0; k < room; k++) {
    int64_t number = newest - (room - 1 - k);
    int i = (int)(number % FRAME_SLICES);
    uint32_t frames = 0, longest = 0;
    if (number >= 0 && atomic_load_explicit(&slice_number[i], memory_order_acquire) == number) {
      frames = atomic_load_explicit(&slice_frames[i], memory_order_relaxed);
      longest = atomic_load_explicit(&slice_longest[i], memory_order_relaxed);
    }
    values[2 * k] = frames > INT32_MAX ? INT32_MAX : (jint)frames;
    values[2 * k + 1] = longest > INT32_MAX ? INT32_MAX : (jint)longest;
  }
  (*env)->SetIntArrayRegion(env, out, 0, room * 2, values);
  return room;
}

// The whole run's frames for the "stopped on the start screen" note, into `out` (six
// ints): frames begun, frames that reached the screen, times nothing was shown (no
// window, or the screen refused), for how many milliseconds a frame has been on its way
// (0: none is), whether the game has a window now, and how many windows it has had. The
// ints it filled; 0 for no room.
JNIEXPORT jint JNICALL Java_to_fenek_launcher_game_GameHost_swaps(JNIEnv *env, jclass clazz,
                                                             jintArray out) {
  (void)clazz;
  if (out == NULL || (*env)->GetArrayLength(env, out) < 6) return 0;
  int64_t open = atomic_load_explicit(&swap_open_since, memory_order_relaxed);
  int64_t waited = open > 0 ? (frame_clock() - open) / 1000000 : 0;
  pthread_mutex_lock(&state_lock);
  int there = window != NULL;
  pthread_mutex_unlock(&state_lock);
  uint32_t counts[3] = {
      atomic_load_explicit(&swaps_begun, memory_order_relaxed),
      atomic_load_explicit(&swaps_shown, memory_order_relaxed),
      atomic_load_explicit(&swaps_unshown, memory_order_relaxed),
  };
  jint values[6];
  for (int i = 0; i < 3; i++) values[i] = counts[i] > INT32_MAX ? INT32_MAX : (jint)counts[i];
  values[3] = waited < 0 ? 0 : waited > INT32_MAX ? INT32_MAX : (jint)waited;
  values[4] = there;
  uint32_t generation = gamehost_window_generation();
  values[5] = generation > INT32_MAX ? INT32_MAX : (jint)generation;
  (*env)->SetIntArrayRegion(env, out, 0, 6, values);
  return 6;
}

// The Java stacks of the threads that draw and start the game, onto the game's output
// (stacks_watch above). Waits for them for at most three seconds, then a moment more for
// the output to reach its file; false when none came (the VM has not started, or holds
// every thread).
JNIEXPORT jboolean JNICALL Java_to_fenek_launcher_game_GameHost_stacks(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  int before = atomic_load(&stacks_printed);
  atomic_store(&stacks_asked, 1);
  struct timespec pause = {0, 100 * 1000 * 1000};
  for (int i = 0; i < 30; i++) {
    nanosleep(&pause, NULL);
    if (atomic_load(&stacks_printed) != before) {
      struct timespec written = {0, 300 * 1000 * 1000};
      nanosleep(&written, NULL);
      return JNI_TRUE;
    }
  }
  return JNI_FALSE;
}

// The player pastes: the system's clipboard as UTF-8, before the Ctrl+V that asks for it.
JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_paste(JNIEnv *env, jclass clazz,
                                                             jbyteArray text) {
  (void)clazz;
  if (text == NULL) return;
  jsize length = (*env)->GetArrayLength(env, text);
  if (length < 0) return;
  // Read one byte past the limit when truncated so clip_text can see a split UTF-8 character.
  size_t taken = (size_t)length <= GAMEHOST_CLIPBOARD_MAX ? (size_t)length
                                                          : GAMEHOST_CLIPBOARD_MAX + 1;
  char *bytes = malloc(taken + 1);
  if (bytes == NULL) return;
  (*env)->GetByteArrayRegion(env, text, 0, (jsize)taken, (jbyte *)bytes);
  bytes[taken] = '\0';
  // Up to the first NUL, cut at a whole character.
  char *copy = clip_text(bytes, strlen(bytes));
  free(bytes);
  if (copy == NULL) return;
  pthread_mutex_lock(&clipboard_lock);
  free(pasted);
  pasted = copy;
  pasted_count++;
  pthread_mutex_unlock(&clipboard_lock);
}

// How many times the game copied: the activity takes the text when this changes.
JNIEXPORT jint JNICALL Java_to_fenek_launcher_game_GameHost_copies(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  pthread_mutex_lock(&clipboard_lock);
  uint32_t count = copied_count;
  pthread_mutex_unlock(&clipboard_lock);
  return (jint)count;
}

// What the game copied last, as UTF-8, or null.
JNIEXPORT jbyteArray JNICALL Java_to_fenek_launcher_game_GameHost_copied(JNIEnv *env, jclass clazz) {
  (void)clazz;
  pthread_mutex_lock(&clipboard_lock);
  char *copy = copied != NULL ? clip_text(copied, strlen(copied)) : NULL;
  pthread_mutex_unlock(&clipboard_lock);
  if (copy == NULL) return NULL;
  jsize length = (jsize)strlen(copy);
  jbyteArray bytes = (*env)->NewByteArray(env, length);
  if (bytes != NULL) (*env)->SetByteArrayRegion(env, bytes, 0, length, (const jbyte *)copy);
  free(copy);
  return bytes;
}

// The oldest link or folder the game asked to open, or null;
// the game screen asks on each frame.
JNIEXPORT jstring JNICALL Java_to_fenek_launcher_game_GameHost_takeLink(JNIEnv *env, jclass clazz) {
  (void)clazz;
  jchar *text = NULL;
  jsize length = 0;
  pthread_mutex_lock(&link_lock);
  if (link_count > 0) {
    text = links[0];
    length = link_lengths[0];
    link_count--;
    memmove(links, links + 1, (size_t)link_count * sizeof(links[0]));
    memmove(link_lengths, link_lengths + 1, (size_t)link_count * sizeof(link_lengths[0]));
  }
  pthread_mutex_unlock(&link_lock);
  if (text == NULL) return NULL;
  jstring answer = (*env)->NewString(env, text, length);
  free(text);
  return answer;
}

JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_close(JNIEnv *env, jclass clazz) {
  (void)env;
  (void)clazz;
  struct gamehost_event event = {.type = GAMEHOST_CLOSE};
  push_event(&event);
}

// The game's sound while its screen is off (the player went to the launcher or home): the
// engine's OpenAL Soft pauses the device the game made current (ALC_SOFT_pause_device)
// and resumes it when the screen comes back. Nothing before the game opens its sound.
typedef void *(*alc_get_current_context_fn)(void);
typedef void *(*alc_get_contexts_device_fn)(void *context);
typedef void *(*alc_get_proc_address_fn)(void *device, const char *name);
typedef void (*alc_device_fn)(void *device);

static pthread_mutex_t sound_lock = PTHREAD_MUTEX_INITIALIZER;
static void *paused_device;

static void *current_sound_device(void *openal) {
  alc_get_current_context_fn current =
      (alc_get_current_context_fn)dlsym(openal, "alcGetCurrentContext");
  alc_get_contexts_device_fn device_of =
      (alc_get_contexts_device_fn)dlsym(openal, "alcGetContextsDevice");
  if (current == NULL || device_of == NULL) return NULL;
  void *context = current();
  return context != NULL ? device_of(context) : NULL;
}

JNIEXPORT void JNICALL Java_to_fenek_launcher_game_GameHost_sound(JNIEnv *env, jclass clazz,
                                                             jstring library, jboolean on) {
  (void)clazz;
  if (library == NULL) return;
  const char *path = (*env)->GetStringUTFChars(env, library, NULL);
  if (path == NULL) return;
  // Only the library the game already loaded: never loads it here.
  void *openal = dlopen(path, RTLD_NOW | RTLD_NOLOAD);
  (*env)->ReleaseStringUTFChars(env, library, path);
  if (openal == NULL) return;
  alc_get_proc_address_fn proc = (alc_get_proc_address_fn)dlsym(openal, "alcGetProcAddress");
  pthread_mutex_lock(&sound_lock);
  void *device = current_sound_device(openal);
  if (proc != NULL && device != NULL) {
    if (!on && paused_device == NULL) {
      alc_device_fn pause = (alc_device_fn)proc(device, "alcDevicePauseSOFT");
      if (pause != NULL) {
        pause(device);
        paused_device = device;
      }
    } else if (on && paused_device == device) {
      // The same device the game still uses: one it closed meanwhile is never touched.
      alc_device_fn resume = (alc_device_fn)proc(device, "alcDeviceResumeSOFT");
      if (resume != NULL) resume(device);
      paused_device = NULL;
    }
  }
  if (on) paused_device = NULL;
  pthread_mutex_unlock(&sound_lock);
  dlclose(openal);
}
