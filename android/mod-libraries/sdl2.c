/*
 * SDL 2's gamepads (SDL_gamecontroller.h, SDL_joystick.h) for a mod that reads them through
 * its own SDL2, such as Controllable. SDL's own Android part needs its Java activity, and the
 * phone's gamepad already comes to the game host: this one gives
 * the host's gamepad as SDL's first one, with a standard layout, so there are no mappings
 * to keep. The other functions of the headers the mod's Java part binds are there for it to
 * start, and answer that they can do nothing.
 */
#include <dlfcn.h>
#include <pthread.h>
#include <stdatomic.h>
#include <stdint.h>
#include <stdlib.h>
#include <string.h>

#define SHOWN __attribute__((visibility("default")))

// As android/game/host/gamehost.h has it (GLFW's order of buttons and axes).
#define HOST_BUTTONS 15
#define HOST_AXES 6
struct gamehost_gamepad {
  int32_t connected;
  uint32_t buttons;
  float axes[HOST_AXES];
};

// SDL's order of buttons, each by its bit at the host. The host has no buttons past these.
static const int button_bit[HOST_BUTTONS] = {
    0, 1, 2, 3,     // A, B, X, Y
    6, 8, 7,        // back, guide, start
    9, 10, 4, 5,    // left and right stick, left and right shoulder
    11, 13, 14, 12, // d-pad up, down, left, right
};

// A mod may update the pad on one thread and read it on another: whoever changes what
// follows, or reads `now`, holds the lock.
static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static struct gamehost_gamepad now;
static atomic_int connected;
static _Atomic int32_t instance = -1; // SDL gives each connection a number of its own
static atomic_int opened;             // its address is the pad and the joystick the mod holds

static void set_opened(int to) {
  pthread_mutex_lock(&lock);
  opened = to && connected;
  pthread_mutex_unlock(&lock);
}

static struct gamehost_gamepad state(void) {
  pthread_mutex_lock(&lock);
  struct gamehost_gamepad of = now;
  pthread_mutex_unlock(&lock);
  return of;
}

static void update(void) {
  static int (*read_pad)(struct gamehost_gamepad *, int);
  static int looked;
  pthread_mutex_lock(&lock);
  if (!looked) {
    looked = 1;
    void *host = dlopen("libgamehost.so", RTLD_NOW | RTLD_NOLOAD);
    read_pad = (int (*)(struct gamehost_gamepad *, int))dlsym(
        host != NULL ? host : RTLD_DEFAULT, "gamehost_gamepad");
  }
  struct gamehost_gamepad next;
  memset(&next, 0, sizeof next);
  // "By the game" only once the mod opened the pad: the screen's own controls then step aside.
  int there = read_pad != NULL && read_pad(&next, opened) != 0;
  if (there && !connected) instance++;
  if (!there) opened = 0;
  connected = there;
  now = next;
  pthread_mutex_unlock(&lock);
}

static int usable(const void *pad) { return pad == &opened && opened && connected; }

#define PADS 0x2200u // SDL_INIT_JOYSTICK and SDL_INIT_GAMECONTROLLER
static _Atomic uint32_t started; // SDL_INIT_...
SHOWN int SDL_InitSubSystem(uint32_t what) { started |= what; update(); return 0; }
SHOWN int SDL_Init(uint32_t what) { return SDL_InitSubSystem(what); }
SHOWN uint32_t SDL_WasInit(uint32_t what) { return what ? started & what : started; }
SHOWN void SDL_QuitSubSystem(uint32_t what) {
  started &= ~what;
  if (what & PADS) set_opened(0);
}
SHOWN void SDL_Quit(void) { SDL_QuitSubSystem(started); }

SHOWN void SDL_GameControllerUpdate(void) { update(); }
SHOWN void SDL_JoystickUpdate(void) { update(); }
SHOWN int SDL_NumJoysticks(void) { update(); return connected; }
SHOWN int SDL_IsGameController(int index) { return index == 0 && connected; }
SHOWN int32_t SDL_JoystickGetDeviceInstanceID(int index) {
  return index == 0 && connected ? instance : -1;
}
SHOWN const char *SDL_GameControllerNameForIndex(int index) {
  return index == 0 && connected ? "Gamepad" : NULL;
}
SHOWN const char *SDL_JoystickNameForIndex(int index) {
  return SDL_GameControllerNameForIndex(index);
}

SHOWN void *SDL_GameControllerOpen(int index) {
  if (index != 0 || !connected) return NULL;
  set_opened(1);
  return opened ? &opened : NULL;
}
SHOWN void *SDL_JoystickOpen(int index) { return SDL_GameControllerOpen(index); }
SHOWN void SDL_GameControllerClose(void *pad) { if (pad == &opened) set_opened(0); }
SHOWN void SDL_JoystickClose(void *pad) { if (pad == &opened) set_opened(0); }
SHOWN void *SDL_GameControllerGetJoystick(void *pad) { return usable(pad) ? pad : NULL; }
SHOWN int SDL_GameControllerGetAttached(void *pad) { return usable(pad); }
SHOWN int SDL_JoystickGetAttached(void *pad) { return usable(pad); }
SHOWN int32_t SDL_JoystickInstanceID(void *pad) { return usable(pad) ? instance : -1; }
SHOWN const char *SDL_GameControllerName(void *pad) { return usable(pad) ? "Gamepad" : NULL; }
SHOWN const char *SDL_JoystickName(void *pad) { return SDL_GameControllerName(pad); }
SHOWN int SDL_JoystickNumAxes(void *pad) { return usable(pad) ? HOST_AXES : -1; }
SHOWN int SDL_JoystickNumButtons(void *pad) { return usable(pad) ? HOST_BUTTONS : -1; }

// Sticks are -32768 to 32767, triggers 0 to 32767. The host's triggers rest at -1.
SHOWN int16_t SDL_GameControllerGetAxis(void *pad, int axis) {
  if (!usable(pad) || axis < 0 || axis >= HOST_AXES) return 0;
  float at = state().axes[axis];
  if (axis >= 4) at = (at + 1) / 2;
  float least = axis >= 4 ? 0 : -1;
  if (!(at > least)) at = least;
  if (at > 1) at = 1;
  return (int16_t)(at * 32767);
}
SHOWN int16_t SDL_JoystickGetAxis(void *pad, int axis) {
  return SDL_GameControllerGetAxis(pad, axis);
}
SHOWN uint8_t SDL_GameControllerGetButton(void *pad, int button) {
  if (!usable(pad) || button < 0 || button >= HOST_BUTTONS) return 0;
  return state().buttons >> button_bit[button] & 1;
}
SHOWN uint8_t SDL_JoystickGetButton(void *pad, int button) {
  return SDL_GameControllerGetButton(pad, button);
}
SHOWN int SDL_GameControllerHasAxis(void *pad, int axis) {
  return usable(pad) && axis >= 0 && axis < HOST_AXES;
}
SHOWN int SDL_GameControllerHasButton(void *pad, int button) {
  return usable(pad) && button >= 0 && button < HOST_BUTTONS;
}

// SDL_RWops, of no functions. The mappings a mod brings are read by nobody and its memory
// is not kept, but the mod's Java part reads and writes the whole struct.
static struct rwops {
  void *size, *seek, *read, *write, *close;
  uint32_t type; // SDL_RWOPS_UNKNOWN
  void *hidden[8]; // SDL's own union takes 5 at the most
} mappings;
SHOWN void *SDL_RWFromConstMem(const void *from, int size) {
  if (from == NULL || size <= 0) return NULL;
  memset(&mappings, 0, sizeof mappings);
  return &mappings;
}
SHOWN void *SDL_RWFromMem(void *from, int size) { return SDL_RWFromConstMem(from, size); }

struct guid { uint8_t data[16]; };
SHOWN struct guid SDL_JoystickGetGUID(void *pad) { return (struct guid){{0}}; }
SHOWN struct guid SDL_JoystickGetDeviceGUID(int index) { return (struct guid){{0}}; }
SHOWN struct guid SDL_JoystickGetGUIDFromString(const char *text) { return (struct guid){{0}}; }
SHOWN void SDL_GetJoystickGUIDInfo(struct guid of, uint16_t *vendor, uint16_t *product,
                                   uint16_t *version, uint16_t *crc) {
  uint16_t *each[] = {vendor, product, version, crc};
  for (int i = 0; i < 4; i++) if (each[i] != NULL) *each[i] = 0;
}

// SDL_GameControllerButtonBind, of no button.
struct bind { int32_t type, value[2]; };
SHOWN struct bind SDL_GameControllerGetBindForAxis(void *pad, int axis) { return (struct bind){0}; }
SHOWN struct bind SDL_GameControllerGetBindForButton(void *pad, int button) { return (struct bind){0}; }

// SDL_stdinc.h: the C library's own.
SHOWN void *SDL_malloc(size_t size) { return malloc(size ? size : 1); }
SHOWN void *SDL_calloc(size_t count, size_t size) { return calloc(count && size ? count : 1, count && size ? size : 1); }
SHOWN void *SDL_realloc(void *from, size_t size) { return realloc(from, size ? size : 1); }
SHOWN void SDL_free(void *from) { free(from); }
SHOWN char *SDL_getenv(const char *name) { return name != NULL ? getenv(name) : NULL; }
SHOWN int SDL_setenv(const char *name, const char *value, int over) {
  return name != NULL && value != NULL ? setenv(name, value, over) : -1;
}
SHOWN size_t SDL_utf8strlen(const char *text) {
  size_t count = 0;
  for (; text != NULL && *text; text++) count += (*text & 0xc0) != 0x80;
  return count;
}
SHOWN void SDL_GetMemoryFunctions(void **take, void **clear, void **change, void **give) {
  if (take != NULL) *take = SDL_malloc;
  if (clear != NULL) *clear = SDL_calloc;
  if (change != NULL) *change = SDL_realloc;
  if (give != NULL) *give = SDL_free;
}
SHOWN void SDL_GetOriginalMemoryFunctions(void **take, void **clear, void **change, void **give) {
  SDL_GetMemoryFunctions(take, clear, change, give);
}

SHOWN float SDL_GameControllerGetSensorDataRate(void *pad, int type) { return 0; }

// What a phone's gamepad does not tell or do: no name, no number, nothing done.
#define NOTHING(name) SHOWN int64_t name(void) { return 0; }
#define FAILS(name) SHOWN int64_t name(void) { return -1; }
NOTHING(SDL_AddHintCallback)
NOTHING(SDL_AllocRW)
NOTHING(SDL_ClearHints)
NOTHING(SDL_DelHintCallback)
NOTHING(SDL_FreeRW)
NOTHING(SDL_GameControllerAddMapping)
NOTHING(SDL_GameControllerAddMappingsFromRW)
NOTHING(SDL_GameControllerEventState)
NOTHING(SDL_GameControllerFromInstanceID)
NOTHING(SDL_GameControllerFromPlayerIndex)
NOTHING(SDL_GameControllerGetAppleSFSymbolsNameForAxis)
NOTHING(SDL_GameControllerGetAppleSFSymbolsNameForButton)
NOTHING(SDL_GameControllerGetFirmwareVersion)
NOTHING(SDL_GameControllerGetNumTouchpadFingers)
NOTHING(SDL_GameControllerGetNumTouchpads)
NOTHING(SDL_GameControllerGetProduct)
NOTHING(SDL_GameControllerGetProductVersion)
NOTHING(SDL_GameControllerGetSerial)
NOTHING(SDL_GameControllerGetSteamHandle)
NOTHING(SDL_GameControllerGetStringForAxis)
NOTHING(SDL_GameControllerGetStringForButton)
NOTHING(SDL_GameControllerGetType)
NOTHING(SDL_GameControllerGetVendor)
NOTHING(SDL_GameControllerHasLED)
NOTHING(SDL_GameControllerHasRumble)
NOTHING(SDL_GameControllerHasRumbleTriggers)
NOTHING(SDL_GameControllerHasSensor)
NOTHING(SDL_GameControllerIsSensorEnabled)
NOTHING(SDL_GameControllerNumMappings)
NOTHING(SDL_GameControllerPath)
NOTHING(SDL_GameControllerPathForIndex)
NOTHING(SDL_GameControllerSetPlayerIndex)
NOTHING(SDL_GameControllerTypeForIndex)
NOTHING(SDL_GetHint)
NOTHING(SDL_GetHintBoolean)
NOTHING(SDL_JoystickEventState)
NOTHING(SDL_JoystickFromInstanceID)
NOTHING(SDL_JoystickFromPlayerIndex)
NOTHING(SDL_JoystickGetAxisInitialState)
NOTHING(SDL_JoystickGetDeviceProduct)
NOTHING(SDL_JoystickGetDeviceProductVersion)
NOTHING(SDL_JoystickGetDeviceType)
NOTHING(SDL_JoystickGetDeviceVendor)
NOTHING(SDL_JoystickGetFirmwareVersion)
NOTHING(SDL_JoystickGetHat)
NOTHING(SDL_JoystickGetProduct)
NOTHING(SDL_JoystickGetProductVersion)
NOTHING(SDL_JoystickGetSerial)
NOTHING(SDL_JoystickGetType)
NOTHING(SDL_JoystickGetVendor)
NOTHING(SDL_JoystickHasLED)
NOTHING(SDL_JoystickHasRumble)
NOTHING(SDL_JoystickHasRumbleTriggers)
NOTHING(SDL_JoystickIsVirtual)
NOTHING(SDL_JoystickNumBalls)
NOTHING(SDL_JoystickNumHats)
NOTHING(SDL_JoystickPath)
NOTHING(SDL_JoystickPathForIndex)
NOTHING(SDL_JoystickSetPlayerIndex)
NOTHING(SDL_LoadFile)
NOTHING(SDL_LoadFile_RW)
NOTHING(SDL_LockJoysticks)
NOTHING(SDL_RWFromFP)
NOTHING(SDL_RWFromFile)
NOTHING(SDL_RWclose)
NOTHING(SDL_RWread)
NOTHING(SDL_RWwrite)
NOTHING(SDL_ReadBE16)
NOTHING(SDL_ReadBE32)
NOTHING(SDL_ReadBE64)
NOTHING(SDL_ReadLE16)
NOTHING(SDL_ReadLE32)
NOTHING(SDL_ReadLE64)
NOTHING(SDL_ReadU8)
NOTHING(SDL_ResetHint)
NOTHING(SDL_ResetHints)
NOTHING(SDL_SetHint)
NOTHING(SDL_SetHintWithPriority)
NOTHING(SDL_UnlockJoysticks)
NOTHING(SDL_WriteBE16)
NOTHING(SDL_WriteBE32)
NOTHING(SDL_WriteBE64)
NOTHING(SDL_WriteLE16)
NOTHING(SDL_WriteLE32)
NOTHING(SDL_WriteLE64)
NOTHING(SDL_WriteU8)
NOTHING(SDL_LockSensors)
NOTHING(SDL_NumSensors)
NOTHING(SDL_SensorClose)
NOTHING(SDL_SensorFromInstanceID)
NOTHING(SDL_SensorGetDeviceName)
NOTHING(SDL_SensorGetName)
NOTHING(SDL_SensorOpen)
NOTHING(SDL_SensorUpdate)
NOTHING(SDL_UnlockSensors)
FAILS(SDL_GameControllerGetAxisFromString)
FAILS(SDL_GameControllerGetButtonFromString)
FAILS(SDL_GameControllerGetPlayerIndex)
FAILS(SDL_GameControllerGetSensorData)
FAILS(SDL_GameControllerGetSensorDataWithTimestamp)
FAILS(SDL_GameControllerGetTouchpadFinger)
FAILS(SDL_GameControllerRumble)
FAILS(SDL_GameControllerRumbleTriggers)
FAILS(SDL_GameControllerSendEffect)
FAILS(SDL_GameControllerSetLED)
FAILS(SDL_GameControllerSetSensorEnabled)
FAILS(SDL_JoystickAttachVirtual)
FAILS(SDL_JoystickAttachVirtualEx)
FAILS(SDL_JoystickCurrentPowerLevel)
FAILS(SDL_JoystickDetachVirtual)
FAILS(SDL_JoystickGetBall)
FAILS(SDL_JoystickGetDevicePlayerIndex)
FAILS(SDL_JoystickGetPlayerIndex)
FAILS(SDL_JoystickRumble)
FAILS(SDL_JoystickRumbleTriggers)
FAILS(SDL_JoystickSendEffect)
FAILS(SDL_JoystickSetLED)
FAILS(SDL_JoystickSetVirtualAxis)
FAILS(SDL_JoystickSetVirtualButton)
FAILS(SDL_JoystickSetVirtualHat)
FAILS(SDL_RWseek)
FAILS(SDL_RWsize)
FAILS(SDL_RWtell)
FAILS(SDL_GetNumAllocations)
FAILS(SDL_SensorGetData)
FAILS(SDL_SensorGetDataWithTimestamp)
FAILS(SDL_SensorGetDeviceInstanceID)
FAILS(SDL_SensorGetDeviceNonPortableType)
FAILS(SDL_SensorGetDeviceType)
FAILS(SDL_SensorGetInstanceID)
FAILS(SDL_SensorGetNonPortableType)
FAILS(SDL_SensorGetType)
FAILS(SDL_SetMemoryFunctions)
