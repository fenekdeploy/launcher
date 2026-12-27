//! Keeps the computer awake while friends play in a world it hosts, and tells
//! whether it runs on battery, when the launcher holds no such request.
//!
//! - Windows: `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` on a thread
//!   of its own, cleared when the hold ends; `GetSystemPowerStatus` for the battery.
//! - macOS: `/usr/bin/caffeinate -i -s -w <launcher>`; `/usr/bin/pmset -g batt`.
//! - Linux: `systemd-inhibit --what=sleep --mode=block` around `cat` reading a pipe
//!   from the launcher; `/sys/class/power_supply` for the battery.
//!
//! Only sleep is held off: the screen still dims and locks as usual. Every hold ends
//! with the launcher's process, a crash included: Windows clears a thread's request
//! with the thread, `caffeinate -w` ends when the launcher does, and `cat` when the
//! launcher's end of its pipe closes.
//! Programs run with fixed arguments and no shell. The launcher's core forbids unsafe
//! code; this crate holds the two Windows calls.

/// The computer kept from sleeping while this lives.
pub struct Awake {
    _hold: imp::Hold,
}

impl Awake {
    /// Asks the system to keep the computer from sleeping; `why` is shown where the
    /// system lists such requests (Linux). None when it cannot be asked.
    pub fn hold(who: &str, why: &str) -> Option<Self> {
        imp::Hold::start(who, why).map(|hold| Self { _hold: hold })
    }
}

/// `Some(true)`: the computer runs on battery now; `Some(false)`: on mains power or
/// it has no battery; `None`: unknown.
pub fn on_battery() -> Option<bool> {
    imp::on_battery()
}

#[cfg(windows)]
mod imp {
    use std::sync::mpsc;
    use std::thread::JoinHandle;

    use windows::Win32::System::Power::{
        ES_CONTINUOUS, ES_SYSTEM_REQUIRED, EXECUTION_STATE, GetSystemPowerStatus,
        SYSTEM_POWER_STATUS, SetThreadExecutionState,
    };

    pub struct Hold {
        end: Option<mpsc::Sender<()>>,
        thread: Option<JoinHandle<()>>,
    }

    /// Its answer is the thread's state before, which may be none on a new thread, so
    /// it says nothing of success; with valid flags the call does not fail.
    #[allow(unsafe_code)]
    fn set(state: u32) {
        // SAFETY: SetThreadExecutionState takes flags by value and touches no memory
        // of ours; the request belongs to the calling thread.
        unsafe { SetThreadExecutionState(EXECUTION_STATE(state)) };
    }

    impl Hold {
        pub fn start(_who: &str, _why: &str) -> Option<Self> {
            let (end, ended) = mpsc::channel::<()>();
            let thread = std::thread::Builder::new()
                .name("keep-awake".to_owned())
                .spawn(move || {
                    set(ES_CONTINUOUS.0 | ES_SYSTEM_REQUIRED.0);
                    // Waits until the hold is dropped.
                    let _ = ended.recv();
                    set(ES_CONTINUOUS.0);
                })
                .ok()?;
            Some(Self {
                end: Some(end),
                thread: Some(thread),
            })
        }
    }

    impl Drop for Hold {
        fn drop(&mut self) {
            self.end.take();
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    #[allow(unsafe_code)]
    pub fn on_battery() -> Option<bool> {
        let mut status = SYSTEM_POWER_STATUS::default();
        // SAFETY: GetSystemPowerStatus fills one SYSTEM_POWER_STATUS through the
        // pointer; `status` is a live, aligned value on this stack frame.
        unsafe { GetSystemPowerStatus(&raw mut status) }.ok()?;
        match status.ACLineStatus {
            0 => Some(true),
            1 => Some(false),
            _ => None,
        }
    }
}

#[cfg(any(target_os = "macos", all(unix, not(target_os = "android"))))]
mod child {
    #[cfg(target_os = "macos")]
    use std::io::Read as _;
    use std::process::{Child, Command, Stdio};
    use std::time::Duration;
    #[cfg(target_os = "macos")]
    use std::time::Instant;

    /// A helper program that holds the request while it runs.
    pub struct Helper(Child);

    impl Helper {
        /// Starts `program` with `args`, its standard input a pipe from the launcher
        /// that closes with the hold or the launcher's process; None when it cannot
        /// start or ends within a moment (it could not take the request).
        pub fn start(program: &str, args: &[&str]) -> Option<Self> {
            let mut child = Command::new(program)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok()?;
            std::thread::sleep(Duration::from_millis(300));
            if !matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
            Some(Self(child))
        }
    }

    impl Drop for Helper {
        fn drop(&mut self) {
            // The pipe closes first: a program reading it ends on its own.
            self.0.stdin.take();
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    /// What `program` with `args` writes, when it ends in 2 seconds with success;
    /// at most 64 KiB.
    #[cfg(target_os = "macos")]
    pub fn output(program: &str, args: &[&str]) -> Option<String> {
        const LIMIT: Duration = Duration::from_secs(2);
        let mut child = Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let started = Instant::now();
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if started.elapsed() < LIMIT => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => {
                    let _ = child.kill();
                    let _ = child.wait();
                    return None;
                }
            }
        };
        if !status.success() {
            return None;
        }
        let mut text = String::new();
        child
            .stdout
            .take()?
            .take(64 * 1024)
            .read_to_string(&mut text)
            .ok()?;
        Some(text)
    }
}

#[cfg(target_os = "macos")]
mod imp {
    use super::child::{Helper, output};

    pub struct Hold(#[allow(dead_code)] Helper);

    impl Hold {
        pub fn start(_who: &str, _why: &str) -> Option<Self> {
            let pid = std::process::id().to_string();
            Helper::start("/usr/bin/caffeinate", &["-i", "-s", "-w", &pid]).map(Self)
        }
    }

    pub fn on_battery() -> Option<bool> {
        super::batt_says(&output("/usr/bin/pmset", &["-g", "batt"])?)
    }
}

#[cfg(all(unix, not(target_os = "macos"), not(target_os = "android")))]
mod imp {
    use std::path::Path;

    use super::child::Helper;

    pub struct Hold(#[allow(dead_code)] Helper);

    fn first(paths: &[&'static str]) -> Option<&'static str> {
        paths.iter().copied().find(|p| Path::new(p).is_file())
    }

    impl Hold {
        /// `cat` reads the launcher's pipe: it ends when the hold drops the pipe or the
        /// launcher's process ends, and `systemd-inhibit` with it, which gives the
        /// request back.
        pub fn start(who: &str, why: &str) -> Option<Self> {
            let inhibit = first(&["/usr/bin/systemd-inhibit", "/bin/systemd-inhibit"])?;
            let cat = first(&["/usr/bin/cat", "/bin/cat"])?;
            let who = format!("--who={}", super::plain(who));
            let why = format!("--why={}", super::plain(why));
            Helper::start(inhibit, &["--what=sleep", "--mode=block", &who, &why, cat]).map(Self)
        }
    }

    pub fn on_battery() -> Option<bool> {
        let entries = std::fs::read_dir("/sys/class/power_supply").ok()?;
        let supplies: Vec<super::Supply> = entries
            .filter_map(Result::ok)
            .take(64)
            .map(|entry| {
                let read = |name: &str| {
                    std::fs::read_to_string(entry.path().join(name))
                        .map(|s| s.trim().chars().take(32).collect::<String>())
                        .unwrap_or_default()
                };
                super::Supply {
                    kind: read("type"),
                    online: read("online"),
                    status: read("status"),
                    scope: read("scope"),
                }
            })
            .collect();
        super::supplies_say(&supplies)
    }
}

#[cfg(target_os = "android")]
mod imp {
    pub struct Hold;

    impl Hold {
        pub fn start(_who: &str, _why: &str) -> Option<Self> {
            None
        }
    }

    pub fn on_battery() -> Option<bool> {
        None
    }
}

/// One entry of Linux's `/sys/class/power_supply`.
#[cfg_attr(
    not(all(unix, not(target_os = "macos"), not(target_os = "android"))),
    allow(dead_code)
)]
struct Supply {
    kind: String,
    online: String,
    status: String,
    /// `Device` for a battery in a mouse, keyboard, pad or headset: not what
    /// powers the computer.
    scope: String,
}

/// On battery when some battery discharges and no mains supply is online.
#[cfg_attr(
    not(all(unix, not(target_os = "macos"), not(target_os = "android"))),
    allow(dead_code)
)]
fn supplies_say(supplies: &[Supply]) -> Option<bool> {
    if supplies
        .iter()
        .any(|s| s.kind == "Mains" && s.online == "1")
    {
        return Some(false);
    }
    let batteries: Vec<&Supply> = supplies
        .iter()
        .filter(|s| s.kind == "Battery" && s.scope != "Device")
        .collect();
    if batteries.is_empty() {
        return Some(false);
    }
    if batteries.iter().any(|s| s.status == "Discharging") {
        return Some(true);
    }
    None
}

/// What `pmset -g batt` says about the power source, from its first line.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn batt_says(text: &str) -> Option<bool> {
    let first = text.lines().next()?;
    if first.contains("'Battery Power'") {
        Some(true)
    } else if first.contains("'AC Power'") || first.contains("'UPS Power'") {
        Some(false)
    } else {
        None
    }
}

/// A name for the system's list of requests: letters, digits, spaces and a few
/// signs, at most 64 characters.
#[cfg_attr(
    not(all(unix, not(target_os = "macos"), not(target_os = "android"))),
    allow(dead_code)
)]
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '.' | ','))
        .take(64)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn supply(kind: &str, online: &str, status: &str) -> Supply {
        Supply {
            kind: kind.to_owned(),
            online: online.to_owned(),
            status: status.to_owned(),
            scope: String::new(),
        }
    }

    #[test]
    fn a_wireless_mouse_battery_is_not_the_computers() {
        let mouse = Supply {
            scope: "Device".to_owned(),
            ..supply("Battery", "", "Discharging")
        };
        assert_eq!(supplies_say(&[mouse]), Some(false));
    }

    #[test]
    fn a_laptop_on_its_battery_is_told_apart_from_one_plugged_in() {
        let unplugged = [
            supply("Mains", "0", ""),
            supply("Battery", "", "Discharging"),
        ];
        assert_eq!(supplies_say(&unplugged), Some(true));
        let plugged = [supply("Mains", "1", ""), supply("Battery", "", "Charging")];
        assert_eq!(supplies_say(&plugged), Some(false));
    }

    #[test]
    fn a_desktop_without_a_battery_is_on_mains() {
        assert_eq!(supplies_say(&[]), Some(false));
        assert_eq!(supplies_say(&[supply("USB", "0", "")]), Some(false));
    }

    #[test]
    fn a_battery_that_neither_charges_nor_discharges_is_unknown() {
        assert_eq!(supplies_say(&[supply("Battery", "", "Not charging")]), None);
    }

    #[test]
    fn pmset_says_where_the_power_comes_from() {
        let battery = "Now drawing from 'Battery Power'\n -InternalBattery-0 (id=1)\t80%";
        assert_eq!(batt_says(battery), Some(true));
        assert_eq!(batt_says("Now drawing from 'AC Power'\n"), Some(false));
        assert_eq!(batt_says("something else"), None);
        assert_eq!(batt_says(""), None);
    }

    #[test]
    fn the_reason_shown_to_the_system_is_plain_words() {
        assert_eq!(plain("World «A»; rm -rf /"), "World A rm -rf ");
        assert_eq!(plain(&"x".repeat(100)).len(), 64);
    }
}
