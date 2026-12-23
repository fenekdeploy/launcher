//! Folder paths as Windows takes them, checked as text so the rules are tested on
//! every system.
//!
//! The installer accepts only folders on a lettered drive (`D:\Games\Fenek`): no
//! network shares, no `\\?\` paths, no drive roots, no names Windows reserves, and
//! nothing longer than [`MAX_LEN`], so the launcher's own files stay well inside
//! the old 260-character limit that some games and Java tools still have.

/// Longest folder path accepted, in characters.
pub const MAX_LEN: usize = 150;

/// Why a folder cannot be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PathProblem {
    /// Not a full path on a lettered drive.
    NotAbsolute,
    /// A network share or a `\\?\` path.
    Network,
    /// The root of a drive, such as `D:\`.
    DriveRoot,
    /// Longer than [`MAX_LEN`].
    TooLong,
    /// A name Windows refuses or reserves, `.` or `..`, or a forbidden character.
    BadName,
    /// A folder of Windows or of the user that must not become the launcher's.
    SystemFolder,
    /// The player cannot write there, and it is no folder the installer asks an
    /// administrator for (`admin`).
    Locked,
    /// Java can't read the path (`data_place::java_path_problem`): letters the system's
    /// code page lacks, or a `!`; for the data folder only.
    JavaLetters,
}

/// Names Windows reserves for devices, with or without an extension.
const RESERVED: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

fn bad_component(name: &str) -> bool {
    if name == "." || name == ".." || name.chars().count() > 255 {
        return true;
    }
    if name.ends_with(' ') || name.ends_with('.') || name.starts_with(' ') {
        return true;
    }
    if name
        .chars()
        .any(|c| (c as u32) < 32 || matches!(c, '<' | '>' | ':' | '"' | '|' | '?' | '*'))
    {
        return true;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_lowercase();
    RESERVED.contains(&stem.as_str())
}

/// The folder in its one written form: `X:\name\name`, the drive letter in capitals,
/// `/` read as `\`, no doubled or trailing separators.
pub fn normalize(input: &str) -> Result<String, PathProblem> {
    normalize_up_to(input, MAX_LEN)
}

/// [`normalize`] with another longest length: for folders the installer did not
/// choose, such as the one the launcher moved its data to.
pub fn normalize_up_to(input: &str, max_len: usize) -> Result<String, PathProblem> {
    let text = input.trim().replace('/', "\\");
    if text.starts_with("\\\\") {
        return Err(PathProblem::Network);
    }
    let mut chars = text.chars();
    let (Some(drive), Some(':'), Some('\\')) = (chars.next(), chars.next(), chars.next()) else {
        return Err(PathProblem::NotAbsolute);
    };
    if !drive.is_ascii_alphabetic() {
        return Err(PathProblem::NotAbsolute);
    }
    let rest: &str = chars.as_str();
    let parts: Vec<&str> = rest.split('\\').filter(|p| !p.is_empty()).collect();
    if parts.is_empty() {
        return Err(PathProblem::DriveRoot);
    }
    if parts.iter().any(|p| bad_component(p)) {
        return Err(PathProblem::BadName);
    }
    let path = format!("{}:\\{}", drive.to_ascii_uppercase(), parts.join("\\"));
    if path.chars().count() > max_len {
        return Err(PathProblem::TooLong);
    }
    Ok(path)
}

/// The same folder, as Windows compares names (without regard to case).
pub fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// `child` is `parent` or inside it. Both are normalized.
pub fn within(child: &str, parent: &str) -> bool {
    let (child, parent) = (child.to_lowercase(), parent.to_lowercase());
    child == parent
        || child
            .strip_prefix(&parent)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// `base\name`.
pub fn join(base: &str, name: &str) -> String {
    format!("{}\\{}", base.trim_end_matches('\\'), name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_folders_on_lettered_drives() {
        assert_eq!(normalize(r"d:\Games\Fenek").unwrap(), r"D:\Games\Fenek");
        assert_eq!(
            normalize(r" C:/Users//Alex\AppData\ ").unwrap(),
            r"C:\Users\Alex\AppData"
        );
        assert_eq!(
            normalize(r"C:\Program Files\Fenek Launcher\").unwrap(),
            r"C:\Program Files\Fenek Launcher"
        );
        assert_eq!(
            normalize(r"E:\Игры\Майнкрафт").unwrap(),
            r"E:\Игры\Майнкрафт"
        );
        assert_eq!(normalize(r"C:\a.b\c d").unwrap(), r"C:\a.b\c d");
    }

    #[test]
    fn refuses_what_is_not_a_plain_local_folder() {
        assert_eq!(normalize(r"\\server\share\x"), Err(PathProblem::Network));
        assert_eq!(normalize(r"\\?\C:\x"), Err(PathProblem::Network));
        assert_eq!(normalize(r"//server/share"), Err(PathProblem::Network));
        assert_eq!(normalize(r"Games\Fenek"), Err(PathProblem::NotAbsolute));
        assert_eq!(normalize(r"C:Games"), Err(PathProblem::NotAbsolute));
        assert_eq!(normalize(r"1:\x"), Err(PathProblem::NotAbsolute));
        assert_eq!(normalize(""), Err(PathProblem::NotAbsolute));
        assert_eq!(normalize(r"C:\"), Err(PathProblem::DriveRoot));
        assert_eq!(normalize(r"C:\\\"), Err(PathProblem::DriveRoot));
    }

    #[test]
    fn refuses_names_windows_does_not_take() {
        for bad in [
            r"C:\a\..\Windows",
            r"C:\.\x",
            r"C:\con",
            r"C:\x\NUL.txt",
            r"C:\x\com1",
            r"C:\x\LPT9 ",
            r"C:\x\ends.",
            r"C:\x\ends \y",
            r"C:\x\ends.\y",
            r"C:\x\a:b",
            r"C:\x\a*b",
            r"C:\x\a?b",
            r#"C:\x\a"b"#,
            r"C:\x\a<b>",
            r"C:\x\a|b",
            "C:\\x\\a\u{7}b",
        ] {
            assert_eq!(normalize(bad), Err(PathProblem::BadName), "{bad}");
        }
        assert!(
            normalize(r"C:\console\conference").is_ok(),
            "only whole names are reserved"
        );
    }

    #[test]
    fn long_paths_are_refused() {
        let long = format!(r"C:\{}", "a".repeat(MAX_LEN));
        assert_eq!(normalize(&long), Err(PathProblem::TooLong));
        let fits = format!(r"C:\{}", "a".repeat(MAX_LEN - 3));
        assert!(normalize(&fits).is_ok());
    }

    #[test]
    fn compares_like_windows() {
        assert!(same(r"C:\Users\Alex", r"c:\users\ALEX"));
        assert!(within(r"C:\Windows\System32", r"c:\windows"));
        assert!(within(r"C:\Windows", r"C:\Windows"));
        assert!(!within(r"C:\WindowsApps", r"C:\Windows"));
        assert!(!within(r"C:\Win", r"C:\Windows"));
        assert_eq!(join(r"C:\a\", "b"), r"C:\a\b");
    }
}
