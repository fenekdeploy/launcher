//! The push-to-talk key, read over any window, the game's too. The
//! key's state is polled (device_query: GetAsyncKeyState on Windows,
//! XQueryKeymap on X11, the event source state on macOS), never hooked, so the
//! key still reaches the game and nothing else is seen: only the one key
//! chosen is looked at, and only while a call or the microphone check uses
//! push-to-talk. What is read stays a yes or no on the watcher's thread:
//! never logged, counted or sent.

use std::str::FromStr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[cfg(desktop)]
use device_query::{DeviceQuery, DeviceState, Keycode};

#[cfg(mobile)]
use super::no_keys::{DeviceState, Keycode};

use crate::sync::lock;

/// How often the keys are read while at least one binding is active.
const POLL: Duration = Duration::from_millis(15);
/// How often bindings are checked while none are active.
const IDLE: Duration = Duration::from_millis(100);
/// How long after the system refused before asking again.
const RETRY: Duration = Duration::from_secs(5);
/// Longest key name kept.
pub const MAX_NAME: usize = 24;

/// A mouse button the system lets the launcher read (not on macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Middle,
    /// The side buttons (Windows only: X11 calls buttons 4 and 5 the
    /// wheel, and macOS reads no side buttons here).
    Back,
    Forward,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PushKey {
    Key(Keycode),
    Mouse(Button),
}

impl PushKey {
    /// A key by the name Settings → Voice saves: device_query's names
    /// ("V", "LControl", "F13") or `MouseMiddle`, `Mouse4`, `Mouse5`.
    /// Escape cancels the choice in the interface, so it is never a key.
    pub fn parse(name: &str) -> Option<Self> {
        if name.is_empty() || name.len() > MAX_NAME || !name.is_ascii() {
            return None;
        }
        let key = match name {
            "MouseMiddle" => Self::Mouse(Button::Middle),
            "Mouse4" => Self::Mouse(Button::Back),
            "Mouse5" => Self::Mouse(Button::Forward),
            "Escape" => return None,
            // macOS reads Alt as Option.
            "LAlt" if cfg!(target_os = "macos") => Self::Key(Keycode::LOption),
            "RAlt" if cfg!(target_os = "macos") => Self::Key(Keycode::ROption),
            _ => Self::Key(Keycode::from_str(name).ok()?),
        };
        key.readable_here().then_some(key)
    }

    /// Whether this system can read the key at all. macOS reads no mouse
    /// button here: device_query's mouse read there crashes when the system
    /// returns no event (security review, 2026-10-30).
    fn readable_here(self) -> bool {
        match self {
            Self::Key(_) => true,
            Self::Mouse(Button::Middle) => !cfg!(target_os = "macos"),
            Self::Mouse(Button::Back | Button::Forward) => cfg!(windows),
        }
    }

    /// The button's place in device_query's list of mouse buttons.
    fn button_index(button: Button) -> usize {
        match button {
            // X11's second button is the middle one; Windows counts left,
            // right, middle.
            Button::Middle if cfg!(target_os = "linux") => 2,
            Button::Middle => 3,
            Button::Back => 4,
            Button::Forward => 5,
        }
    }

    fn held(self, state: &DeviceState) -> bool {
        match self {
            Self::Key(code) => state.get_keys().contains(&code),
            Self::Mouse(button) => state
                .get_mouse()
                .button_pressed
                .get(Self::button_index(button))
                .copied()
                .unwrap_or(false),
        }
    }
}

/// Global voice keys polled by the watcher thread.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Bindings {
    pub push: Option<PushKey>,
    pub mute: Option<PushKey>,
    pub deafen: Option<PushKey>,
}

impl Bindings {
    pub fn any(self) -> bool {
        self.push.is_some() || self.mute.is_some() || self.deafen.is_some()
    }
}

/// What the call and the watcher share.
#[derive(Default)]
pub struct Shared {
    /// The keys to read; all `None` while no global voice key is active.
    pub bindings: Mutex<Bindings>,
    pub held: AtomicBool,
    /// Rising-edge toggle counts for global mute / deafen hotkeys.
    pub mute_toggles: AtomicU32,
    pub deafen_toggles: AtomicU32,
    /// The system does not let the launcher read keys outside its window
    /// (no X display under Wayland, or macOS Accessibility not allowed).
    pub unreadable: AtomicBool,
}

impl Shared {
    pub fn take_mute_toggles(&self) -> u32 {
        self.mute_toggles.swap(0, Ordering::AcqRel)
    }

    pub fn take_deafen_toggles(&self) -> u32 {
        self.deafen_toggles.swap(0, Ordering::AcqRel)
    }

    pub fn clear_toggles(&self) {
        self.mute_toggles.store(0, Ordering::Relaxed);
        self.deafen_toggles.store(0, Ordering::Relaxed);
    }
}

/// Reads the configured voice keys until `stop`; runs on a thread of its own,
/// since the system's handle may not leave the thread that opened it.
pub fn watch(shared: &Shared, stop: &AtomicBool) {
    let mut state: Option<DeviceState> = None;
    let mut refused: Option<Instant> = None;
    let mut prev_bindings = Bindings::default();
    let mut prev_mute = false;
    let mut prev_deafen = false;
    while !stop.load(Ordering::Relaxed) {
        let bindings = *lock(&shared.bindings);
        if !bindings.any() {
            shared.held.store(false, Ordering::Relaxed);
            prev_bindings = Bindings::default();
            prev_mute = false;
            prev_deafen = false;
            std::thread::sleep(IDLE);
            continue;
        }
        if bindings.mute != prev_bindings.mute {
            prev_mute = false;
        }
        if bindings.deafen != prev_bindings.deafen {
            prev_deafen = false;
        }
        prev_bindings = bindings;
        if state.is_none() && refused.is_none_or(|at| at.elapsed() >= RETRY) {
            state = open();
            refused = state.is_none().then(Instant::now);
            shared.unreadable.store(state.is_none(), Ordering::Relaxed);
        }
        let held = bindings
            .push
            .is_some_and(|key| state.as_ref().is_some_and(|s| key.held(s)));
        shared.held.store(held, Ordering::Relaxed);
        let mute_down = bindings
            .mute
            .is_some_and(|key| state.as_ref().is_some_and(|s| key.held(s)));
        if mute_down && !prev_mute {
            shared.mute_toggles.fetch_add(1, Ordering::AcqRel);
        }
        prev_mute = mute_down;
        let deafen_down = bindings
            .deafen
            .is_some_and(|key| state.as_ref().is_some_and(|s| key.held(s)));
        if deafen_down && !prev_deafen {
            shared.deafen_toggles.fetch_add(1, Ordering::AcqRel);
        }
        prev_deafen = deafen_down;
        std::thread::sleep(POLL);
    }
    shared.held.store(false, Ordering::Relaxed);
}

#[cfg(target_os = "macos")]
fn open() -> Option<DeviceState> {
    // Asks once for Accessibility (System Settings shows the launcher in the
    // list); until it is allowed, the key works in the launcher's window only.
    static ASKED: std::sync::Once = std::sync::Once::new();
    ASKED.call_once(|| {
        macos_accessibility_client::accessibility::application_is_trusted_with_prompt();
    });
    DeviceState::checked_new()
}

#[cfg(not(target_os = "macos"))]
fn open() -> Option<DeviceState> {
    DeviceState::checked_new()
}

/// Starts the watcher for a call or the check; it ends with `stop`.
pub fn spawn(shared: Arc<Shared>, stop: Arc<AtomicBool>) -> Option<std::thread::JoinHandle<()>> {
    std::thread::Builder::new()
        .name("voice-key".into())
        .spawn(move || watch(&shared, &stop))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_keys_are_kept() {
        assert_eq!(PushKey::parse("V"), Some(PushKey::Key(Keycode::V)));
        assert_eq!(
            PushKey::parse("LControl"),
            Some(PushKey::Key(Keycode::LControl))
        );
        assert_eq!(PushKey::parse("F13"), Some(PushKey::Key(Keycode::F13)));
        assert_eq!(
            PushKey::parse("MouseMiddle").is_some(),
            !cfg!(target_os = "macos")
        );
        assert_eq!(PushKey::parse("Mouse4").is_some(), cfg!(windows));
        for junk in [
            "",
            "Escape",
            "v",
            "KeyV",
            "Mouse1",
            "Mouse9",
            " V",
            "V\0",
            "Ж",
            &"A".repeat(MAX_NAME + 1),
        ] {
            assert_eq!(PushKey::parse(junk), None, "{junk:?}");
        }
    }

    #[test]
    fn a_watcher_with_no_key_holds_nothing_and_stops() {
        let shared = Arc::new(Shared::default());
        shared.held.store(true, Ordering::Relaxed);
        let stop = Arc::new(AtomicBool::new(false));
        let thread = spawn(Arc::clone(&shared), Arc::clone(&stop));
        std::thread::sleep(Duration::from_millis(150));
        assert!(!shared.held.load(Ordering::Relaxed));
        stop.store(true, Ordering::Relaxed);
        assert!(thread.is_some_and(|t| t.join().is_ok()));
    }
}
