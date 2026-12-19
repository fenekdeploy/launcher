// What the game host (gamehost.c) gives the game's native side: the window and the
// activity's input, as plain C (stage 3c). The GLFW stand-in
// (android/game/glfw) links against it.
#ifndef GAMEHOST_H
#define GAMEHOST_H

#include <android/native_window.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

// The activity's window, acquired for the caller; NULL after `wait_seconds` without one.
ANativeWindow *gamehost_window_wait(int wait_seconds);
// gamehost_window_wait(10), for LWJGL's JNI.invokeP.
ANativeWindow *gamehost_window(void);
void gamehost_window_release(ANativeWindow *window);
// Goes up by one each time the activity's surface comes, goes or changes size.
uint32_t gamehost_window_generation(void);

enum gamehost_event_type {
  GAMEHOST_KEY = 1,      // code: Android key code, action: 0 down, 1 up, 2 repeat; mods
  GAMEHOST_CHAR = 2,     // code: a Unicode code point
  GAMEHOST_POINTER = 3,  // action: 0 down, 1 up, 2 move; code: 0 touch, 1 mouse; x, y; button
  GAMEHOST_SCROLL = 4,   // x, y: wheel steps
  GAMEHOST_FOCUS = 5,    // action: 1 focused, 0 not
  GAMEHOST_CLOSE = 6,    // the player left the game screen for good
  GAMEHOST_RELEASE_ALL = 7,  // input was dropped: let go of every key and button held
};

struct gamehost_event {
  int32_t type;
  int32_t action;
  int32_t code;
  int32_t mods;    // Android's meta state
  int32_t button;  // GLFW's mouse button: 0 left, 1 right, 2 middle
  float x, y;
};

// The next event, oldest first: 1 when one was taken, 0 when there is none. Leaving and
// focus are kept apart from the queue, so a full queue never loses them; after input was
// dropped, a GAMEHOST_RELEASE_ALL comes first.
int gamehost_poll_event(struct gamehost_event *event);
// Waits up to `seconds` (negative: without end) for an event or a window change.
void gamehost_wait_event(double seconds);
// Wakes gamehost_wait_event from another thread.
void gamehost_wake(void);
// Waits until the activity has a window again or the player left the game for good
// (then, and ever after, at once): 1 when there is a window.
int gamehost_wait_shown(void);
// Whether the game holds the cursor (looking around, no pointer on screen): the window
// stand-ins say so, and the game screen's touch controls show the play buttons only then.
void gamehost_set_grabbed(int grabbed);
// The shape the game asked its cursor to take, one of GAMEHOST_CURSOR_*: the touch
// controls draw their arrow in it while the player moves one in the menus. A shape the host
// does not know, a game's own picture and no cursor at all are the arrow.
#define GAMEHOST_CURSOR_ARROW 0
#define GAMEHOST_CURSOR_IBEAM 1
#define GAMEHOST_CURSOR_CROSSHAIR 2
#define GAMEHOST_CURSOR_HAND 3
#define GAMEHOST_CURSOR_RESIZE_EW 4
#define GAMEHOST_CURSOR_RESIZE_NS 5
#define GAMEHOST_CURSOR_RESIZE_ALL 6
#define GAMEHOST_CURSOR_NOT_ALLOWED 7
#define GAMEHOST_CURSOR_SHAPES 8
void gamehost_set_cursor_shape(int shape);
// How the screen's coordinates of the player's pointer turn into the window's:
// the game draws a frame smaller than the screen and Android stretches it, so a place on
// the screen is this much of itself in the frame, 0.25 to 1 on each side (1 at the whole
// screen). A stand-in multiplies a pointer's place by it, never how far a finger or a
// captured mouse moved while the game holds the cursor: looking around keeps its speed.
void gamehost_frame_scale(float *x, float *y);
// Where the game's text field ends: the bottom of the area an SDL game
// gave with SDL_SetTextInputArea, in the window's pixels, or -1 when it gave none. The
// game screen keeps that line above the phone's keyboard; without one it lifts the
// picture by the whole keyboard, as a chat field sits at the bottom.
void gamehost_set_text_area(int bottom);
// A frame went to the screen (`shown` 1), or the game is away and draws nothing (0): the
// host counts how long frames took, as the computer's frame counter does, for the
// installation's "How the game ran" (stage 4). A stand-in calls it after each
// eglSwapBuffers; the time away is not a slow frame.
void gamehost_frame_shown(int shown);
// A frame is about to go to the screen: a stand-in calls it on the drawing thread
// right before eglSwapBuffers (or a present). The time from the last frame shown until
// now is the frame's own work, without the wait for the screen, which the host reports to
// Android's performance hints.
void gamehost_frame_swapping(void);
// The screen's refresh rate the game screen asked Android for, in whole hertz:
// 60 until it says, and again 60 while the phone is hot or saves its battery. A stand-in
// gives it as the monitor's or display's mode.
int gamehost_refresh_rate(void);

// The player's gamepad, as GLFW names its parts: buttons by GLFW_GAMEPAD_BUTTON_* bit
// (A, B, X, Y, left and right bumper, back, start, guide, left and right thumb, then the
// d-pad up, right, down, left), axes left x and y, right x and y, left and right trigger,
// each -1 to 1 (a trigger at rest is -1).
#define GAMEHOST_GAMEPAD_BUTTONS 15
#define GAMEHOST_GAMEPAD_AXES 6
struct gamehost_gamepad {
  int32_t connected;
  uint32_t buttons;
  float axes[GAMEHOST_GAMEPAD_AXES];
};
// The gamepad now: 1 when one is connected. `by_game` says the game (a controller mod)
// asked for its state: the game screen's own gamepad controls then step aside.
int gamehost_gamepad(struct gamehost_gamepad *out, int by_game);

// The system's clipboard, only when the player asks: what
// the game copies goes to the system's (the activity takes it), and the system's comes
// into the game only when the player pastes (Ctrl+V), never when the game merely asks.
#define GAMEHOST_CLIPBOARD_MAX (1 << 16)
void gamehost_clipboard_copy(const char *text);
// The text the player pasted since `*seen`, as a copy the caller frees, or NULL; `*seen`
// moves on to it.
char *gamehost_clipboard_pasted(uint32_t *seen);

// A link or a folder the game asks to open, as
// UTF-8: the game screen takes it and decides what it may open. 0 when taken, 1 when
// refused here (empty, too long, too many waiting).
#define GAMEHOST_LINK_MAX 4096
int gamehost_open_link(const char *target);

#ifdef __cplusplus
}
#endif

#endif
