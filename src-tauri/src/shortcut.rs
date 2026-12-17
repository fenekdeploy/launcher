//! Shortcuts on the desktop and in the Start or applications menu.
//!
//! A catalog server played with one of its builds carries only the server's
//! number and the build's: the address, the version and the mods come from the catalog
//! when it is opened, as from any link to play.
//!
//! - Windows: `<name>.url`, an Internet shortcut to `fenek://play/<n>/<b>?from=shortcut`
//!   with the launcher's icon;
//! - macOS: `<name>.webloc` to the same link;
//! - Linux: `<name>.desktop` that runs the launcher with `--play <n> --build <b>`.
//!
//! An installation carries its id and, on Windows and macOS, its key
//! (`instance_link`), so that only this shortcut starts the game:
//!
//! - Windows: `<name>.url` to `fenek://instance/<id>?k=<key>`;
//! - macOS: `<name>.webloc` to the same link;
//! - Linux: `<name>.desktop` that runs the launcher with `--instance <id> --from shortcut`.
//!
//! The file name is the server's or installation's name kept to letters, digits and a
//! few signs; a file of that name that is not this shortcut is never touched, the next
//! free name is taken.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

/// The longest file name taken from a server's name, in characters.
const MAX_NAME: usize = 48;
/// Names tried beside a file that is not ours: `Name`, `Name 2` … `Name 9`.
const TRIES: usize = 9;
/// A shortcut longer than this is not ours.
const MAX_FILE: u64 = 16 * 1024;
/// The line that marks a Linux entry as ours.
const MARK: &str = "X-Launcher-Play=true";
/// The line that marks a Linux entry of an installation as ours, before its id.
const INSTANCE_MARK: &str = "X-Launcher-Instance=";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Url,
    Webloc,
    Desktop,
}

impl Kind {
    pub const fn here() -> Self {
        if cfg!(windows) {
            Self::Url
        } else if cfg!(target_os = "macos") {
            Self::Webloc
        } else {
            Self::Desktop
        }
    }

    pub const fn extension(self) -> &'static str {
        match self {
            Self::Url => "url",
            Self::Webloc => "webloc",
            Self::Desktop => "desktop",
        }
    }
}

/// The link a shortcut opens.
pub fn link(server: &str, build: u8) -> String {
    format!("fenek://play/{server}/{build}?from=shortcut")
}

/// A file name from a server's name: letters, digits, spaces and `-_.()!+&,`,
/// no dot at the start or end, at most `MAX_NAME` characters; `fallback` when
/// nothing is left.
pub fn file_name(name: &str, fallback: &str) -> String {
    let mut kept = String::new();
    let mut space = false;
    for c in name.chars() {
        if c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | '(' | ')' | '!' | '+' | '&' | ',') {
            if space && !kept.is_empty() {
                kept.push(' ');
            }
            space = false;
            kept.push(c);
        } else {
            space = true;
        }
        if kept.chars().count() >= MAX_NAME {
            break;
        }
    }
    let kept = kept.trim_matches(|c: char| c == '.' || c == ' ');
    // Names Windows keeps for devices.
    let reserved = {
        let upper = kept.split('.').next().unwrap_or("").to_ascii_uppercase();
        matches!(upper.as_str(), "CON" | "PRN" | "AUX" | "NUL")
            || ((upper.starts_with("COM") || upper.starts_with("LPT"))
                && upper.len() == 4
                && upper.as_bytes()[3].is_ascii_digit())
    };
    if kept.is_empty() || reserved {
        fallback.to_owned()
    } else {
        kept.to_owned()
    }
}

/// Text that goes into a file as it is: one line, no control characters.
fn line(text: &str) -> Option<&str> {
    (!text.is_empty() && text.len() <= 1024 && !text.chars().any(char::is_control)).then_some(text)
}

/// The shortcut's text. `program` is the launcher (Windows: its icon; Linux:
/// what the entry runs), written only when `app_menu::plain` would write it.
pub fn text(
    kind: Kind,
    server: &str,
    build: u8,
    name: &str,
    program: Option<&Path>,
) -> Option<String> {
    if !crate::monitor::listing_id(server)
        || !(1..=crate::monitor::MAX_BUILDS as u8).contains(&build)
    {
        return None;
    }
    let link = link(server, build);
    match kind {
        Kind::Url => {
            let mut text = format!("[InternetShortcut]\r\nURL={link}\r\n");
            if let Some(icon) = program.and_then(Path::to_str).and_then(line)
                && !icon.contains('"')
            {
                text.push_str(&format!("IconFile={icon}\r\nIconIndex=0\r\n"));
            }
            Some(text)
        }
        Kind::Webloc => Some(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n\t<key>URL</key>\n\t<string>{link}</string>\n\
             </dict>\n</plist>\n"
        )),
        Kind::Desktop => {
            let (exec, try_exec) = desktop_exec(program, crate::app_menu::flatpak_id().as_deref())?;
            Some(format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Name={}\n\
                 Exec={exec} --play {server} --build {build}\n\
                 TryExec={try_exec}\n\
                 Icon=applications-games\n\
                 Terminal=false\n\
                 Categories=Game;\n\
                 {MARK}\n",
                line(name)?,
            ))
        }
    }
}

/// The command prefix and `TryExec` for a Linux `.desktop` shortcut: `flatpak run <id>`
/// inside Flatpak, else the quoted program path.
fn desktop_exec(program: Option<&Path>, flatpak: Option<&str>) -> Option<(String, String)> {
    if let Some(id) = flatpak.and_then(crate::app_menu::valid_flatpak_id) {
        return Some((
            // By name: Flatpak is not in /usr/bin everywhere (NixOS).
            format!("flatpak run {id}"),
            "flatpak".to_owned(),
        ));
    }
    let program = crate::app_menu::plain(program?)?;
    Some((format!("\"{program}\""), program.to_owned()))
}

/// The text of an installation's shortcut: its link with the key on Windows
/// and macOS, the launcher with `--instance` on Linux. `id` is checked as an
/// installation's id and `key` as a key, so nothing else gets into the file.
pub fn instance_text(
    kind: Kind,
    id: &str,
    key: &str,
    name: &str,
    program: Option<&Path>,
) -> Option<String> {
    if id.parse::<crate::storage::paths::InstanceId>().is_err()
        || !crate::instance_link::key_shape(key)
    {
        return None;
    }
    let link = crate::instance_link::link(id, key);
    match kind {
        Kind::Url => {
            let mut text = format!("[InternetShortcut]\r\nURL={link}\r\n");
            if let Some(icon) = program.and_then(Path::to_str).and_then(line)
                && !icon.contains('"')
            {
                text.push_str(&format!("IconFile={icon}\r\nIconIndex=0\r\n"));
            }
            Some(text)
        }
        Kind::Webloc => Some(format!(
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
             <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
             \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
             <plist version=\"1.0\">\n<dict>\n\t<key>URL</key>\n\t<string>{link}</string>\n\
             </dict>\n</plist>\n"
        )),
        Kind::Desktop => {
            let (exec, try_exec) = desktop_exec(program, crate::app_menu::flatpak_id().as_deref())?;
            Some(format!(
                "[Desktop Entry]\n\
                 Type=Application\n\
                 Name={}\n\
                 Exec={exec} --instance {id} --from shortcut\n\
                 TryExec={try_exec}\n\
                 Icon=applications-games\n\
                 Terminal=false\n\
                 Categories=Game;\n\
                 {INSTANCE_MARK}{id}\n",
                line(name)?,
            ))
        }
    }
}

/// The text of the file at `path`, when it is a small file.
fn small_text(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    if !file.metadata().is_ok_and(|m| m.is_file()) {
        return None;
    }
    let mut text = String::new();
    if file.take(MAX_FILE + 1).read_to_string(&mut text).is_err() || text.len() as u64 > MAX_FILE {
        return None;
    }
    Some(text)
}

/// Whether the file at `path` is a shortcut of ours to play a server (any server's).
fn ours(path: &Path) -> bool {
    small_text(path).is_some_and(|text| {
        text.lines().any(|l| {
            let l = l.trim();
            l == MARK
                || l.starts_with("URL=fenek://play/")
                || l.starts_with("<string>fenek://play/")
        })
    })
}

/// Whether the file at `path` is a shortcut of ours to the installation `id`: only
/// that one is written over, never another installation's of the same name.
fn ours_instance(path: &Path, id: &str) -> bool {
    let link = format!("fenek://instance/{id}?");
    let mark = format!("{INSTANCE_MARK}{id}");
    small_text(path).is_some_and(|text| {
        text.lines().any(|l| {
            let l = l.trim();
            l == mark
                || l.strip_prefix("URL=").is_some_and(|u| u.starts_with(&link))
                || l.strip_prefix("<string>")
                    .is_some_and(|u| u.starts_with(&link))
        })
    })
}

/// Whether the file at `path` is any shortcut of ours: to play a server, or to start an
/// installation (any installation's).
fn ours_any(path: &Path) -> bool {
    small_text(path).is_some_and(|text| {
        text.lines().any(|l| {
            let l = l.trim();
            l == MARK
                || l.starts_with(INSTANCE_MARK)
                || ["URL=", "<string>"].iter().any(|before| {
                    l.strip_prefix(before).is_some_and(|link| {
                        link.starts_with("fenek://play/") || link.starts_with("fenek://instance/")
                    })
                })
        })
    })
}

/// Files looked at in one folder when the launcher leaves the computer.
const MAX_LOOKED_AT: usize = 20_000;

/// Removes every shortcut of ours right in `folder` (no deeper, no links), when the
/// launcher leaves this computer: files of our kinds that hold one of our links
/// or marks. Anything else stays. How many went.
pub fn remove_ours(folder: &Path) -> u32 {
    let Ok(list) = fs::read_dir(folder) else {
        return 0;
    };
    let mut gone = 0u32;
    for entry in list.filter_map(Result::ok).take(MAX_LOOKED_AT) {
        let path = entry.path();
        let kind = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            [Kind::Url, Kind::Webloc, Kind::Desktop]
                .iter()
                .any(|k| e.eq_ignore_ascii_case(k.extension()))
        });
        // `DirEntry::file_type` does not follow a link: a link is not a file here.
        if kind
            && entry.file_type().is_ok_and(|t| t.is_file())
            && ours_any(&path)
            && fs::remove_file(&path).is_ok()
        {
            gone += 1;
        }
    }
    gone
}

/// Writes the shortcut into `desktop` under the server's name: over a shortcut
/// of ours of that name, else beside a file that is not ours. The path written.
pub fn make(
    desktop: &Path,
    kind: Kind,
    server: &str,
    build: u8,
    name: &str,
    program: Option<&Path>,
) -> std::io::Result<PathBuf> {
    let base = file_name(name, &format!("Server {server}"));
    let content = text(kind, server, build, &base, program).ok_or_else(invalid)?;
    write_beside(desktop, kind, &base, &content, ours)
}

/// Writes an installation's shortcut into `folder` under `stem` (its name, or a
/// fixed one in a Linux applications folder): over this installation's shortcut of that
/// name, else beside any other file. The path written.
pub fn make_instance(
    folder: &Path,
    kind: Kind,
    stem: &str,
    id: &str,
    key: &str,
    name: &str,
    program: Option<&Path>,
) -> std::io::Result<PathBuf> {
    let base = file_name(stem, "Minecraft");
    let shown = file_name(name, "Minecraft");
    let content = instance_text(kind, id, key, &shown, program).ok_or_else(invalid)?;
    write_beside(folder, kind, &base, &content, |path| {
        ours_instance(path, id)
    })
}

fn invalid() -> std::io::Error {
    std::io::Error::new(std::io::ErrorKind::InvalidInput, "not a shortcut")
}

/// Writes `content` as `<base>.<ext>` in `folder`, or `<base> 2` … when a file that
/// `ours` does not claim has the name; through a partial file and a rename.
fn write_beside(
    folder: &Path,
    kind: Kind,
    base: &str,
    content: &str,
    ours: impl Fn(&Path) -> bool,
) -> std::io::Result<PathBuf> {
    if !folder.is_dir() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "no folder",
        ));
    }
    let path = (1..=TRIES)
        .map(|n| {
            let stem = if n == 1 {
                base.to_owned()
            } else {
                format!("{base} {n}")
            };
            folder.join(format!("{stem}.{}", kind.extension()))
        })
        .find(|path| !path.exists() || ours(path))
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::AlreadyExists, "names taken"))?;
    let partial = path.with_extension("partial");
    fs::write(&partial, content)?;
    #[cfg(unix)]
    if kind == Kind::Desktop {
        use std::os::unix::fs::PermissionsExt as _;
        fs::set_permissions(&partial, fs::Permissions::from_mode(0o755))?;
    }
    fs::rename(&partial, &path).inspect_err(|_| {
        let _ = fs::remove_file(&partial);
    })?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_keeps_only_what_a_file_name_can_hold() {
        assert_eq!(file_name("Изумрудный край", "x"), "Изумрудный край");
        assert_eq!(file_name("  ../../etc/passwd  ", "x"), "etc passwd");
        assert_eq!(file_name("a\u{0}b\nc\u{202e}d", "x"), "a b c d");
        assert_eq!(file_name("C:\\Windows\\x:y*?<>|\"", "x"), "C Windows x y");
        assert_eq!(file_name("...", "Server 7"), "Server 7");
        assert_eq!(file_name("CON", "Server 7"), "Server 7");
        assert_eq!(file_name("com1.txt", "Server 7"), "Server 7");
        assert_eq!(file_name(&"я".repeat(500), "x").chars().count(), MAX_NAME);
        assert_eq!(file_name("§a§lBlock Town ✦", "x"), "a lBlock Town");
    }

    #[test]
    fn a_shortcut_names_only_the_server_and_build() {
        let program = Path::new("/opt/launcher/launcher");
        let url = text(
            Kind::Url,
            "4812",
            2,
            "A",
            Some(Path::new(r"C:\Program Files\L\l.exe")),
        )
        .unwrap();
        assert!(
            url.contains("URL=fenek://play/4812/2?from=shortcut\r\n"),
            "{url}"
        );
        assert!(url.contains("IconFile=C:\\Program Files\\L\\l.exe\r\n"));
        let webloc = text(Kind::Webloc, "4812", 1, "A", None).unwrap();
        assert!(webloc.contains("<string>fenek://play/4812/1?from=shortcut</string>"));
        // A Linux entry needs a Unix path to the launcher.
        if cfg!(unix) {
            let entry = text(Kind::Desktop, "4812", 3, "Block Town", Some(program)).unwrap();
            assert!(entry.contains("Exec=\"/opt/launcher/launcher\" --play 4812 --build 3\n"));
            assert!(entry.contains("Name=Block Town\n") && entry.contains(MARK));
        }
        // Nothing else gets in.
        for (server, build) in [("a7", 1), ("0", 1), ("4812", 0), ("4812", 5), ("1 --x", 1)] {
            assert!(
                text(Kind::Url, server, build, "A", None).is_none(),
                "{server} {build}"
            );
        }
        assert!(text(Kind::Desktop, "7", 1, "A\nExec=x", Some(program)).is_none());
        assert!(text(Kind::Desktop, "7", 1, "A", Some(Path::new("/tmp/$(x)/l"))).is_none());
        assert!(text(Kind::Desktop, "7", 1, "A", None).is_none());
        let odd = text(
            Kind::Url,
            "7",
            1,
            "A",
            Some(Path::new("C:\\a\nURL=x\\l.exe")),
        )
        .unwrap();
        assert!(!odd.contains("IconFile"), "{odd}");
    }

    #[test]
    fn a_file_that_is_not_ours_is_never_touched() {
        let dir = tempfile::tempdir().unwrap();
        let desktop = dir.path();
        let first = make(desktop, Kind::Webloc, "7", 1, "Block Town", None).unwrap();
        assert_eq!(first, desktop.join("Block Town.webloc"));
        // Ours again: written over.
        let again = make(desktop, Kind::Webloc, "7", 2, "Block Town", None).unwrap();
        assert_eq!(again, first);
        assert!(fs::read_to_string(&first).unwrap().contains("play/7/2"));
        // Someone else's file of that name stays as it is.
        let theirs = desktop.join("Other.webloc");
        fs::write(&theirs, "mine").unwrap();
        let beside = make(desktop, Kind::Webloc, "8", 1, "Other", None).unwrap();
        assert_eq!(beside, desktop.join("Other 2.webloc"));
        assert_eq!(fs::read_to_string(&theirs).unwrap(), "mine");
        assert!(!desktop.join("Other 2.partial").exists());
        // No desktop: nothing made.
        assert!(make(&desktop.join("none"), Kind::Webloc, "7", 1, "A", None).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_linux_entry_can_be_started() {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = tempfile::tempdir().unwrap();
        let path = make(
            dir.path(),
            Kind::Desktop,
            "7",
            1,
            "Block Town",
            Some(Path::new("/opt/launcher/launcher")),
        )
        .unwrap();
        assert_eq!(
            fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o755
        );
        assert!(ours(&path));
    }

    const ID: &str = "0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e";
    const KEY: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn an_installations_shortcut_holds_its_id_and_key_only() {
        let url = instance_text(Kind::Url, ID, KEY, "A", Some(Path::new(r"C:\L\l.exe"))).unwrap();
        assert!(
            url.contains(&format!("URL=fenek://instance/{ID}?k={KEY}\r\n")),
            "{url}"
        );
        let webloc = instance_text(Kind::Webloc, ID, KEY, "A", None).unwrap();
        assert!(webloc.contains(&format!("<string>fenek://instance/{ID}?k={KEY}</string>")));
        if cfg!(unix) {
            let program = Path::new("/opt/launcher/launcher");
            let entry = instance_text(Kind::Desktop, ID, KEY, "Мой мир", Some(program)).unwrap();
            assert!(entry.contains(&format!(
                "Exec=\"/opt/launcher/launcher\" --instance {ID} --from shortcut\n"
            )));
            // The key is for links only: a Linux entry runs the launcher itself.
            assert!(!entry.contains(KEY), "{entry}");
            assert!(entry.contains("Name=Мой мир\n"));
            assert!(instance_text(Kind::Desktop, ID, KEY, "A\nExec=x", Some(program)).is_none());
        }
        for (id, key) in [
            ("../x", KEY),
            (&ID.to_uppercase()[..], KEY),
            (ID, "short"),
            (ID, "0123456789ABCDEF0123456789ABCDEF"),
            (ID, "0123456789abcdef0123456789abcdef&x=1"),
        ] {
            assert!(
                instance_text(Kind::Url, id, key, "A", None).is_none(),
                "{id} {key}"
            );
        }
    }

    #[test]
    fn an_installations_shortcut_never_replaces_another() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let other = "1b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e";
        let first = make_instance(folder, Kind::Webloc, "World", ID, KEY, "World", None).unwrap();
        assert_eq!(first, folder.join("World.webloc"));
        // The same installation again: written over.
        let again = make_instance(folder, Kind::Webloc, "World", ID, KEY, "World", None).unwrap();
        assert_eq!(again, first);
        // Another installation of the same name, or a server's shortcut: beside it.
        let beside =
            make_instance(folder, Kind::Webloc, "World", other, KEY, "World", None).unwrap();
        assert_eq!(beside, folder.join("World 2.webloc"));
        assert!(fs::read_to_string(&first).unwrap().contains(ID));
        let server = make(folder, Kind::Webloc, "7", 1, "World", None).unwrap();
        assert_eq!(server, folder.join("World 3.webloc"));
        assert!(fs::read_to_string(&first).unwrap().contains(ID));
        // A file of the player's: never touched.
        fs::write(folder.join("Mine.webloc"), "mine").unwrap();
        let mine = make_instance(folder, Kind::Webloc, "Mine", ID, KEY, "Mine", None).unwrap();
        assert_eq!(mine, folder.join("Mine 2.webloc"));
        assert_eq!(
            fs::read_to_string(folder.join("Mine.webloc")).unwrap(),
            "mine"
        );
    }

    #[cfg(unix)]
    #[test]
    fn leaving_removes_only_our_shortcuts() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path();
        let program = Path::new("/opt/launcher/launcher");
        let made = [
            make_instance(folder, Kind::Url, "World", ID, KEY, "World", None).unwrap(),
            make_instance(folder, Kind::Webloc, "World", ID, KEY, "World", None).unwrap(),
            make_instance(
                folder,
                Kind::Desktop,
                "World",
                ID,
                KEY,
                "World",
                Some(program),
            )
            .unwrap(),
            make(folder, Kind::Url, "7", 1, "Town", None).unwrap(),
            make(folder, Kind::Desktop, "7", 1, "Town", Some(program)).unwrap(),
        ];
        // The player's files: other links, our link in another kind of file, a folder.
        let keep = [
            (
                "Site.url",
                "[InternetShortcut]\r\nURL=https://example.org/\r\n",
            ),
            ("Notes.txt", "URL=fenek://play/7/1?from=shortcut\n"),
            (
                "Mention.url",
                "[InternetShortcut]\r\nComment=URL=fenek://play/7/1\r\n",
            ),
            (
                "App.desktop",
                "[Desktop Entry]\nExec=app\nX-Launcher-Autostart=true\n",
            ),
        ];
        for (name, text) in keep {
            fs::write(folder.join(name), text).unwrap();
        }
        fs::create_dir(folder.join("Folder.url")).unwrap();
        fs::write(
            folder.join("Big.url"),
            "URL=fenek://play/7/1\n".repeat(2000),
        )
        .unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&made[0], folder.join("Link.url")).unwrap();
        assert_eq!(remove_ours(folder), 5);
        for path in made {
            assert!(!path.exists(), "{}", path.display());
        }
        for (name, text) in keep {
            assert_eq!(fs::read_to_string(folder.join(name)).unwrap(), text);
        }
        assert!(folder.join("Folder.url").is_dir());
        assert!(folder.join("Big.url").is_file());
        #[cfg(unix)]
        assert!(fs::symlink_metadata(folder.join("Link.url")).is_ok());
        assert_eq!(remove_ours(&folder.join("missing")), 0);
    }

    #[test]
    fn desktop_exec_uses_flatpak_run_inside_flatpak() {
        assert_eq!(
            desktop_exec(
                Some(Path::new("/app/bin/fenek-launcher")),
                Some("to.fenek.launcher")
            ),
            Some((
                "flatpak run to.fenek.launcher".to_owned(),
                "flatpak".to_owned()
            ))
        );
        // Invalid Flatpak ID falls back to validating program path instead of injecting.
        #[cfg(unix)]
        assert_eq!(
            desktop_exec(Some(Path::new("/usr/bin/fenek-launcher")), Some("bad id")),
            Some((
                "\"/usr/bin/fenek-launcher\"".to_owned(),
                "/usr/bin/fenek-launcher".to_owned()
            ))
        );
        #[cfg(windows)]
        assert_eq!(
            desktop_exec(Some(Path::new("/usr/bin/fenek-launcher")), Some("bad id")),
            None
        );
    }
}
