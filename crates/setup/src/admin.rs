//! Folders only an administrator may create, such as Program Files.
//!
//! The installer runs as the player. When a chosen folder cannot be made by them,
//! the install button carries Windows' shield, and pressing it starts this same
//! program elevated with `--prepare-folder=<folder>` (once per folder, at most two)
//! and `--grant=<the player's SID>`. That run only makes each folder and gives the
//! player the right to change it, inherited by everything inside; the install then
//! goes on as the player, and later updates need no permission again.
//!
//! An administrator's yes must not hand the player more than our own folder, so the
//! run makes only new folders directly inside a Program Files folder (where the
//! player cannot put a link or a folder of their own first; deeper, a missing folder
//! inside another program's own folder could be one that program loads code from),
//! named as the launcher's own (a folder under any other name there could be one a
//! later install or a leftover service runs from: the launcher then goes into its
//! `FenekLauncher` subfolder, and the new folder above it stays the administrator's),
//! that hold no folder named in `PATH` (a missing one there would let the player
//! plant programs others run), however that entry is spelled. Elsewhere a folder the
//! player cannot write is refused. These are the rules, the same on every
//! system so they are tested everywhere; `elevate` does the Windows part.

use crate::plan::{PRODUCT_DIR, SUBFOLDER};
use crate::winpath::{self, PathProblem};

/// The program's folder and the games' folder.
pub const MAX_FOLDERS: usize = 2;
/// A user's SID as text: `S-1-`, two short parts and four of at most 10 digits.
const MAX_SID: usize = 64;

/// What the elevated run is asked to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepare {
    /// The player's SID, as `S-1-5-21-…`.
    pub grant: String,
    pub folders: Vec<String>,
}

/// A user account's SID: `S-1-5-21-<a>-<b>-<c>-<RID>` with a RID of 1000 or more (a
/// local or domain account) or 500 (the built-in Administrator, which under admin
/// approval mode also installs through UAC and is an administrator already), or `S-1-12-1-<a>-<b>-<c>-<d>` (Microsoft Entra ID). Never
/// a group or a built-in account such as Everyone (`S-1-1-0`), Users (`S-1-5-32-545`)
/// or SYSTEM: an administrator's yes must not hand the folder to everybody.
pub fn valid_sid(text: &str) -> bool {
    if text.len() > MAX_SID {
        return false;
    }
    let Some(rest) = text.strip_prefix("S-1-") else {
        return false;
    };
    let parts: Vec<&str> = rest.split('-').collect();
    let numbers: Option<Vec<u32>> = parts
        .iter()
        .map(|p| {
            (!p.is_empty() && p.len() <= 10 && p.bytes().all(|b| b.is_ascii_digit()))
                .then(|| p.parse().ok())
                .flatten()
        })
        .collect();
    match numbers.as_deref() {
        Some([5, 21, _, _, _, rid]) => *rid == 500 || *rid >= 1000,
        Some([12, 1, _, _, _, _]) => true,
        _ => false,
    }
}

/// How the player can have a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// They can make it, or write in it.
    Own,
    /// Windows asks an administrator once (`may_prepare`).
    Admin,
    /// Neither: another folder must be chosen.
    Locked,
}

/// Where the elevated run may make folders, and where it must not.
#[derive(Debug, Clone, Default)]
pub struct Places {
    pub windir: String,
    /// The Program Files folders (64-bit and 32-bit), normalized.
    pub program_files: Vec<String>,
    /// The folders of `PATH`, normalized; entries with `.` or `..` resolved and long
    /// ones kept whole (Windows still runs programs from them), entries that name no
    /// folder on a lettered drive left out.
    pub path: Vec<String>,
}

impl Places {
    /// `PATH` as Windows keeps it: `;` between folders, maybe quoted.
    pub fn path_from(text: &str) -> Vec<String> {
        text.split(';')
            .map(|e| e.trim().trim_matches('"').trim())
            .filter(|e| !e.is_empty())
            .filter_map(|e| winpath::normalize(e).ok().or_else(|| resolved(e)))
            .collect()
    }
}

/// A `PATH` entry `normalize` refuses, the way Windows reads it: `.` and `..`
/// resolved, any length. `None` when it is no folder on a lettered drive.
fn resolved(entry: &str) -> Option<String> {
    let text = entry.replace('/', "\\");
    let (drive, rest) = text.split_once(":\\")?;
    let drive = drive
        .chars()
        .next()
        .filter(|d| drive.len() == 1 && d.is_ascii_alphabetic())?;
    let mut parts: Vec<&str> = Vec::new();
    for part in rest.split('\\') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            // Windows drops trailing dots and spaces from a name.
            name => match name.trim_end_matches([' ', '.']) {
                "" => {}
                name => parts.push(name),
            },
        }
    }
    (!parts.is_empty()).then(|| format!("{}:\\{}", drive.to_ascii_uppercase(), parts.join("\\")))
}

/// `entry`, a `PATH` folder that may use 8.3 short names (`C:\PROGRA~1\FENEK~1`),
/// could be `folder` or inside it once `folder` is made: `folder`'s last name is the
/// one new name, so its short form is not known yet, and any short name that could
/// be it counts.
fn short_within(entry: &str, folder: &str, root: &str) -> bool {
    let entry: Vec<String> = entry.split('\\').map(str::to_uppercase).collect();
    let root: Vec<String> = root.split('\\').map(str::to_uppercase).collect();
    let Some(name) = folder.rsplit('\\').next() else {
        return false;
    };
    if entry.len() <= root.len() {
        return false;
    }
    let same_root = entry[..root.len()]
        .iter()
        .zip(&root)
        .all(|(e, r)| e == r || e.contains('~') && short_of(r, e));
    same_root && (entry[root.len()] == name.to_uppercase() || short_of(name, &entry[root.len()]))
}

/// `short` (upper case) could be Windows' 8.3 name of `long`: up to six of its
/// letters and digits, `~` and a number, maybe its extension.
fn short_of(long: &str, short: &str) -> bool {
    let Some((stem, tail)) = short.split_once('~') else {
        return false;
    };
    let number = tail.split('.').next().unwrap_or("");
    if stem.is_empty() || number.is_empty() || !number.bytes().all(|b| b.is_ascii_digit()) {
        return false;
    }
    let letters: String = long
        .split('.')
        .next()
        .unwrap_or(long)
        .chars()
        .filter(|c| !matches!(c, ' ' | '.'))
        .flat_map(char::to_uppercase)
        .collect();
    letters.starts_with(stem)
}

/// Why an elevated run refuses its folders.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Count,
    Path(PathProblem),
    /// Inside the Windows folder.
    System,
    /// Not inside a Program Files folder.
    Outside,
    /// Directly in Program Files under a name that is not the launcher's.
    Name,
    /// It is, or holds, a folder of `PATH`.
    OnPath,
    /// One inside the other, or the same twice.
    Overlap,
}

/// Whether `name` is one of the launcher's own folder names, the only ones the elevated
/// run makes directly in Program Files.
pub fn own_name(name: &str) -> bool {
    name.eq_ignore_ascii_case(SUBFOLDER) || name.eq_ignore_ascii_case(PRODUCT_DIR)
}

/// The Program Files folder `dir` lies directly in, if it does.
fn root_of<'a>(dir: &str, places: &'a Places) -> Option<&'a String> {
    places.program_files.iter().find(|p| winpath::same(dir, p))
}

/// The folder the elevated run makes first, with no rights for the player, when
/// `folder` (normalized) is the launcher's subfolder of a new folder in Program Files.
pub fn parent_to_make(folder: &str, places: &Places) -> Option<String> {
    let (parent, name) = folder.rsplit_once('\\')?;
    let (grand, _) = parent.rsplit_once('\\')?;
    (name.eq_ignore_ascii_case(SUBFOLDER)
        && root_of(parent, places).is_none()
        && root_of(grand, places).is_some())
    .then(|| parent.to_owned())
}

/// Whether the elevated run may make `folder` (normalized): a folder named as the
/// launcher's directly in Program Files, or the launcher's subfolder of a new folder
/// there. Whether it exists yet is for the caller to know.
pub fn may_prepare(folder: &str, places: &Places) -> Result<(), Refused> {
    if winpath::within(folder, &places.windir) {
        return Err(Refused::System);
    }
    let (parent, name) = folder.rsplit_once('\\').unwrap_or(("", folder));
    // The folder made directly in Program Files: this one, or its new parent.
    let (top, root) = if let Some(root) = root_of(parent, places) {
        if !own_name(name) {
            return Err(Refused::Name);
        }
        (folder.to_owned(), root)
    } else {
        let Some(top) = parent_to_make(folder, places) else {
            return Err(Refused::Outside);
        };
        let grand = top.rsplit_once('\\').map_or("", |(g, _)| g);
        let Some(root) = root_of(grand, places) else {
            return Err(Refused::Outside);
        };
        (top, root)
    };
    if places
        .path
        .iter()
        .any(|e| winpath::within(e, &top) || e.contains('~') && short_within(e, &top, root))
    {
        return Err(Refused::OnPath);
    }
    Ok(())
}

/// The folders as the elevated run takes them: normalized, one or two, neither
/// inside the other, each one `may_prepare` allows.
pub fn checked_folders(folders: &[String], places: &Places) -> Result<Vec<String>, Refused> {
    if folders.is_empty() || folders.len() > MAX_FOLDERS {
        return Err(Refused::Count);
    }
    let mut out = Vec::new();
    for folder in folders {
        let path = winpath::normalize(folder).map_err(Refused::Path)?;
        may_prepare(&path, places)?;
        if out
            .iter()
            .any(|o: &String| winpath::within(o, &path) || winpath::within(&path, o))
        {
            return Err(Refused::Overlap);
        }
        out.push(path);
    }
    Ok(out)
}

/// The elevated run's arguments, each one quoted: a normalized path has no quote
/// and ends without a backslash, so the quotes cannot be escaped.
pub fn arguments(prepare: &Prepare) -> String {
    let mut out: Vec<String> = prepare
        .folders
        .iter()
        .map(|f| format!("\"--prepare-folder={f}\""))
        .collect();
    out.push(format!("\"--grant={}\"", prepare.grant));
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn places() -> Places {
        Places {
            windir: r"C:\Windows".into(),
            program_files: vec![r"C:\Program Files".into(), r"C:\Program Files (x86)".into()],
            path: Places::path_from(
                r#"C:\Windows\system32;;"C:\Program Files\Tool\bin";C:\Program Files\Gone\bin;%X%;relative"#,
            ),
        }
    }

    #[test]
    fn only_user_accounts_get_a_folder() {
        assert!(valid_sid("S-1-5-21-1004336348-1177238915-682003330-1001"));
        assert!(valid_sid("S-1-5-21-1004336348-1177238915-682003330-500"));
        assert!(valid_sid(
            "S-1-12-1-1234567890-1234567890-1234567890-1234567890"
        ));
        for junk in [
            "",
            "S-1-5",
            "S-1-",
            "S-1-5-",
            "S-1-5--21",
            "S-2-5-21",
            "s-1-5-21",
            "S-1-5-21-1 ",
            "S-1-5-21-x",
            "S-1-5-21-\"",
            "S-1-5-21-1\" --prepare-folder=C:\\",
            "S-1-1-1-1-1-1-1-1-1-1-1-1-1-1-1-1-1-1",
            // Groups and built-in accounts.
            "S-1-1-0",
            "S-1-5-11",
            "S-1-5-18",
            "S-1-5-32-545",
            "S-1-5-21-1004336348-1177238915-682003330-501",
            "S-1-5-21-1004336348-1177238915-682003330-513",
            "S-1-5-21-1004336348-1177238915-682003330",
            "S-1-5-21-1-2-3-4-1001",
            "S-1-5-21-1-2-3-4294967296",
            "S-1-12-1-1-2-3",
            "S-1-12-2-1-2-3-4",
            "S-1-5-21-+1-2-3-1001",
        ] {
            assert!(!valid_sid(junk), "{junk:?}");
        }
    }

    #[test]
    fn only_one_or_two_new_folders_in_program_files_off_path() {
        let f = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            checked_folders(&f(&[r"c:/Program Files\Fenek Launcher\"]), &places()),
            Ok(vec![r"C:\Program Files\Fenek Launcher".to_owned()])
        );
        assert_eq!(checked_folders(&[], &places()), Err(Refused::Count));
        assert_eq!(
            checked_folders(&f(&[r"C:\a", r"C:\b", r"C:\c"]), &places()),
            Err(Refused::Count)
        );
        assert_eq!(
            checked_folders(&f(&[r"C:\Windows\System32\x"]), &places()),
            Err(Refused::System)
        );
        assert_eq!(
            checked_folders(
                &f(&[r"C:\Program Files (x86)\Fenek Launcher", r"D:\Games"]),
                &places()
            ),
            Err(Refused::Outside)
        );
        // Program Files itself is not ours to hand over.
        assert_eq!(
            checked_folders(&f(&[r"C:\Program Files"]), &places()),
            Err(Refused::Outside)
        );
        assert_eq!(
            checked_folders(&f(&[r"C:\Program Files\Gone\FenekLauncher"]), &places()),
            Err(Refused::OnPath)
        );
        assert_eq!(
            checked_folders(&f(&[r"C:\Program Files\tool\FenekLauncher"]), &places()),
            Err(Refused::OnPath)
        );
        // Another name directly in Program Files is not the launcher's to take: the
        // launcher goes into its subfolder, and only that one is the player's.
        assert_eq!(
            checked_folders(&f(&[r"C:\Program Files\Tool2"]), &places()),
            Err(Refused::Name)
        );
        assert_eq!(
            checked_folders(&f(&[r"C:\Program Files\Tool2\FenekLauncher"]), &places()),
            Ok(f(&[r"C:\Program Files\Tool2\FenekLauncher"]))
        );
        assert_eq!(
            parent_to_make(r"C:\Program Files\Tool2\FenekLauncher", &places()),
            Some(r"C:\Program Files\Tool2".to_owned())
        );
        assert_eq!(
            parent_to_make(r"C:\Program Files\FenekLauncher", &places()),
            None
        );
        assert_eq!(
            checked_folders(&f(&[r"C:\Program Files\fenek launcher"]), &places()),
            Ok(f(&[r"C:\Program Files\fenek launcher"]))
        );
        assert_eq!(
            checked_folders(&f(&[r"C:\Program Files\Tool2\Other"]), &places()),
            Err(Refused::Outside)
        );
        assert_eq!(
            checked_folders(
                &f(&[
                    r"C:\Program Files\FenekLauncher",
                    r"C:\Program Files\FenekLauncher\B"
                ]),
                &places()
            ),
            Err(Refused::Outside)
        );
        assert_eq!(
            checked_folders(
                &f(&[
                    r"C:\Program Files\FenekLauncher",
                    r"c:\program files\fenekLauncher"
                ]),
                &places()
            ),
            Err(Refused::Overlap)
        );
        for junk in [
            r"\\server\share\x",
            r"relative\x",
            "C:\\a\"b",
            r"C:\",
            r"C:\a\..\..\b",
        ] {
            assert!(
                matches!(
                    checked_folders(&f(&[junk]), &places()),
                    Err(Refused::Path(_))
                ),
                "{junk:?}"
            );
        }
    }

    #[test]
    fn only_a_folder_directly_in_program_files_however_path_spells_it() {
        let f = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        // Inside another program's folder, a missing folder may be one it loads from.
        for deep in [
            r"C:\Program Files\Vendor\plugins",
            r"C:\Program Files\Common Files\Vendor\plugins\x",
            r"C:\Program Files (x86)\Fenek Launcher\x",
        ] {
            assert_eq!(
                checked_folders(&f(&[deep]), &places()),
                Err(Refused::Outside),
                "{deep}"
            );
        }
        let long = format!(r"C:\Program Files\Long\{}", "x".repeat(160));
        let with = |path: &str| Places {
            path: Places::path_from(path),
            ..places()
        };
        for (path, folder) in [
            (
                r"C:\Program Files\Other\..\Fenek Launcher\bin",
                r"C:\Program Files\Fenek Launcher",
            ),
            (
                r"C:\Program Files\.\Planted.\bin",
                r"C:\Program Files\Planted\FenekLauncher",
            ),
            (long.as_str(), r"C:\Program Files\Long\FenekLauncher"),
            (
                r"C:\PROGRA~1\FENEK~1\bin",
                r"C:\Program Files\Fenek Launcher",
            ),
            (
                r"c:\progra~2\fenek~2",
                r"C:\Program Files (x86)\Fenek Launcher",
            ),
            (
                r"C:\Program Files\PLANTE~1.EXE",
                r"C:\Program Files\Planted.exe\FenekLauncher",
            ),
        ] {
            assert_eq!(
                checked_folders(&f(&[folder]), &with(path)),
                Err(Refused::OnPath),
                "{path}"
            );
        }
        // Short names of other folders, and folders beside it, stay allowed.
        for path in [
            r"C:\PROGRA~1\OTHERA~1\bin",
            r"C:\Program Files\Fenek\bin",
            r"C:\Program Files\Fenek Launcher2\bin",
            r"C:\PROGRA~1\SF~X\bin",
            r"D:\FENEK~1",
        ] {
            assert_eq!(
                checked_folders(&f(&[r"C:\Program Files\Fenek Launcher"]), &with(path)),
                Ok(f(&[r"C:\Program Files\Fenek Launcher"])),
                "{path}"
            );
        }
    }

    #[test]
    fn the_arguments_quote_each_value() {
        let p = Prepare {
            grant: "S-1-5-21-1-2-3-1001".into(),
            folders: vec![
                r"C:\Program Files\Fenek Launcher".into(),
                r"D:\Games".into(),
            ],
        };
        assert_eq!(
            arguments(&p),
            r#""--prepare-folder=C:\Program Files\Fenek Launcher" "--prepare-folder=D:\Games" "--grant=S-1-5-21-1-2-3-1001""#
        );
    }
}
