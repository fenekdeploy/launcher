//! Phones have no push-to-talk key to read over the game: this stands
//! in for device_query there, with the same few names `key` uses. It reads
//! nothing, so no key name parses and the watcher never opens a device.

use std::str::FromStr;

/// No key exists here; the two names `key` spells for macOS are the only
/// values, and nothing makes them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keycode {
    LOption,
    ROption,
}

impl FromStr for Keycode {
    type Err = ();

    fn from_str(_: &str) -> Result<Self, Self::Err> {
        Err(())
    }
}

pub struct MouseState {
    pub button_pressed: Vec<bool>,
}

/// Never made: `checked_new` always refuses.
pub struct DeviceState;

impl DeviceState {
    pub fn checked_new() -> Option<Self> {
        None
    }

    pub fn get_keys(&self) -> Vec<Keycode> {
        Vec::new()
    }

    pub fn get_mouse(&self) -> MouseState {
        MouseState {
            button_pressed: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_read() {
        assert!(DeviceState::checked_new().is_none());
        assert!(Keycode::from_str("V").is_err());
    }
}
