//! What the installer leaves for the launcher: the player's choices, and
//! the folder for games, mods and worlds.
//!
//! Both files go into the launcher's per-user configuration directory
//! (`%LOCALAPPDATA%\FenekData`): [`CHOICES_FILE`] is read once at the launcher's first
//! start and removed (`src-tauri/src/setup_choices.rs`); [`POINTER_FILE`] is the
//! data folder's pointer that Settings → General writes too.

use std::fs;
use std::io::{self, Write};
use std::path::Path;

use serde_json::json;

/// Read once by the launcher (`setup_choices::FILE`).
pub const CHOICES_FILE: &str = "install-choices.json";
/// The data folder's pointer (`location::POINTER_FILE`).
pub const POINTER_FILE: &str = "data-location.json";
/// Both files' schema.
const SCHEMA: u64 = 1;
/// The launcher's value in the player's `Run` key (`autostart::RUN_VALUE`).
pub const RUN_VALUE: &str = "FenekLauncher";

/// What the `Run` value starts: the launcher into the tray, in the very words the
/// launcher writes (`autostart::run_command`), so it knows the value as its own
/// and its Settings can turn it off. `None` for a path the registry would not
/// read back as one.
pub fn run_command(program_dir: &str) -> Option<String> {
    let exe = crate::winpath::join(program_dir, crate::plan::LAUNCHER_EXE);
    let plain = exe.len() <= 1024
        && !exe
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '%'));
    plain.then(|| format!("\"{exe}\" --background"))
}

/// The choices file, or nothing when there is nothing to say. Statistics are only
/// ever written as off, the start with Windows only as on: the
/// launcher keeps its own setting otherwise. `creator` is the code in the
/// installer's file name (`creator.rs`), `link` a short link's code there and `invite`
/// a friend's.
pub fn choices_json(
    language: Option<&str>,
    stats_off: bool,
    autostart: bool,
    creator: Option<&str>,
    link: Option<&str>,
    invite: Option<&str>,
) -> Option<String> {
    let words = [language, creator, link, invite];
    if words.iter().all(Option::is_none) && !stats_off && !autostart {
        return None;
    }
    let mut value = json!({ "schemaVersion": SCHEMA });
    if let Some(language) = language {
        value["language"] = json!(language);
    }
    if stats_off {
        value["stats"] = json!(false);
    }
    if autostart {
        value["autostart"] = json!(true);
    }
    if let Some(creator) = creator {
        value["creator"] = json!(creator);
    }
    if let Some(link) = link {
        value["link"] = json!(link);
    }
    if let Some(invite) = invite {
        value["invite"] = json!(invite);
    }
    Some(value.to_string())
}

/// Every place an install leaves its choices for the launcher installed in `program`:
/// the per-user configuration folder, and beside the program for a portable one. What
/// is read before an install or a removal reads both, so an earlier install's "off"
/// counts whichever mode it was.
pub fn places(program: &str, config: &str) -> [std::path::PathBuf; 2] {
    [config.into(), program.into()]
}

/// The choices file to write over `old` (an earlier install's the launcher has not
/// read yet): the new one's words, and what the old one chose that only ever goes
/// one way (statistics off, start with Windows on) and that the new one does not say,
/// and the old one's creator, link and invite when the new one has none. A file that is not
/// the schema's is replaced.
pub fn merge(old: Option<&str>, new: &str) -> String {
    let Some(old) = old
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
        .filter(|v| v.get("schemaVersion") == Some(&json!(SCHEMA)))
    else {
        return new.to_owned();
    };
    let Ok(mut value) = serde_json::from_str::<serde_json::Value>(new) else {
        return new.to_owned();
    };
    let keep = [("stats", json!(false)), ("autostart", json!(true))];
    for (key, one_way) in keep {
        if old.get(key) == Some(&one_way) {
            value[key] = one_way;
        }
    }
    for key in ["creator", "link", "invite", "language"] {
        if value.get(key).is_none()
            && let Some(kept) = old.get(key).filter(|v| v.is_string())
        {
            value[key] = kept.clone();
        }
    }
    value.to_string()
}

/// The pointer naming the data folder.
pub fn pointer_json(path: &str) -> String {
    json!({ "schemaVersion": SCHEMA, "path": path }).to_string()
}

/// Writes `name` in `dir` whole or not at all: a temporary file beside it, then a
/// rename over it.
pub fn write_atomic(dir: &Path, name: &str, contents: &str) -> io::Result<()> {
    use std::time::{SystemTime, UNIX_EPOCH};
    fs::create_dir_all(dir)?;
    // A new file of a name no one could guess beforehand, never one already there (a
    // link planted under the name would be followed).
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let mut made = None;
    for attempt in 0..16u32 {
        let temp = dir.join(format!(
            ".{name}.{}.{stamp:x}.{attempt}.tmp",
            std::process::id()
        ));
        match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
        {
            Ok(file) => {
                made = Some((temp, file));
                break;
            }
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    let (temp, mut file) = made.ok_or_else(|| io::Error::from(io::ErrorKind::AlreadyExists))?;
    let result = (|| {
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temp, dir.join(name))
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn a_link_planted_beside_the_file_is_never_written_through() {
        let dir = std::env::temp_dir().join(format!("choices-link-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let victim = dir.join("victim.txt");
        fs::write(&victim, "keep").unwrap();
        // The old temporary name, and every name of this second's attempts, as links.
        std::os::unix::fs::symlink(
            &victim,
            dir.join(format!(".c.json.{}.tmp", std::process::id())),
        )
        .unwrap();
        write_atomic(&dir, "c.json", "{}").unwrap();
        assert_eq!(fs::read_to_string(&victim).unwrap(), "keep");
        assert_eq!(fs::read_to_string(dir.join("c.json")).unwrap(), "{}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn says_only_what_was_chosen() {
        assert_eq!(choices_json(None, false, false, None, None, None), None);
        assert_eq!(
            choices_json(Some("ru"), false, false, None, None, None).unwrap(),
            r#"{"language":"ru","schemaVersion":1}"#
        );
        assert_eq!(
            choices_json(None, true, false, None, None, None).unwrap(),
            r#"{"schemaVersion":1,"stats":false}"#
        );
        assert_eq!(
            choices_json(None, false, false, Some("abc2345"), None, None).unwrap(),
            r#"{"creator":"abc2345","schemaVersion":1}"#
        );
        assert_eq!(
            choices_json(None, false, false, None, Some("tt2"), None).unwrap(),
            r#"{"link":"tt2","schemaVersion":1}"#
        );
        assert_eq!(
            choices_json(None, false, false, None, None, Some("k7qm3xrp")).unwrap(),
            r#"{"invite":"k7qm3xrp","schemaVersion":1}"#
        );
        assert_eq!(
            choices_json(None, false, true, None, None, None).unwrap(),
            r#"{"autostart":true,"schemaVersion":1}"#
        );
    }

    #[test]
    fn the_start_with_windows_is_what_the_launcher_writes() {
        assert_eq!(
            run_command(r"C:\Users\Alex\AppData\Local\Launcher").unwrap(),
            r#""C:\Users\Alex\AppData\Local\Launcher\launcher.exe" --background"#
        );
        assert_eq!(run_command(r"D:\100%\Launcher"), None);
        // The launcher's side: the same value name, argument and quoting.
        let launcher = include_str!("../../../src-tauri/src/autostart.rs");
        assert!(launcher.contains(&format!("const RUN_VALUE: &str = \"{RUN_VALUE}\";")));
        assert!(launcher.contains(r#"pub const BACKGROUND: &str = "--background";"#));
        assert!(launcher.contains(r#"format!("\"{text}\" {BACKGROUND}")"#));
    }

    #[test]
    fn a_second_install_keeps_what_the_first_chose_one_way() {
        let first = choices_json(None, true, true, Some("abc2345"), None, None).unwrap();
        let second = choices_json(Some("ru"), false, false, None, None, None).unwrap();
        let merged: serde_json::Value =
            serde_json::from_str(&merge(Some(&first), &second)).unwrap();
        assert_eq!(merged["stats"], false);
        assert_eq!(merged["autostart"], true);
        assert_eq!(merged["language"], "ru");
        assert_eq!(merged["creator"], "abc2345");
        assert_eq!(merged["schemaVersion"], 1);
        // The new language wins over the old one.
        let old = choices_json(Some("de"), false, false, None, None, None).unwrap();
        let v: serde_json::Value = serde_json::from_str(&merge(Some(&old), &second)).unwrap();
        assert_eq!(v["language"], "ru");
        // Nothing to keep, or not the schema's: the new file as it is.
        assert_eq!(merge(None, &second), second);
        assert_eq!(merge(Some("garbage"), &second), second);
        assert_eq!(
            merge(Some(r#"{"schemaVersion":2,"stats":false}"#), &second),
            second
        );
        // The old one never turns statistics on.
        let off = choices_json(None, true, false, None, None, None).unwrap();
        let on = r#"{"schemaVersion":1,"stats":true}"#;
        let v: serde_json::Value = serde_json::from_str(&merge(Some(on), &off)).unwrap();
        assert_eq!(v["stats"], false);
    }

    #[test]
    fn the_pointer_keeps_backslashes() {
        let text = pointer_json(r#"D:\Games\Fenek"#);
        let back: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(back["path"], r"D:\Games\Fenek");
        assert_eq!(back["schemaVersion"], 1);
    }

    #[test]
    fn writes_whole_files_and_replaces_old_ones() {
        let dir = std::env::temp_dir().join(format!("setup-choices-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        write_atomic(&dir.join("FenekData"), CHOICES_FILE, "one").unwrap();
        write_atomic(&dir.join("FenekData"), CHOICES_FILE, "two").unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("FenekData").join(CHOICES_FILE)).unwrap(),
            "two"
        );
        let left: Vec<_> = fs::read_dir(dir.join("FenekData")).unwrap().collect();
        assert_eq!(left.len(), 1, "no temporary file stays");
        fs::remove_dir_all(dir).unwrap();
    }
}
