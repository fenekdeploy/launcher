//! The fast graphics card for every game (for all games since).
//!
//! On a laptop with two graphics chips Windows can start Java on the slow one.
//! Windows → Settings → Display → Graphics keeps a choice per program under
//! `HKCU\Software\Microsoft\DirectX\UserGpuPreferences`; the launcher writes
//! "high performance" there for the Java it starts, only where the player has
//! no choice of their own, and remembers which values are its own. Removing the
//! launcher takes back only those, and only while they still say what the launcher
//! wrote.

use std::io;
use std::path::Path;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::storage::paths::DataRoot;

/// What Windows' own settings page writes for "High performance".
pub const PREFERENCE: &str = "GpuPreference=2;";
/// Programs the launcher keeps a choice for: a handful of Java folders at most.
const MAX_PROGRAMS: usize = 32;
const MAX_LEDGER_BYTES: u64 = 64 * 1024;
const MAX_PROGRAM_CHARS: usize = 1024;
const LEDGER: &str = "smooth-gpu.json";

/// One at a time: a launch and turning off may meet.
static BUSY: Mutex<()> = Mutex::new(());

/// The programs whose choice is the launcher's.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Ledger {
    #[serde(default)]
    pub programs: Vec<String>,
}

/// The per-program choices, as Windows keeps them.
pub trait Choices {
    fn get(&self, program: &str) -> Option<String>;
    fn set(&self, program: &str, value: &str) -> io::Result<()>;
    fn remove(&self, program: &str) -> io::Result<()>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Written now.
    Set,
    /// Already the launcher's from an earlier game.
    Kept,
    /// The player chose for this program themselves: left as it is.
    Theirs,
    /// Not a path the launcher writes, or the list is full.
    Skipped,
}

/// A program name Windows' settings page would write: absolute, plain, not too long.
fn plain(program: &str) -> bool {
    !program.is_empty()
        && program.chars().count() <= MAX_PROGRAM_CHARS
        && !program.chars().any(char::is_control)
        && Path::new(program).is_absolute()
}

/// Asks for the fast card for `program` unless the player chose already.
pub fn prefer(choices: &dyn Choices, ledger: &mut Ledger, program: &str) -> io::Result<Outcome> {
    if !plain(program) {
        return Ok(Outcome::Skipped);
    }
    let ours = ledger
        .programs
        .iter()
        .any(|p| p.eq_ignore_ascii_case(program));
    match choices.get(program) {
        Some(value) if ours && value == PREFERENCE => Ok(Outcome::Kept),
        Some(_) => {
            // The player's own choice (or changed since): never the launcher's again.
            ledger.programs.retain(|p| !p.eq_ignore_ascii_case(program));
            Ok(Outcome::Theirs)
        }
        None => {
            if !ours && ledger.programs.len() >= MAX_PROGRAMS {
                return Ok(Outcome::Skipped);
            }
            choices.set(program, PREFERENCE)?;
            if !ours {
                ledger.programs.push(program.to_owned());
            }
            Ok(Outcome::Set)
        }
    }
}

/// Takes back the launcher's choices that still say what it wrote. Returns how
/// many went; a program the player changed since keeps their choice.
pub fn release(choices: &dyn Choices, ledger: &mut Ledger) -> io::Result<usize> {
    let mut gone = 0;
    let programs = std::mem::take(&mut ledger.programs);
    for (at, program) in programs.iter().enumerate() {
        if choices.get(program).as_deref() == Some(PREFERENCE) {
            if let Err(error) = choices.remove(program) {
                ledger.programs = programs[at..].to_vec();
                return Err(error);
            }
            gone += 1;
        }
    }
    Ok(gone)
}

/// Forgets programs whose file is gone, such as a Java an update replaced, and takes their
/// choice out of Windows where it is still the launcher's: they never fill the list.
fn drop_gone(choices: &dyn Choices, ledger: &mut Ledger, gone: impl Fn(&Path) -> bool) {
    ledger.programs.retain(|program| {
        !gone(Path::new(program))
            || (choices.get(program).as_deref() == Some(PREFERENCE)
                && choices.remove(program).is_err())
    });
}

fn is_gone(program: &Path) -> bool {
    std::fs::symlink_metadata(program).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
}

fn read_ledger(root: &DataRoot) -> Ledger {
    let path = root.path().join(LEDGER);
    let Ok(meta) = std::fs::metadata(&path) else {
        return Ledger::default();
    };
    if !meta.is_file() || meta.len() > MAX_LEDGER_BYTES {
        return Ledger::default();
    }
    std::fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Ledger>(&bytes).ok())
        .map(|mut ledger| {
            ledger.programs.retain(|p| plain(p));
            ledger.programs.truncate(MAX_PROGRAMS);
            ledger
        })
        .unwrap_or_default()
}

fn write_ledger(root: &DataRoot, ledger: &Ledger) -> io::Result<()> {
    let path = root.path().join(LEDGER);
    if ledger.programs.is_empty() {
        return match std::fs::remove_file(&path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        };
    }
    let bytes = serde_json::to_vec_pretty(ledger).map_err(io::Error::other)?;
    crate::storage::atomic::write(&path, &bytes)
}

/// Before a game of an installation with "Smooth play": the fast card for its
/// Java. `None` where there is no such choice (outside Windows).
pub fn prefer_for(root: &DataRoot, java: &Path) -> Option<io::Result<Outcome>> {
    let choices = system()?;
    let _busy = BUSY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut ledger = read_ledger(root);
    let before = ledger.clone();
    let Some(program) = java.to_str() else {
        return Some(Ok(Outcome::Skipped));
    };
    drop_gone(&*choices, &mut ledger, is_gone);
    let outcome = prefer(&*choices, &mut ledger, program);
    if ledger != before
        && let Err(error) = write_ledger(root, &ledger)
    {
        return Some(Err(error));
    }
    Some(outcome)
}

/// When the launcher is removed: the launcher's choices go.
pub fn release_all(root: &DataRoot) -> Option<io::Result<usize>> {
    let choices = system()?;
    let _busy = BUSY
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let mut ledger = read_ledger(root);
    if ledger.programs.is_empty() {
        return Some(Ok(0));
    }
    let gone = release(&*choices, &mut ledger);
    if let Err(error) = write_ledger(root, &ledger) {
        return Some(Err(error));
    }
    Some(gone)
}

#[cfg(windows)]
struct Registry;

#[cfg(windows)]
const KEY: &str = r"Software\Microsoft\DirectX\UserGpuPreferences";

#[cfg(windows)]
impl Choices for Registry {
    fn get(&self, program: &str) -> Option<String> {
        windows_registry::CURRENT_USER
            .open(KEY)
            .and_then(|key| key.get_string(program))
            .ok()
    }

    fn set(&self, program: &str, value: &str) -> io::Result<()> {
        windows_registry::CURRENT_USER
            .create(KEY)
            .and_then(|key| key.set_string(program, value))
            .map_err(io::Error::other)
    }

    fn remove(&self, program: &str) -> io::Result<()> {
        windows_registry::CURRENT_USER
            .open(KEY)
            .and_then(|key| key.remove_value(program))
            .map_err(io::Error::other)
    }
}

#[cfg(windows)]
fn system() -> Option<Box<dyn Choices>> {
    Some(Box::new(Registry))
}

#[cfg(not(windows))]
fn system() -> Option<Box<dyn Choices>> {
    None
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::BTreeMap;

    use super::*;

    #[derive(Default)]
    struct Fake(RefCell<BTreeMap<String, String>>);

    impl Choices for Fake {
        fn get(&self, program: &str) -> Option<String> {
            self.0.borrow().get(program).cloned()
        }
        fn set(&self, program: &str, value: &str) -> io::Result<()> {
            self.0
                .borrow_mut()
                .insert(program.to_owned(), value.to_owned());
            Ok(())
        }
        fn remove(&self, program: &str) -> io::Result<()> {
            self.0.borrow_mut().remove(program);
            Ok(())
        }
    }

    const JAVA: &str = if cfg!(windows) {
        r"C:\Users\p\AppData\Roaming\launcher\runtimes\21\bin\java.exe"
    } else {
        "/home/p/.local/share/launcher/runtimes/21/bin/java"
    };

    #[test]
    fn writes_once_and_takes_back_only_its_own() {
        let fake = Fake::default();
        let mut ledger = Ledger::default();
        assert_eq!(prefer(&fake, &mut ledger, JAVA).unwrap(), Outcome::Set);
        assert_eq!(fake.get(JAVA).as_deref(), Some(PREFERENCE));
        assert_eq!(prefer(&fake, &mut ledger, JAVA).unwrap(), Outcome::Kept);
        assert_eq!(ledger.programs, vec![JAVA.to_owned()]);
        assert_eq!(release(&fake, &mut ledger).unwrap(), 1);
        assert_eq!(fake.get(JAVA), None);
        assert!(ledger.programs.is_empty());
    }

    #[test]
    fn the_players_choice_stays() {
        let fake = Fake::default();
        fake.set(JAVA, "GpuPreference=1;").unwrap();
        let mut ledger = Ledger::default();
        assert_eq!(prefer(&fake, &mut ledger, JAVA).unwrap(), Outcome::Theirs);
        assert_eq!(fake.get(JAVA).as_deref(), Some("GpuPreference=1;"));
        // Their own "high performance" is theirs too.
        fake.set(JAVA, PREFERENCE).unwrap();
        assert_eq!(prefer(&fake, &mut ledger, JAVA).unwrap(), Outcome::Theirs);
        assert_eq!(release(&fake, &mut ledger).unwrap(), 0);
        assert_eq!(fake.get(JAVA).as_deref(), Some(PREFERENCE));
    }

    #[test]
    fn a_choice_changed_since_is_not_taken_back() {
        let fake = Fake::default();
        let mut ledger = Ledger::default();
        prefer(&fake, &mut ledger, JAVA).unwrap();
        fake.set(JAVA, "GpuPreference=1;").unwrap();
        assert_eq!(release(&fake, &mut ledger).unwrap(), 0);
        assert_eq!(fake.get(JAVA).as_deref(), Some("GpuPreference=1;"));
        // And once changed, a later game leaves it too.
        let mut ledger = Ledger {
            programs: vec![JAVA.to_owned()],
        };
        assert_eq!(prefer(&fake, &mut ledger, JAVA).unwrap(), Outcome::Theirs);
        assert!(ledger.programs.is_empty());
    }

    #[test]
    fn junk_programs_are_never_written() {
        let fake = Fake::default();
        let mut ledger = Ledger::default();
        let long = format!("{JAVA}{}", "a".repeat(MAX_PROGRAM_CHARS));
        for junk in [
            "",
            "java.exe",
            "bin/java",
            long.as_str(),
            &format!("{JAVA}\n"),
        ] {
            assert_eq!(prefer(&fake, &mut ledger, junk).unwrap(), Outcome::Skipped);
        }
        assert!(fake.0.borrow().is_empty());
        assert!(ledger.programs.is_empty());
    }

    #[test]
    fn the_list_has_an_end() {
        let fake = Fake::default();
        let mut ledger = Ledger::default();
        for n in 0..MAX_PROGRAMS {
            let program = format!("{JAVA}{n}");
            assert_eq!(prefer(&fake, &mut ledger, &program).unwrap(), Outcome::Set);
        }
        let one_more = format!("{JAVA}x");
        assert_eq!(
            prefer(&fake, &mut ledger, &one_more).unwrap(),
            Outcome::Skipped
        );
        assert_eq!(fake.get(&one_more), None);
    }

    #[test]
    fn programs_no_longer_there_leave_the_list_and_windows() {
        let fake = Fake::default();
        let mut ledger = Ledger::default();
        let of = |n: usize| format!("{JAVA}{n}");
        for n in 0..MAX_PROGRAMS {
            prefer(&fake, &mut ledger, &of(n)).unwrap();
        }
        // One the player changed since keeps their choice.
        fake.set(&of(1), "GpuPreference=1;").unwrap();
        let there = of(0);
        drop_gone(&fake, &mut ledger, |p| p != Path::new(&there));
        assert_eq!(ledger.programs, std::slice::from_ref(&there));
        assert_eq!(fake.0.borrow().len(), 2);
        assert_eq!(fake.get(&of(1)).as_deref(), Some("GpuPreference=1;"));
        assert_eq!(prefer(&fake, &mut ledger, JAVA).unwrap(), Outcome::Set);
        assert!(is_gone(Path::new(JAVA)));
    }

    #[test]
    fn a_junk_ledger_reads_as_empty() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        std::fs::write(
            dir.path().join(LEDGER),
            b"{\"programs\":[\"x\"],\"more\":1}",
        )
        .unwrap();
        assert_eq!(read_ledger(&root), Ledger::default());
        std::fs::write(
            dir.path().join(LEDGER),
            format!("{{\"programs\":[\"relative\",{JAVA:?}]}}"),
        )
        .unwrap();
        assert_eq!(read_ledger(&root).programs, vec![JAVA.to_owned()]);
        write_ledger(&root, &Ledger::default()).unwrap();
        assert!(!dir.path().join(LEDGER).exists());
    }
}
