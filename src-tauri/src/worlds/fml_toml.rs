//! NeoForge's `config/fml.toml` on a world server of NeoForge 21.0 (Minecraft
//! 1.21), which keeps the config file watcher off.
//!
//! NeoForge 21.0 watches its config files with night-config 3.8.0. Once one of
//! them changes while the server runs (NeoForge writes them itself as it
//! starts, and a player may edit one), the watcher's delayed reload gets a
//! thread of its own that is not a daemon and is never stopped: the server
//! saves the world and stops, but its process never exits, and the launcher
//! ends it as a stop that was not clean. Later NeoForge lines stop that thread
//! themselves. With `disableConfigWatcher = true` no file is watched; the
//! server reads its settings when it starts, as it does after any change the
//! launcher makes.
//!
//! FML completes the file with its other keys. A file from the world's mods
//! keeps what it says, with `disableConfigWatcher` set to `true` where it
//! stands, or added first.

use std::path::Path;

use crate::loader::{LoaderChoice, LoaderKind};
use crate::storage::atomic;

/// Where FML reads its settings, under the server directory.
pub const PATH: &str = "config/fml.toml";
/// The most of an existing file read; FML's own is about 1 KiB.
const MAX_BYTES: u64 = 64 * 1024;
const KEY: &str = "disableConfigWatcher";
const SET: &str = "disableConfigWatcher = true";
/// What is written first in a file without the key.
const TURNED_OFF: &str = "# The launcher turns the config watcher off: on NeoForge 21.0 it can keep a stopped server running.\n\
disableConfigWatcher = true\n";

/// Whether a world server with `loader` needs the watcher turned off.
pub fn applies(loader: &LoaderChoice) -> bool {
    loader.kind == LoaderKind::NeoForge && loader.version.starts_with("21.0.")
}

/// Makes `config/fml.toml` in `server_dir` turn FML's config watcher off. A
/// file that already does is left as it is; one that names the key in a way
/// FML would not read as one top-level boolean, that is not text, or that is
/// larger than [`MAX_BYTES`] is replaced.
pub fn turn_off_config_watcher(server_dir: &Path) -> std::io::Result<()> {
    // A server in the sandbox owns its folder: never through its link.
    if !crate::sandbox::plain_way(server_dir, Path::new(PATH)) {
        return Err(std::io::Error::other(
            "the server's config folder is a link",
        ));
    }
    let path = server_dir.join(PATH);
    let kept = std::fs::symlink_metadata(&path)
        .ok()
        .filter(|meta| meta.is_file() && meta.len() <= MAX_BYTES)
        .and_then(|_| std::fs::read_to_string(&path).ok());
    let text = kept
        .as_deref()
        .and_then(turned_off)
        .unwrap_or_else(|| TURNED_OFF.to_owned());
    if kept.as_deref() == Some(text.as_str()) {
        return Ok(());
    }
    if let Some(config) = path.parent() {
        std::fs::create_dir_all(config)?;
    }
    atomic::write(&path, text.as_bytes())
}

/// `text` with its one `disableConfigWatcher` line set to `true`, or with
/// [`TURNED_OFF`] first when it has none. `None` when a line names the key in
/// any other way: twice, under a table, as a table or dotted key, or with a
/// value FML would not read as a boolean.
fn turned_off(text: &str) -> Option<String> {
    let mut lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut found = None;
    let mut in_table = false;
    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        let name = trimmed.trim_start_matches(['[', '"', '\'']);
        let names_key = name.strip_prefix(KEY).is_some_and(|after| {
            !after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        });
        if names_key {
            let (key, value) = trimmed.split_once('=')?;
            let value = value.split_once('#').map_or(value, |(value, _)| value);
            let bare = key.trim().trim_matches(['"', '\'']);
            if bare != KEY || !matches!(value.trim(), "true" | "false") || in_table {
                return None;
            }
            if found.replace(index).is_some() {
                return None;
            }
        } else if trimmed.starts_with('[') {
            in_table = true;
        }
    }
    let Some(index) = found else {
        let mut text = format!("{TURNED_OFF}{text}");
        if !text.ends_with('\n') {
            text.push('\n');
        }
        return Some(text);
    };
    if lines[index].trim() == SET {
        return Some(text.to_owned());
    }
    let set = format!("{SET}\n");
    lines[index] = &set;
    Some(lines.concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server in the sandbox may link its config folder elsewhere.
    #[cfg(unix)]
    #[test]
    fn a_linked_config_folder_is_not_written_through() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), dir.path().join("config")).unwrap();
        assert!(turn_off_config_watcher(dir.path()).is_err());
        assert_eq!(std::fs::read_dir(outside.path()).unwrap().count(), 0);
    }

    /// As NeoForge 21.0.167 writes it on a server's first start.
    const FML: &str = "#Early window height\nearlyWindowHeight = 480\n\
        #Enable NeoForge global version checking\nversionCheck = true\n\
        #Disables File Watcher. Used to automatically update config if its file has been modified.\n\
        disableConfigWatcher = false\n\
        #Early window provider\nearlyWindowProvider = \"fmlearlywindow\"\n\
        #Skip specific GL versions, may help with buggy graphics card drivers\n\
        earlyWindowSkipGLVersions = []\n\
        #Max threads for early initialization parallelism,  -1 is based on processor count\n\
        maxThreads = -1\n";

    fn written(existing: Option<&[u8]>) -> String {
        let dir = tempfile::tempdir().unwrap();
        if let Some(bytes) = existing {
            std::fs::create_dir_all(dir.path().join("config")).unwrap();
            std::fs::write(dir.path().join(PATH), bytes).unwrap();
        }
        turn_off_config_watcher(dir.path()).unwrap();
        let text = std::fs::read_to_string(dir.path().join(PATH)).unwrap();
        let keys: Vec<&str> = text
            .lines()
            .filter(|l| l.split_once('=').is_some_and(|(key, _)| key.trim() == KEY))
            .collect();
        assert_eq!(keys, [SET], "{text}");
        text
    }

    #[test]
    fn only_neoforge_21_0_needs_it() {
        for (kind, version, needed) in [
            (LoaderKind::NeoForge, "21.0.167", true),
            (LoaderKind::NeoForge, "21.0.0-beta", true),
            (LoaderKind::NeoForge, "21.1.265", false),
            (LoaderKind::NeoForge, "21.3.100", false),
            (LoaderKind::NeoForge, "20.4.253", false),
            (LoaderKind::Forge, "1.21-51.0.33", false),
            (LoaderKind::Fabric, "0.16.14", false),
        ] {
            let loader = LoaderChoice {
                kind,
                version: version.into(),
            };
            assert_eq!(applies(&loader), needed, "{kind:?} {version}");
        }
    }

    #[test]
    fn the_watcher_is_turned_off() {
        assert_eq!(written(None), TURNED_OFF);

        // FML's own file: set where it stands, everything else kept.
        let set = written(Some(FML.as_bytes()));
        assert_eq!(set, FML.replace("disableConfigWatcher = false", SET));
        // Already off: left as it is, so no start makes the file grow.
        assert_eq!(written(Some(set.as_bytes())), set);

        // Without the key, or without a newline at the end.
        let short = "versionCheck = true";
        assert_eq!(
            written(Some(short.as_bytes())),
            format!("{TURNED_OFF}{short}\n")
        );
        let tables = "versionCheck = true\n[later]\nkey = 1\n";
        assert_eq!(
            written(Some(tables.as_bytes())),
            format!("{TURNED_OFF}{tables}")
        );

        // Quoted keys, comments after the value, spaces, CRLF.
        for line in [
            "\"disableConfigWatcher\" = false\n",
            "'disableConfigWatcher'=true # kept on\n",
            "  disableConfigWatcher = false\r\n",
        ] {
            let file = format!("versionCheck = true\n{line}maxThreads = -1\n");
            assert_eq!(
                written(Some(file.as_bytes())),
                format!("versionCheck = true\n{SET}\nmaxThreads = -1\n")
            );
        }
        // A key that only starts the same is not this one.
        let other = "disableConfigWatcherSoon = false\n";
        assert_eq!(
            written(Some(other.as_bytes())),
            format!("{TURNED_OFF}{other}")
        );
    }

    #[test]
    fn a_file_fml_cannot_read_as_wanted_is_replaced() {
        for junk in [
            &b"disableConfigWatcher = \"no\"\n"[..],
            b"disableConfigWatcher = [\n  true,\n]\n",
            b"disableConfigWatcher.watch = false\n",
            b"[disableConfigWatcher]\nwatch = false\n",
            b"[table]\ndisableConfigWatcher = true\n",
            b"disableConfigWatcher = true\ndisableConfigWatcher = false\n",
            b"disableConfigWatcher\n",
            b"\xff\xfe\x00not text",
            &vec![b'#'; usize::try_from(MAX_BYTES).unwrap() + 1],
        ] {
            assert_eq!(written(Some(junk)), TURNED_OFF, "{junk:?}");
        }
        // A directory in its place is not written through.
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join(PATH)).unwrap();
        assert!(turn_off_config_watcher(dir.path()).is_err());
    }
}
