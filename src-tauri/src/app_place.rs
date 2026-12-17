//! A launcher opened straight from its disk image, or from the folder macOS runs a
//! downloaded app from until it is moved (App Translocation), offers to move itself
//! into «Applications» (stage 5): from there it can update itself and stays
//! when the image goes.
//!
//! "Move and open" copies the app into /Applications (into ~/Applications when
//! /Applications cannot be written), checks the copy, then this launcher quits; a
//! small shell waits for it to end, opens the copy and ejects the image. When
//! «Applications» already holds the launcher at the same or a newer version, that one
//! is opened instead. Another app of the same name is never touched. The data folder
//! stays where it is.

use std::path::{Component, Path, PathBuf};

use serde::Serialize;

/// Where a misplaced launcher runs from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Place {
    /// A read-only volume under /Volumes: the disk image it came in.
    DiskImage,
    /// The read-only copy macOS runs a quarantined app from (App Translocation).
    Translocated,
}

/// What "Move and open" did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Moved {
    /// The launcher in «Applications» opens as this one quits.
    Opening,
    /// A game, a world or an install runs: it must end first.
    Busy,
    /// «Applications» holds another app of the same name.
    OtherApp,
    /// The copy could not be made.
    CopyFailed,
    /// The copy is not the same app (its files or signature): it was removed.
    CheckFailed,
    /// This launcher is where it belongs.
    NotMisplaced,
}

/// The `.app` bundle holding an executable at `X.app/Contents/MacOS/<name>`.
pub fn bundle_of(exe: &Path) -> Option<PathBuf> {
    let macos = exe.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let is = |p: &Path, name: &str| p.file_name().is_some_and(|n| n == name);
    let app = bundle
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("app"));
    (is(macos, "MacOS") && is(contents, "Contents") && app).then(|| bundle.to_path_buf())
}

/// Whether a bundle at `bundle` runs from a disk image or a translocated copy;
/// `read_only` is whether its volume is mounted read-only.
pub fn misplaced(bundle: &Path, read_only: bool) -> Option<Place> {
    if !bundle.is_absolute()
        || bundle
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return None;
    }
    let names: Vec<&std::ffi::OsStr> = bundle
        .components()
        .filter_map(|c| match c {
            Component::Normal(n) => Some(n),
            _ => None,
        })
        .collect();
    if names.iter().any(|n| *n == "AppTranslocation") {
        return Some(Place::Translocated);
    }
    // A read-only volume of its own: a disk image. Apps kept on an external disk
    // (writable) are where their owner wants them.
    (names.first().is_some_and(|n| *n == "Volumes") && names.len() >= 3 && read_only)
        .then_some(Place::DiskImage)
}

/// The volume a bundle under /Volumes is on: `/Volumes/<name>`.
pub fn volume_of(bundle: &Path) -> Option<PathBuf> {
    let mut parts = bundle.components();
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Component::RootDir), Some(Component::Normal(v)), Some(Component::Normal(name)))
            if v == "Volumes" =>
        {
            Some(Path::new("/Volumes").join(name))
        }
        _ => None,
    }
}

/// What to do with what «Applications» holds under the launcher's name: its bundle
/// id and version, when it holds anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plan {
    /// Nothing there: copy ours in.
    Copy,
    /// An older launcher (or one whose version cannot be read): put ours in its place.
    Replace,
    /// The same or a newer launcher: open it.
    OpenExisting,
    /// Another app: leave it.
    OtherApp,
}

pub fn plan(existing: Option<(Option<&str>, Option<&str>)>, id: &str, version: &str) -> Plan {
    let Some((their_id, their_version)) = existing else {
        return Plan::Copy;
    };
    if their_id != Some(id) {
        return Plan::OtherApp;
    }
    let parse = |v: &str| semver::Version::parse(v.trim()).ok();
    match (their_version.and_then(parse), parse(version)) {
        (Some(theirs), Some(ours)) if theirs >= ours => Plan::OpenExisting,
        _ => Plan::Replace,
    }
}

/// Whether a Mach-O program's header (`head`, its first bytes) holds code for Apple
/// silicon (arm64); `None` when it is no Mach-O program.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn macho_arm64(head: &[u8]) -> Option<bool> {
    const ARM64: u32 = 0x0100_000c;
    let word = |at: usize, big: bool| -> Option<u32> {
        let b: [u8; 4] = head.get(at..at + 4)?.try_into().ok()?;
        Some(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    match word(0, true)? {
        // A thin 64-bit program, little-endian: its CPU type follows.
        0xcffa_edfe => Some(word(4, false)? == ARM64),
        // Universal: a count, then 20 bytes for each architecture.
        0xcafe_babe => {
            let count = word(4, true)?.min(16) as usize;
            Some((0..count).any(|i| word(8 + i * 20, true) == Some(ARM64)))
        }
        _ => None,
    }
}

/// The team from `codesign -d --verbose=2`'s report; none when it is "not set".
pub fn team_in(report: &str) -> Option<&str> {
    report
        .lines()
        .find_map(|line| line.strip_prefix("TeamIdentifier="))
        .map(str::trim)
        .filter(|team| {
            !team.is_empty() && team.len() <= 20 && team.chars().all(|c| c.is_ascii_alphanumeric())
        })
}

/// Whether a launcher already in «Applications» counts as ours: when ours is signed by
/// a team, only one signed by the same team does.
pub fn same_team(ours: Option<&str>, theirs: Option<&str>) -> bool {
    ours.is_none() || ours == theirs
}

/// Whether two folders hold the same files, links and folders, byte for byte.
pub fn same_tree(a: &Path, b: &Path) -> bool {
    fn walk(a: &Path, b: &Path, budget: &mut u32) -> std::io::Result<bool> {
        let (ma, mb) = (std::fs::symlink_metadata(a)?, std::fs::symlink_metadata(b)?);
        *budget = budget.saturating_sub(1);
        if *budget == 0 {
            return Ok(false);
        }
        if ma.file_type().is_symlink() || mb.file_type().is_symlink() {
            return Ok(ma.file_type().is_symlink()
                && mb.file_type().is_symlink()
                && std::fs::read_link(a)? == std::fs::read_link(b)?);
        }
        if ma.is_dir() != mb.is_dir() {
            return Ok(false);
        }
        if ma.is_file() {
            return Ok(ma.len() == mb.len() && same_bytes(a, b)?);
        }
        let names = |dir: &Path| -> std::io::Result<Vec<std::ffi::OsString>> {
            let mut list: Vec<_> = std::fs::read_dir(dir)?
                .map(|e| e.map(|e| e.file_name()))
                .collect::<Result<_, _>>()?;
            list.sort();
            Ok(list)
        };
        let (na, nb) = (names(a)?, names(b)?);
        if na != nb {
            return Ok(false);
        }
        for name in na {
            if !walk(&a.join(&name), &b.join(&name), budget)? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    fn same_bytes(a: &Path, b: &Path) -> std::io::Result<bool> {
        use std::io::Read;
        let (mut fa, mut fb) = (std::fs::File::open(a)?, std::fs::File::open(b)?);
        let (mut ba, mut bb) = (vec![0u8; 1 << 16], vec![0u8; 1 << 16]);
        loop {
            let n = fa.read(&mut ba)?;
            if n == 0 {
                return Ok(fb.read(&mut bb[..1])? == 0);
            }
            fb.read_exact(&mut bb[..n])?;
            if ba[..n] != bb[..n] {
                return Ok(false);
            }
        }
    }
    // An app holds a few thousand entries at most.
    let mut budget = 100_000;
    walk(a, b, &mut budget).unwrap_or(false)
}

#[cfg(target_os = "macos")]
pub use mac::{move_to_applications, place};

#[cfg(not(target_os = "macos"))]
pub fn place() -> Option<Place> {
    None
}

#[cfg(target_os = "macos")]
mod mac {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};

    use super::{Moved, Place, Plan};

    const PLIST_BUDDY: &str = "/usr/libexec/PlistBuddy";
    const CODESIGN: &str = "/usr/bin/codesign";
    const DITTO: &str = "/usr/bin/ditto";
    const XATTR: &str = "/usr/bin/xattr";

    fn bundle() -> Option<PathBuf> {
        let exe = std::env::current_exe().ok()?;
        super::bundle_of(&exe)
    }

    fn read_only(path: &Path) -> bool {
        rustix::fs::statvfs(path)
            .map(|s| s.f_flag.contains(rustix::fs::StatVfsMountFlags::RDONLY))
            .unwrap_or(false)
    }

    /// Where this launcher runs from, when that is not where it belongs.
    pub fn place() -> Option<Place> {
        let bundle = bundle()?;
        super::misplaced(&bundle, read_only(&bundle))
    }

    /// The first bytes of a program: its Mach-O header, or a universal one's list.
    fn read_head(path: &Path) -> Option<Vec<u8>> {
        use std::io::Read;
        let mut head = Vec::new();
        std::fs::File::open(path)
            .ok()?
            .take(4096)
            .read_to_end(&mut head)
            .ok()?;
        Some(head)
    }

    fn plist_value(bundle: &Path, key: &str) -> Option<String> {
        let out = Command::new(PLIST_BUDDY)
            .arg("-c")
            .arg(format!("Print :{key}"))
            .arg(bundle.join("Contents/Info.plist"))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8(out.stdout).ok()?;
        let text = text.trim();
        (out.status.success() && !text.is_empty() && text.len() <= 256).then(|| text.to_owned())
    }

    fn signed(bundle: &Path) -> bool {
        Command::new(CODESIGN)
            .args(["--verify", "--deep", "--strict"])
            .arg(bundle)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// The Apple team that signed a bundle; none when it is unsigned or signed ad hoc.
    fn team(bundle: &Path) -> Option<String> {
        let out = Command::new(CODESIGN)
            .args(["-d", "--verbose=2"])
            .arg(bundle)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stderr);
        super::team_in(&text).map(str::to_owned)
    }

    /// A new name in `dir` nobody can guess before it is made.
    fn unguessable(dir: &Path, kind: &str) -> PathBuf {
        dir.join(format!(
            ".launcher-{kind}-{}.app",
            uuid::Uuid::new_v4().simple()
        ))
    }

    /// /Applications when it can be written, else ~/Applications.
    fn applications() -> Option<PathBuf> {
        let system = Path::new("/Applications");
        if rustix::fs::access(system, rustix::fs::Access::WRITE_OK).is_ok() {
            return Some(system.to_path_buf());
        }
        let home = std::env::var_os("HOME").map(PathBuf::from)?;
        let own = home.join("Applications");
        std::fs::create_dir_all(&own).ok()?;
        Some(own)
    }

    /// Copies `from` into a new folder of `dir` and checks the copy is the same app;
    /// the copy's path.
    ///
    /// Other admin accounts may write /Applications too: the folder gets a name nobody
    /// can guess and is made here, only for this user (mkdir fails on anything already
    /// there, a link included), before `ditto` writes into it.
    fn copy_checked(from: &Path, dir: &Path, id: &str, version: &str) -> Result<PathBuf, Moved> {
        use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
        let to = unguessable(dir, "move");
        if std::fs::DirBuilder::new().mode(0o700).create(&to).is_err() {
            return Err(Moved::CopyFailed);
        }
        let to = to.as_path();
        let copied = Command::new(DITTO)
            .arg(from)
            .arg(to)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if !copied {
            let _ = std::fs::remove_dir_all(to);
            return Err(Moved::CopyFailed);
        }
        // macOS ran this launcher already; its copy is not a new download. Kept, the
        // quarantine would have macOS translocate the copy too.
        let _ = Command::new(XATTR)
            .args(["-dr", "com.apple.quarantine"])
            .arg(to)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let same = super::same_tree(from, to)
            && plist_value(to, "CFBundleIdentifier").as_deref() == Some(id)
            && plist_value(to, "CFBundleShortVersionString").as_deref() == Some(version)
            && (!signed(from) || signed(to));
        // Readable by every account of the Mac, as an app in «Applications» is.
        if same && std::fs::set_permissions(to, std::fs::Permissions::from_mode(0o755)).is_ok() {
            Ok(to.to_path_buf())
        } else {
            let _ = std::fs::remove_dir_all(to);
            Err(Moved::CheckFailed)
        }
    }

    /// Puts the launcher into «Applications» (or finds it there) and has it opened
    /// once this process ends; the caller then quits.
    pub fn move_to_applications(busy: bool) -> Moved {
        let Some(bundle) = bundle() else {
            return Moved::NotMisplaced;
        };
        let Some(place) = super::misplaced(&bundle, read_only(&bundle)) else {
            return Moved::NotMisplaced;
        };
        if busy {
            return Moved::Busy;
        }
        let (Some(id), Some(version)) = (
            plist_value(&bundle, "CFBundleIdentifier"),
            plist_value(&bundle, "CFBundleShortVersionString"),
        ) else {
            return Moved::CheckFailed;
        };
        let (Some(dir), Some(name)) = (applications(), bundle.file_name()) else {
            return Moved::CopyFailed;
        };
        let dest = dir.join(name);
        let existing = std::fs::symlink_metadata(&dest).is_ok().then(|| {
            (
                plist_value(&dest, "CFBundleIdentifier"),
                plist_value(&dest, "CFBundleShortVersionString"),
            )
        });
        let mut plan = super::plan(
            existing.as_ref().map(|(i, v)| (i.as_deref(), v.as_deref())),
            &id,
            &version,
        );
        // The same version built for Intel, on an Apple silicon Mac (a copy moved over
        // from an Intel Mac): ours, which runs without Rosetta 2, takes its place.
        if plan == Plan::OpenExisting
            && cfg!(target_arch = "aarch64")
            && existing.as_ref().and_then(|(_, v)| v.as_deref()) == Some(version.as_str())
            && plist_value(&dest, "CFBundleExecutable")
                .and_then(|exe| read_head(&dest.join("Contents/MacOS").join(exe)))
                .is_some_and(|head| super::macho_arm64(&head) == Some(false))
        {
            plan = Plan::Replace;
        }
        // Signed by our team, the launcher takes only one signed by the same team for
        // itself: another bundle with our id is another app.
        if matches!(plan, Plan::OpenExisting | Plan::Replace)
            && !super::same_team(team(&bundle).as_deref(), team(&dest).as_deref())
        {
            plan = Plan::OtherApp;
        }
        let pid = std::process::id();
        match plan {
            Plan::OtherApp => return Moved::OtherApp,
            Plan::OpenExisting => {}
            Plan::Copy => {
                let fresh = match copy_checked(&bundle, &dir, &id, &version) {
                    Ok(fresh) => fresh,
                    Err(failed) => return failed,
                };
                if std::fs::rename(&fresh, &dest).is_err() {
                    let _ = std::fs::remove_dir_all(&fresh);
                    return Moved::CopyFailed;
                }
            }
            Plan::Replace => {
                let fresh = match copy_checked(&bundle, &dir, &id, &version) {
                    Ok(fresh) => fresh,
                    Err(failed) => return failed,
                };
                let old = unguessable(&dir, "old");
                if std::fs::rename(&dest, &old).is_err() {
                    let _ = std::fs::remove_dir_all(&fresh);
                    return Moved::CopyFailed;
                }
                if std::fs::rename(&fresh, &dest).is_err() {
                    let _ = std::fs::rename(&old, &dest);
                    let _ = std::fs::remove_dir_all(&fresh);
                    return Moved::CopyFailed;
                }
                let _ = std::fs::remove_dir_all(&old);
            }
        }
        let volume = match place {
            Place::DiskImage => super::volume_of(&bundle),
            Place::Translocated => None,
        };
        // Waits for this process to end (it holds the data folder's lock), opens the
        // launcher in «Applications», then ejects the image. Paths go as arguments,
        // never into the script's text.
        let script = r#"while kill -0 "$1" 2>/dev/null; do sleep 0.2; done
/usr/bin/open "$2"
if [ -n "$3" ]; then /usr/bin/hdiutil detach "$3" -quiet || true; fi"#;
        let started = Command::new("/bin/sh")
            .arg("-c")
            .arg(script)
            .arg("sh")
            .arg(pid.to_string())
            .arg(&dest)
            .arg(volume.as_deref().unwrap_or(Path::new("")))
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        if started.is_err() {
            return Moved::CopyFailed;
        }
        Moved::Opening
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bundle_is_three_folders_up_from_its_program() {
        let exe = Path::new("/Volumes/Launcher/Launcher.app/Contents/MacOS/launcher");
        assert_eq!(
            bundle_of(exe).as_deref(),
            Some(Path::new("/Volumes/Launcher/Launcher.app"))
        );
        assert_eq!(bundle_of(Path::new("/usr/bin/launcher")), None);
        assert_eq!(
            bundle_of(Path::new("/tmp/Launcher/Contents/MacOS/launcher")),
            None
        );
        assert_eq!(bundle_of(Path::new("launcher")), None);
    }

    // Paths of macOS: on Windows a path without a drive is not absolute.
    #[cfg(unix)]
    #[test]
    fn a_disk_image_or_a_translocated_copy_is_misplaced() {
        let image = Path::new("/Volumes/Launcher/Launcher.app");
        assert_eq!(misplaced(image, true), Some(Place::DiskImage));
        // An external disk the owner keeps apps on is writable: left alone.
        assert_eq!(misplaced(image, false), None);
        let moved =
            Path::new("/private/var/folders/xy/abc/T/AppTranslocation/0A1B-2C3D/d/Launcher.app");
        assert_eq!(misplaced(moved, true), Some(Place::Translocated));
        assert_eq!(
            misplaced(Path::new("/Applications/Launcher.app"), true),
            None
        );
        assert_eq!(
            misplaced(Path::new("/Users/a/Applications/Launcher.app"), false),
            None
        );
        // Not a volume of its own, not a real path.
        assert_eq!(misplaced(Path::new("/Volumes/Launcher.app"), true), None);
        assert_eq!(
            misplaced(Path::new("/Volumes/x/../Applications/Launcher.app"), true),
            None
        );
        assert_eq!(misplaced(Path::new("Volumes/x/Launcher.app"), true), None);
    }

    #[test]
    fn the_volume_is_the_folder_under_volumes() {
        assert_eq!(
            volume_of(Path::new("/Volumes/Launcher 1/Launcher.app")).as_deref(),
            Some(Path::new("/Volumes/Launcher 1"))
        );
        assert_eq!(volume_of(Path::new("/Applications/Launcher.app")), None);
        assert_eq!(volume_of(Path::new("/Volumes")), None);
    }

    #[test]
    fn what_applications_holds_decides_the_move() {
        let id = "to.fenek.launcher";
        assert_eq!(plan(None, id, "1.4.0"), Plan::Copy);
        assert_eq!(
            plan(Some((Some(id), Some("1.4.0"))), id, "1.4.0"),
            Plan::OpenExisting
        );
        assert_eq!(
            plan(Some((Some(id), Some("1.5.0"))), id, "1.4.0"),
            Plan::OpenExisting
        );
        assert_eq!(
            plan(Some((Some(id), Some("1.3.9"))), id, "1.4.0"),
            Plan::Replace
        );
        assert_eq!(
            plan(Some((Some(id), Some("1.4.0-beta.1"))), id, "1.4.0"),
            Plan::Replace
        );
        assert_eq!(plan(Some((Some(id), None)), id, "1.4.0"), Plan::Replace);
        assert_eq!(
            plan(Some((Some(id), Some("junk"))), id, "1.4.0"),
            Plan::Replace
        );
        assert_eq!(
            plan(
                Some((Some("com.other.Launcher"), Some("9.0.0"))),
                id,
                "1.4.0"
            ),
            Plan::OtherApp
        );
        assert_eq!(plan(Some((None, None)), id, "1.4.0"), Plan::OtherApp);
    }

    #[test]
    fn the_programs_architecture_from_its_header() {
        let thin = |cpu: u32| {
            let mut h = vec![0xcf, 0xfa, 0xed, 0xfe];
            h.extend(cpu.to_le_bytes());
            h
        };
        assert_eq!(macho_arm64(&thin(0x0100_000c)), Some(true));
        assert_eq!(macho_arm64(&thin(0x0100_0007)), Some(false));
        let mut fat = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2];
        for cpu in [0x0100_0007u32, 0x0100_000c] {
            fat.extend(cpu.to_be_bytes());
            fat.extend([0u8; 16]);
        }
        assert_eq!(macho_arm64(&fat), Some(true));
        assert_eq!(macho_arm64(&fat[..28]), Some(false));
        assert_eq!(macho_arm64(b"#!/bin/sh\n"), None);
        assert_eq!(macho_arm64(&[]), None);
    }

    #[test]
    fn a_signed_launcher_takes_only_one_of_its_own_team() {
        let report = "Executable=/x\nIdentifier=to.fenek.launcher\nTeamIdentifier=AB12CD34EF\n";
        assert_eq!(team_in(report), Some("AB12CD34EF"));
        assert_eq!(team_in("Signature=adhoc\nTeamIdentifier=not set\n"), None);
        assert_eq!(team_in("code object is not signed at all"), None);
        assert_eq!(team_in("TeamIdentifier=../../x\n"), None);
        assert!(same_team(Some("AB12CD34EF"), Some("AB12CD34EF")));
        assert!(!same_team(Some("AB12CD34EF"), Some("ZZ99")));
        assert!(!same_team(Some("AB12CD34EF"), None));
        // Unsigned or ad hoc (no Developer ID yet): the bundle id and version decide.
        assert!(same_team(None, None));
        assert!(same_team(None, Some("AB12CD34EF")));
    }

    #[test]
    fn a_copy_is_the_same_tree_byte_for_byte() {
        let root = tempfile::tempdir().unwrap();
        let make = |name: &str| {
            let dir = root.path().join(name);
            std::fs::create_dir_all(dir.join("Contents/MacOS")).unwrap();
            std::fs::write(dir.join("Contents/MacOS/launcher"), b"program").unwrap();
            std::fs::write(dir.join("Contents/Info.plist"), b"<plist/>").unwrap();
            #[cfg(unix)]
            std::os::unix::fs::symlink("MacOS/launcher", dir.join("Contents/link")).unwrap();
            dir
        };
        let (a, b) = (make("a.app"), make("b.app"));
        assert!(same_tree(&a, &b));
        std::fs::write(b.join("Contents/MacOS/launcher"), b"progran").unwrap();
        assert!(!same_tree(&a, &b));
        std::fs::write(b.join("Contents/MacOS/launcher"), b"program").unwrap();
        std::fs::write(b.join("Contents/extra"), b"").unwrap();
        assert!(!same_tree(&a, &b));
        std::fs::remove_file(b.join("Contents/extra")).unwrap();
        assert!(same_tree(&a, &b));
        std::fs::write(b.join("Contents/MacOS/launcher"), b"programs").unwrap();
        assert!(!same_tree(&a, &b));
        assert!(!same_tree(&a, &root.path().join("missing.app")));
    }
}
