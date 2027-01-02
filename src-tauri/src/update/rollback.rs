//! A return to the version before when a new one does not start (stage 2).
//!
//! Before installing an update, the launcher writes `updates/pending.json`:
//! where it came from and where it goes. Every start of the new version counts
//! itself there; the start is good once the interface has shown and the
//! launcher has stayed up for [`HEALTHY_AFTER`] (or closed normally after
//! showing), and then the file goes. A version that started
//! [`FAILED_STARTS`] times without a good start is left at the next start:
//! the launcher installs the version it came from (signed, from
//! `releases/<version>/` on upd.lapi.sh) and writes `updates/rolled-back.json`,
//! so that version tells the player and never takes the failed one again.

use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

const PENDING: &str = "pending.json";
const ROLLED_BACK: &str = "rolled-back.json";
/// Starts without a good one before the launcher goes back.
pub const FAILED_STARTS: u32 = 2;
/// How long a start must last after the interface shows to count as good.
pub const HEALTHY_AFTER: Duration = Duration::from_secs(20);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Pending {
    from: String,
    to: String,
    starts: u32,
    /// A signed revocation of `from` sent the launcher to `to`: never back there.
    #[serde(default)]
    from_revoked: bool,
    /// The first start of this attempt has made its own copy of the records.
    #[serde(default)]
    backed_up: bool,
    /// The launcher that handed the update over: what stopped it is left under its number.
    #[serde(default)]
    by: u32,
}

/// Shown once by the version the launcher went back to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RolledBack {
    /// The version that did not start.
    pub failed: String,
    /// The version running again.
    pub version: String,
}

/// What this start does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Start {
    Normal,
    /// The first start of the new version: back up what it may change. `fresh` the
    /// first time in this attempt, when a copy left from an earlier update to the same
    /// version is replaced; a start that did not count keeps the copy made.
    First {
        fresh: bool,
    },
    /// The update to `to` was handed to the installer and this is still the version
    /// before, which never saw `to` start: it did not install.
    NotInstalled {
        to: String,
        by: u32,
    },
    /// Install `to` again: `failed` did not start.
    GoBack {
        to: String,
        failed: String,
    },
    /// The new version did not start, but the one before, `revoked`, was withdrawn:
    /// the launcher stays, and the watch ends.
    NoWayBack {
        revoked: String,
    },
}

fn read<T: for<'de> Deserialize<'de>>(path: &Path) -> Option<T> {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
}

fn write<T: Serialize>(path: &Path, value: &T) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec(value).map_err(std::io::Error::other)?;
    crate::storage::atomic::write(path, &json)
}

/// Before an update installs: from `from` to `to`, no start yet; `from_revoked` when a
/// signed revocation of `from` sends the launcher there.
pub fn before_install(dir: &Path, from: &str, to: &str, from_revoked: bool) -> std::io::Result<()> {
    write(
        &dir.join(PENDING),
        &Pending {
            from: from.to_owned(),
            to: to.to_owned(),
            starts: 0,
            from_revoked,
            backed_up: false,
            by: std::process::id(),
        },
    )
}

/// The install failed in the launcher's sight: nothing is pending, and the next
/// start has nothing to tell.
pub fn not_installing(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(PENDING));
}

/// At start, before anything else: counts this start of a new version and
/// says whether to go back.
pub fn on_start(dir: &Path, current: &str) -> Start {
    let path = dir.join(PENDING);
    let Some(mut pending) = read::<Pending>(&path) else {
        return Start::Normal;
    };
    if pending.to != current {
        // The update did not install, or another version was installed by
        // hand: nothing to watch.
        let _ = std::fs::remove_file(&path);
        // Still the version it started from, with no start of the new one and no
        // return from it: the installer never put it in place.
        if pending.from == current && pending.starts == 0 && went_back(dir, current).is_none() {
            return Start::NotInstalled {
                to: pending.to,
                by: pending.by,
            };
        }
        return Start::Normal;
    }
    let failed_before = pending.starts;
    if failed_before >= FAILED_STARTS && pending.from_revoked {
        let _ = std::fs::remove_file(&path);
        return Start::NoWayBack {
            revoked: pending.from,
        };
    }
    pending.starts += 1;
    let fresh = !pending.backed_up;
    pending.backed_up = true;
    let _ = write(&path, &pending);
    if failed_before == 0 {
        Start::First { fresh }
    } else if failed_before >= FAILED_STARTS && semver::Version::parse(&pending.from).is_ok() {
        Start::GoBack {
            to: pending.from,
            failed: pending.to,
        }
    } else {
        Start::Normal
    }
}

/// This start of `current` was good: it is no longer watched.
pub fn healthy(dir: &Path, current: &str) {
    let path = dir.join(PENDING);
    if read::<Pending>(&path).is_some_and(|p| p.to == current) {
        let _ = std::fs::remove_file(&path);
    }
}

/// A start of `current` that stayed up without its interface (a start with the
/// system, to the tray): it counts neither for the version nor against it, so
/// the watch waits for a start that shows the interface.
pub fn uncounted(dir: &Path, current: &str) -> bool {
    let path = dir.join(PENDING);
    if let Some(mut pending) = read::<Pending>(&path)
        && pending.to == current
        && pending.starts > 0
    {
        pending.starts -= 1;
        return write(&path, &pending).is_ok();
    }
    false
}

/// Just before the version before is installed again.
pub fn record_going_back(dir: &Path, failed: &str, to: &str) -> std::io::Result<()> {
    write(
        &dir.join(ROLLED_BACK),
        &RolledBack {
            failed: failed.to_owned(),
            version: to.to_owned(),
        },
    )
}

/// The return that brought the launcher to `current`, to tell the player.
pub fn went_back(dir: &Path, current: &str) -> Option<RolledBack> {
    read::<RolledBack>(&dir.join(ROLLED_BACK)).filter(|r| r.version == current)
}

/// The player has read about the return.
pub fn forget(dir: &Path) {
    let _ = std::fs::remove_file(dir.join(ROLLED_BACK));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_version_that_never_starts_well_is_left_on_the_third_start() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        assert_eq!(on_start(dir, "0.2.0"), Start::Normal, "nothing pending");
        before_install(dir, "0.2.0", "0.3.0", false).unwrap();
        assert_eq!(on_start(dir, "0.3.0"), Start::First { fresh: true });
        assert_eq!(on_start(dir, "0.3.0"), Start::Normal, "second start");
        assert_eq!(
            on_start(dir, "0.3.0"),
            Start::GoBack {
                to: "0.2.0".into(),
                failed: "0.3.0".into()
            }
        );
        // Going back failed (offline): the next start tries again.
        assert!(matches!(on_start(dir, "0.3.0"), Start::GoBack { .. }));

        record_going_back(dir, "0.3.0", "0.2.0").unwrap();
        // The old version runs: the pending update is not its business.
        assert_eq!(on_start(dir, "0.2.0"), Start::Normal);
        assert!(!dir.join(PENDING).exists());
        assert_eq!(
            went_back(dir, "0.2.0"),
            Some(RolledBack {
                failed: "0.3.0".into(),
                version: "0.2.0".into()
            })
        );
        assert_eq!(went_back(dir, "0.4.0"), None, "only for that version");
        forget(dir);
        assert_eq!(went_back(dir, "0.2.0"), None);
    }

    #[test]
    fn a_good_start_ends_the_watch() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        before_install(dir, "0.2.0", "0.3.0", false).unwrap();
        assert_eq!(on_start(dir, "0.3.0"), Start::First { fresh: true });
        healthy(dir, "0.2.0");
        assert!(dir.join(PENDING).exists(), "another version's start");
        healthy(dir, "0.3.0");
        for _ in 0..5 {
            assert_eq!(on_start(dir, "0.3.0"), Start::Normal);
        }
    }

    #[test]
    fn an_update_that_never_got_installed_is_told_once() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        // Handed to the installer, and the version before starts again.
        before_install(dir, "0.2.0", "0.3.0", false).unwrap();
        assert_eq!(
            on_start(dir, "0.2.0"),
            Start::NotInstalled {
                to: "0.3.0".into(),
                by: std::process::id()
            }
        );
        assert_eq!(on_start(dir, "0.2.0"), Start::Normal, "told once");

        // An install that failed in the launcher's sight was told then.
        before_install(dir, "0.2.0", "0.3.0", false).unwrap();
        not_installing(dir);
        assert_eq!(on_start(dir, "0.2.0"), Start::Normal);

        // The new version started and the player put the old one back by hand, or
        // another version came: neither is an install that did not happen.
        before_install(dir, "0.2.0", "0.3.0", false).unwrap();
        assert_eq!(on_start(dir, "0.3.0"), Start::First { fresh: true });
        assert_eq!(on_start(dir, "0.2.0"), Start::Normal);
        before_install(dir, "0.2.0", "0.3.0", false).unwrap();
        assert_eq!(on_start(dir, "0.4.0"), Start::Normal);
    }

    #[test]
    fn starts_to_the_tray_that_stay_up_never_send_the_launcher_back() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        before_install(dir, "0.2.0", "0.3.0", false).unwrap();
        assert_eq!(on_start(dir, "0.3.0"), Start::First { fresh: true });
        assert!(uncounted(dir, "0.3.0"));
        assert!(!uncounted(dir, "0.2.0"), "another version's record stays");
        for _ in 0..5 {
            // The first start again: its copy of the settings is kept as it is.
            assert_eq!(on_start(dir, "0.3.0"), Start::First { fresh: false });
            assert!(uncounted(dir, "0.3.0"));
        }
        assert_eq!(on_start(dir, "0.3.0"), Start::First { fresh: false });
        assert_eq!(on_start(dir, "0.3.0"), Start::Normal);
        assert!(uncounted(dir, "0.3.0"));
        assert!(uncounted(dir, "0.3.0"));
        assert!(!uncounted(dir, "0.3.0"));
        assert_eq!(
            on_start(dir, "0.3.0"),
            Start::First { fresh: false },
            "never below none"
        );
        healthy(dir, "0.3.0");
        assert!(!uncounted(dir, "0.3.0"));
        assert!(!dir.join(PENDING).exists());
    }

    #[test]
    fn a_broken_record_never_sends_the_launcher_anywhere() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        std::fs::write(dir.join(PENDING), b"{not json").unwrap();
        assert_eq!(on_start(dir, "0.3.0"), Start::Normal);
        write(
            &dir.join(PENDING),
            &Pending {
                from: "../../etc".into(),
                to: "0.3.0".into(),
                starts: 9,
                from_revoked: false,
                backed_up: true,
                by: 0,
            },
        )
        .unwrap();
        assert_eq!(on_start(dir, "0.3.0"), Start::Normal, "not a version");
    }

    #[test]
    fn a_withdrawn_version_is_never_gone_back_to() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        // 0.3.0 was revoked and sent the launcher to 0.2.0, which then never starts well.
        before_install(dir, "0.3.0", "0.2.0", true).unwrap();
        assert_eq!(on_start(dir, "0.2.0"), Start::First { fresh: true });
        assert_eq!(on_start(dir, "0.2.0"), Start::Normal);
        assert_eq!(
            on_start(dir, "0.2.0"),
            Start::NoWayBack {
                revoked: "0.3.0".into()
            }
        );
        assert!(!dir.join(PENDING).exists(), "the watch ends");
        assert_eq!(on_start(dir, "0.2.0"), Start::Normal);
    }

    #[test]
    fn a_record_from_before_the_new_fields_still_reads() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        std::fs::write(
            dir.join(PENDING),
            br#"{"from":"0.2.0","to":"0.3.0","starts":0}"#,
        )
        .unwrap();
        assert_eq!(on_start(dir, "0.3.0"), Start::First { fresh: true });
        assert_eq!(on_start(dir, "0.3.0"), Start::Normal);
        assert!(matches!(on_start(dir, "0.3.0"), Start::GoBack { .. }));
    }
}
