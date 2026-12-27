//! Linux AppImage: a launcher run from its AppImage offers once to put itself
//! into the desktop's application menu, as the `.deb` does when it is installed.
//!
//! "Add" writes `launcher-appimage.desktop` into the user's applications folder
//! (`$XDG_DATA_HOME/applications`, else `~/.local/share/applications`) with the
//! AppImage's own icon beside it, and marks the entry as ours. The entry's `TryExec`
//! names the AppImage, so desktops hide it once the file is deleted; when the file is
//! moved or renamed, the next start points our entry at it again without asking.
//! "Don't ask" remembers this AppImage's path; an entry that is not ours is never
//! touched. The entry also opens the website's `fenek://` links; an entry of
//! ours from before that gets the line at the next start. Nothing here runs with more rights than the player's, and only paths
//! that need no quoting (no quotes, `$`, backquotes, backslashes, `%` or control
//! characters) are written into an entry.

use std::fs;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use serde::Serialize;

/// The entry's file name in the applications folder.
pub const ENTRY: &str = "launcher-appimage.desktop";
/// The icon's file name, in `<data home>/icons`.
pub const ICON: &str = "launcher-appimage.png";
/// The line that marks an entry as ours.
const MARK: &str = "X-Launcher-AppImage=true";
/// The line that makes the entry open the website's links.
const LINKS: &str = "MimeType=x-scheme-handler/fenek;";
/// The file in the launcher's config folder that holds the declined AppImage's path.
pub const DECLINED: &str = "appimage-menu-declined";
/// Paths longer than this are not written into an entry.
const MAX_PATH: usize = 1024;
/// The largest icon copied, and the largest entry read back.
const MAX_ICON: u64 = 2 * 1024 * 1024;
const MAX_ENTRY: u64 = 64 * 1024;

/// What a start finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Offer {
    /// No entry yet and the player has not declined this AppImage: ask.
    Ask,
}

/// What "Add" did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Added {
    Added,
    /// The applications folder holds an entry of that name that is not ours.
    NotOurs,
    Failed,
}

/// Where the entry and its icon go, and what the entry runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    /// The AppImage file the player sees.
    pub image: PathBuf,
    /// `$XDG_DATA_HOME`, else `~/.local/share`.
    pub data_home: PathBuf,
    /// The launcher's config folder (the declined path).
    pub config: PathBuf,
    /// The AppImage's mount (`$APPDIR`), for its icon.
    pub mount: Option<PathBuf>,
}

impl Places {
    fn entry(&self) -> PathBuf {
        self.data_home.join("applications").join(ENTRY)
    }

    fn icon(&self) -> PathBuf {
        self.data_home.join("icons").join(ICON)
    }
}

/// A path written into an entry as it is: absolute, UTF-8, not too long, and
/// nothing a desktop entry would read as quoting, an escape, a field code or a
/// new line.
pub fn plain(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    let fine = path.is_absolute()
        && text.len() <= MAX_PATH
        && !text
            .chars()
            .any(|c| c.is_control() || matches!(c, '"' | '`' | '$' | '\\' | '%' | '\''));
    fine.then_some(text)
}

/// Validates a reverse-DNS Flatpak application ID (e.g. `to.fenek.launcher`).
pub fn valid_flatpak_id(text: &str) -> Option<String> {
    let fine = (3..=128).contains(&text.len())
        && text.contains('.')
        && !text.starts_with('.')
        && !text.ends_with('.')
        && !text.contains("..")
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'));
    fine.then(|| text.to_owned())
}

/// The Flatpak application ID when the launcher runs inside a Flatpak sandbox.
pub fn flatpak_id() -> Option<String> {
    if !cfg!(target_os = "linux") {
        return None;
    }
    valid_flatpak_id(&std::env::var("FLATPAK_ID").ok()?)
}

/// Whether the launcher runs inside a Flatpak sandbox.
pub fn is_flatpak() -> bool {
    flatpak_id().is_some()
}

/// Reads the host distribution's `os-release` text on Linux (`/run/host/os-release`
/// inside Flatpak, where Flatpak puts the host's copy, else `/etc/os-release`). The
/// sandbox's own `/etc/os-release` names the runtime, not the computer's system.
#[cfg(target_os = "linux")]
pub fn host_os_release() -> Option<String> {
    let read = |path: &Path| {
        let file = fs::File::open(path).ok()?;
        if !file.metadata().is_ok_and(|m| m.is_file()) {
            return None;
        }
        let mut text = String::new();
        file.take(MAX_ENTRY + 1).read_to_string(&mut text).ok()?;
        (text.len() as u64 <= MAX_ENTRY).then_some(text)
    };
    if is_flatpak() {
        read(Path::new("/run/host/os-release")).or_else(|| read(Path::new("/etc/os-release")))
    } else {
        read(Path::new("/etc/os-release"))
    }
}

/// Extracts `ID=` from an `os-release` file.
pub fn os_release_id(text: &str) -> Option<String> {
    text.lines()
        .filter_map(|l| l.trim().strip_prefix("ID="))
        .map(|id| id.trim_matches('"').trim_matches('\''))
        .find(|id| !id.is_empty())
        .map(str::to_owned)
}

/// Which package tools a Linux system updates and removes programs with, read from
/// `os-release`'s `ID` and `ID_LIKE`: the command the launcher shows for its own package.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PackageTools {
    /// Debian, Ubuntu, Mint and the rest of their family.
    Apt,
    /// Fedora, RHEL and their family.
    Dnf,
    /// openSUSE and SUSE.
    Zypper,
    /// Arch and its family, where our package comes from the AUR.
    Pacman,
    /// Anything else, or no `os-release`.
    Unknown,
}

/// [`PackageTools`] for an `os-release` text: `ID` first, then each `ID_LIKE` word.
pub fn package_tools(text: &str) -> PackageTools {
    let value = |key: &str| {
        text.lines()
            .filter_map(|l| l.trim().strip_prefix(key))
            .map(|v| v.trim_matches('"').trim_matches('\''))
            .find(|v| !v.is_empty())
            .unwrap_or_default()
    };
    let words = std::iter::once(value("ID=")).chain(value("ID_LIKE=").split_whitespace());
    for word in words {
        let tools = match word {
            "debian" | "ubuntu" => PackageTools::Apt,
            "fedora" | "rhel" | "centos" => PackageTools::Dnf,
            "suse" | "opensuse" => PackageTools::Zypper,
            w if w.starts_with("opensuse") || w.starts_with("sles") => PackageTools::Zypper,
            "arch" => PackageTools::Pacman,
            _ => continue,
        };
        return tools;
    }
    PackageTools::Unknown
}

/// The package tools of the system the launcher runs on.
pub fn host_package_tools() -> PackageTools {
    #[cfg(target_os = "linux")]
    {
        host_os_release().map_or(PackageTools::Unknown, |text| package_tools(&text))
    }
    #[cfg(not(target_os = "linux"))]
    {
        PackageTools::Unknown
    }
}

/// The entry for `image`, with `icon` when there is one.
pub fn entry_text(image: &Path, icon: Option<&Path>, name: &str, comment: &str) -> Option<String> {
    let image = plain(image)?;
    let icon = match icon {
        Some(path) => plain(path)?,
        None => "applications-games",
    };
    let line = |text: &str| -> Option<String> {
        // Name and comment come from the build; still, one line each.
        (!text.is_empty() && !text.chars().any(char::is_control)).then(|| text.to_owned())
    };
    Some(format!(
        "[Desktop Entry]\n\
         Type=Application\n\
         Name={}\n\
         Comment={}\n\
         Exec=\"{image}\" %u\n\
         TryExec={image}\n\
         Icon={icon}\n\
         Terminal=false\n\
         Categories=Game;\n\
         StartupWMClass=fenek-launcher\n\
         {LINKS}\n\
         {MARK}\n",
        line(name)?,
        line(comment)?,
    ))
}

/// The AppImage an entry of ours runs (its `TryExec`), or `None` when the entry is
/// not ours.
pub fn ours(entry: &str) -> Option<Option<&str>> {
    if !entry.lines().any(|l| l.trim_end() == MARK) {
        return None;
    }
    Some(
        entry
            .lines()
            .find_map(|l| l.strip_prefix("TryExec="))
            .map(str::trim_end),
    )
}

fn read_small(path: &Path, max: u64) -> Option<Vec<u8>> {
    let file = fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 <= max).then_some(bytes)
}

/// Writes `bytes` beside `path`, then renames it into place.
fn write_whole(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path
        .parent()
        .ok_or_else(|| std::io::Error::other("no folder"))?;
    fs::create_dir_all(dir)?;
    let name = path
        .file_name()
        .ok_or_else(|| std::io::Error::other("no name"))?;
    let part = dir.join(format!(".{}.part", name.to_string_lossy()));
    fs::write(&part, bytes)?;
    fs::rename(&part, path)
}

/// The AppImage's icon (`.DirIcon` at its mount's root): a PNG inside the mount.
fn mount_icon(mount: &Path) -> Option<Vec<u8>> {
    let root = mount.canonicalize().ok()?;
    let icon = root.join(".DirIcon").canonicalize().ok()?;
    if !icon.starts_with(&root) {
        return None;
    }
    read_small(&icon, MAX_ICON).filter(|b| b.starts_with(b"\x89PNG\r\n\x1a\n"))
}

/// Writes the entry (and its icon) for `places.image`.
fn write_entry(places: &Places, name: &str, comment: &str) -> Added {
    let icon = places
        .mount
        .as_deref()
        .and_then(mount_icon)
        .and_then(|png| write_whole(&places.icon(), &png).ok())
        .map(|()| places.icon());
    let Some(text) = entry_text(&places.image, icon.as_deref(), name, comment) else {
        return Added::Failed;
    };
    match write_whole(&places.entry(), text.as_bytes()) {
        Ok(()) => {
            refresh_links(&places.data_home.join("applications"));
            Added::Added
        }
        Err(_) => Added::Failed,
    }
}

/// Asks the desktop to read the applications folder again, so the entry's links work
/// at once: `update-desktop-database <folder>` when it is installed, with nothing from
/// outside on its command line. Without it the desktop finds the entry by itself later.
fn refresh_links(applications: &Path) {
    // Not from tests: a child started while another test closes a socket keeps that
    // socket open until the child's program starts.
    #[cfg(all(target_os = "linux", not(test)))]
    {
        let _ = std::process::Command::new("update-desktop-database")
            .arg(applications)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    #[cfg(any(not(target_os = "linux"), test))]
    let _ = applications;
}

fn declined(places: &Places) -> bool {
    let Some(text) = read_small(&places.config.join(DECLINED), MAX_PATH as u64) else {
        return false;
    };
    plain(&places.image).is_some_and(|image| String::from_utf8_lossy(&text) == image)
}

/// At start: asks when there is no entry and this AppImage was not declined; points
/// an entry of ours at this AppImage when it was moved; leaves anything else alone.
pub fn offer(places: &Places, name: &str, comment: &str) -> Option<Offer> {
    let image = plain(&places.image)?;
    if !places.image.is_file() {
        return None;
    }
    match read_small(&places.entry(), MAX_ENTRY) {
        Some(bytes) => {
            let text = String::from_utf8_lossy(&bytes);
            if let Some(runs) = ours(&text)
                && (runs != Some(image) || !text.lines().any(|l| l.trim_end() == LINKS))
            {
                // Ours, for an AppImage that was moved or renamed, or from before the
                // website's links: follow it.
                let _ = write_entry(places, name, comment);
            }
            None
        }
        // An entry that exists but cannot be read is not ours to replace.
        None if places.entry().exists() => None,
        None => (!declined(places)).then_some(Offer::Ask),
    }
}

/// "Add": writes the entry unless one that is not ours is there.
pub fn add(places: &Places, name: &str, comment: &str) -> Added {
    if plain(&places.image).is_none() {
        return Added::Failed;
    }
    if places.entry().exists() {
        let ours = read_small(&places.entry(), MAX_ENTRY)
            .is_some_and(|b| ours(&String::from_utf8_lossy(&b)).is_some());
        if !ours {
            return Added::NotOurs;
        }
    }
    write_entry(places, name, comment)
}

/// Takes our menu entry away when the launcher leaves this computer, with the
/// icon it names when that is our icon; an entry that is not ours stays. Whether there
/// was one of ours.
pub fn remove_ours(data_home: &Path) -> bool {
    let entry = data_home.join("applications").join(ENTRY);
    let icon = data_home.join("icons").join(ICON);
    let Some(text) =
        read_small(&entry, MAX_ENTRY).map(|b| String::from_utf8_lossy(&b).into_owned())
    else {
        return false;
    };
    if ours(&text).is_none() || fs::remove_file(&entry).is_err() {
        return false;
    }
    let names_icon = icon
        .to_str()
        .is_some_and(|i| text.lines().any(|l| l.strip_prefix("Icon=") == Some(i)));
    if names_icon && fs::symlink_metadata(&icon).is_ok_and(|m| m.is_file()) {
        let _ = fs::remove_file(&icon);
    }
    refresh_links(&data_home.join("applications"));
    true
}

/// "Don't ask": remembers this AppImage.
pub fn decline(places: &Places) -> std::io::Result<()> {
    let image = plain(&places.image).ok_or_else(|| std::io::Error::other("not plain"))?;
    write_whole(&places.config.join(DECLINED), image.as_bytes())
}

/// This launcher's places when it runs from an AppImage on Linux.
#[cfg(target_os = "linux")]
pub fn places(config: PathBuf) -> Option<Places> {
    if is_flatpak() {
        return None;
    }
    let absolute = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
    };
    let image = own_appimage()?;
    let data_home = absolute("XDG_DATA_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".local/share")))?;
    Some(Places {
        image,
        data_home,
        config,
        mount: absolute("APPDIR"),
    })
}

#[cfg(not(target_os = "linux"))]
pub fn places(_config: PathBuf) -> Option<Places> {
    None
}

/// The AppImage this launcher runs from: `$APPIMAGE`, only when this executable lies in
/// its mount (`$APPDIR`). A launcher started by another AppImage inherits its variables.
#[cfg(target_os = "linux")]
pub fn own_appimage() -> Option<PathBuf> {
    let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
    let exe = std::env::current_exe().ok()?;
    appimage_of(var("APPIMAGE")?, var("APPDIR")?, &exe)
}

/// `image`, when it and `mount` are absolute and `exe` lies in `mount`.
#[cfg(target_os = "linux")]
fn appimage_of(image: PathBuf, mount: PathBuf, exe: &Path) -> Option<PathBuf> {
    (image.is_absolute()
        && mount.is_absolute()
        && mount != Path::new("/")
        && exe.starts_with(&mount))
    .then_some(image)
}

// Desktop entries hold Unix paths: a Windows temporary folder (backslashes) is
// rightly refused by `plain`, so the tests run where the feature does.
#[cfg(test)]
#[cfg(unix)]
mod tests {
    use super::*;

    #[test]
    #[cfg(target_os = "linux")]
    fn only_the_appimage_this_launcher_runs_from_is_its_own() {
        let image = PathBuf::from("/home/p/Fenek.AppImage");
        let mount = PathBuf::from("/tmp/.mount_FenekX");
        let ours = Path::new("/tmp/.mount_FenekX/usr/bin/fenek");
        assert_eq!(
            appimage_of(image.clone(), mount.clone(), ours),
            Some(image.clone())
        );
        // Started by another AppImage: its variables, not this executable's mount.
        let installed = Path::new("/usr/bin/fenek");
        assert_eq!(appimage_of(image.clone(), mount, installed), None);
        assert_eq!(appimage_of(image, PathBuf::from("/"), installed), None);
    }

    const NAME: &str = "Launcher";
    const COMMENT: &str = "Independent Minecraft: Java Edition launcher";

    fn setup(name: &str) -> (tempfile::TempDir, Places) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let image = root.join("Downloads").join(name);
        fs::create_dir_all(image.parent().unwrap()).unwrap();
        fs::write(&image, b"ELF").unwrap();
        let mount = root.join("mount");
        fs::create_dir_all(&mount).unwrap();
        fs::write(mount.join("launcher.png"), b"\x89PNG\r\n\x1a\nicon").unwrap();
        std::os::unix::fs::symlink("launcher.png", mount.join(".DirIcon")).unwrap();
        let places = Places {
            image,
            data_home: root.join("share"),
            config: root.join("config"),
            mount: Some(mount),
        };
        (dir, places)
    }

    fn entry(places: &Places) -> String {
        fs::read_to_string(places.entry()).unwrap()
    }

    #[test]
    fn only_plain_paths_go_into_an_entry() {
        assert_eq!(
            plain(Path::new("/home/a/Загрузки/Launcher 1.0.AppImage")),
            Some("/home/a/Загрузки/Launcher 1.0.AppImage")
        );
        for bad in [
            "Launcher.AppImage",
            "/home/a/\"x\".AppImage",
            "/home/a/$HOME.AppImage",
            "/home/a/`id`.AppImage",
            "/home/a/x\\y.AppImage",
            "/home/a/%f.AppImage",
            "/home/a/it's.AppImage",
            "/home/a/x\ny.AppImage",
            "/home/a/x\ry.AppImage",
        ] {
            assert_eq!(plain(Path::new(bad)), None, "{bad:?}");
        }
        let long = format!("/{}", "a".repeat(MAX_PATH));
        assert_eq!(plain(Path::new(&long)), None);
    }

    #[test]
    fn the_entry_runs_the_image_and_is_marked() {
        let text = entry_text(
            Path::new("/home/a/Launcher 1.0.AppImage"),
            Some(Path::new(
                "/home/a/.local/share/icons/launcher-appimage.png",
            )),
            NAME,
            COMMENT,
        )
        .unwrap();
        assert!(text.starts_with("[Desktop Entry]\n"));
        assert!(text.contains("\nExec=\"/home/a/Launcher 1.0.AppImage\" %u\n"));
        assert!(text.contains("\nMimeType=x-scheme-handler/fenek;\n"));
        assert!(text.contains("\nTryExec=/home/a/Launcher 1.0.AppImage\n"));
        assert!(text.contains("\nIcon=/home/a/.local/share/icons/launcher-appimage.png\n"));
        assert_eq!(ours(&text), Some(Some("/home/a/Launcher 1.0.AppImage")));
        assert_eq!(ours("[Desktop Entry]\nTryExec=/x\n"), None);
        assert!(entry_text(Path::new("/a/$x"), None, NAME, COMMENT).is_none());
        assert!(entry_text(Path::new("/a/x"), None, "Two\nlines", COMMENT).is_none());
        assert!(
            entry_text(Path::new("/a/x"), None, NAME, COMMENT)
                .unwrap()
                .contains("\nIcon=applications-games\n")
        );
    }

    #[test]
    fn it_asks_adds_and_then_stays_quiet() {
        let (_dir, places) = setup("Launcher.AppImage");
        assert_eq!(offer(&places, NAME, COMMENT), Some(Offer::Ask));
        assert_eq!(add(&places, NAME, COMMENT), Added::Added);
        let text = entry(&places);
        assert_eq!(ours(&text), Some(places.image.to_str()));
        assert!(text.contains(&format!("Icon={}", places.icon().display())));
        assert_eq!(
            fs::read(places.icon()).unwrap(),
            b"\x89PNG\r\n\x1a\nicon".to_vec()
        );
        assert_eq!(offer(&places, NAME, COMMENT), None);
    }

    #[test]
    fn a_moved_image_is_followed_without_asking() {
        let (dir, mut places) = setup("Launcher.AppImage");
        assert_eq!(add(&places, NAME, COMMENT), Added::Added);
        let moved = dir.path().join("Apps").join("Launcher-2.AppImage");
        fs::create_dir_all(moved.parent().unwrap()).unwrap();
        fs::rename(&places.image, &moved).unwrap();
        places.image = moved;
        assert_eq!(offer(&places, NAME, COMMENT), None);
        assert_eq!(ours(&entry(&places)), Some(places.image.to_str()));
    }

    #[test]
    fn an_entry_from_before_the_links_gets_them() {
        let (_dir, places) = setup("Launcher.AppImage");
        assert_eq!(add(&places, NAME, COMMENT), Added::Added);
        let old = entry(&places)
            .replace(&format!("{LINKS}\n"), "")
            .replace(" %u", "");
        write_whole(&places.entry(), old.as_bytes()).unwrap();
        assert_eq!(offer(&places, NAME, COMMENT), None);
        let now = entry(&places);
        assert!(now.contains(&format!("\n{LINKS}\n")));
        assert!(now.contains("AppImage\" %u\n"));
    }

    #[test]
    fn an_entry_not_ours_is_never_touched() {
        let (_dir, places) = setup("Launcher.AppImage");
        let theirs = "[Desktop Entry]\nName=Mine\nExec=/usr/bin/mine\n";
        write_whole(&places.entry(), theirs.as_bytes()).unwrap();
        assert_eq!(offer(&places, NAME, COMMENT), None);
        assert_eq!(add(&places, NAME, COMMENT), Added::NotOurs);
        assert_eq!(entry(&places), theirs);
    }

    #[test]
    fn declining_holds_for_this_image_only() {
        let (dir, mut places) = setup("Launcher.AppImage");
        decline(&places).unwrap();
        assert_eq!(offer(&places, NAME, COMMENT), None);
        let other = dir.path().join("Downloads").join("Launcher-new.AppImage");
        fs::write(&other, b"ELF").unwrap();
        places.image = other;
        assert_eq!(offer(&places, NAME, COMMENT), Some(Offer::Ask));
    }

    #[test]
    fn an_unplain_or_missing_image_is_not_offered() {
        let (dir, mut places) = setup("Launcher $x.AppImage");
        assert_eq!(offer(&places, NAME, COMMENT), None);
        assert_eq!(add(&places, NAME, COMMENT), Added::Failed);
        assert!(!places.entry().exists());
        places.image = dir.path().join("gone.AppImage");
        assert_eq!(offer(&places, NAME, COMMENT), None);
    }

    #[test]
    fn an_icon_outside_the_mount_or_not_a_png_is_left_out() {
        let (dir, places) = setup("Launcher.AppImage");
        let mount = places.mount.clone().unwrap();
        fs::remove_file(mount.join(".DirIcon")).unwrap();
        let outside = dir.path().join("secret.png");
        fs::write(&outside, b"\x89PNG\r\n\x1a\nsecret").unwrap();
        std::os::unix::fs::symlink(&outside, mount.join(".DirIcon")).unwrap();
        assert_eq!(add(&places, NAME, COMMENT), Added::Added);
        assert!(entry(&places).contains("\nIcon=applications-games\n"));
        assert!(!places.icon().exists());
        fs::remove_file(mount.join(".DirIcon")).unwrap();
        fs::write(mount.join(".DirIcon"), b"<svg/>").unwrap();
        assert_eq!(add(&places, NAME, COMMENT), Added::Added);
        assert!(entry(&places).contains("\nIcon=applications-games\n"));
    }

    #[test]
    fn flatpak_ids_are_strictly_validated() {
        assert_eq!(
            valid_flatpak_id("to.fenek.launcher"),
            Some("to.fenek.launcher".to_owned())
        );
        assert_eq!(
            valid_flatpak_id("org.example.App-1_beta"),
            Some("org.example.App-1_beta".to_owned())
        );
        for junk in [
            "",
            "nodot",
            ".leading.dot",
            "trailing.dot.",
            "a..b",
            "to.fenek.launcher --command=sh",
            "to.fenek.launcher\nExec=evil",
            "to.fenek/launcher",
            &format!("a.{}", "b".repeat(130)),
        ] {
            assert_eq!(valid_flatpak_id(junk), None, "{junk:?}");
        }
    }

    #[test]
    fn package_tools_follow_id_then_id_like() {
        assert_eq!(package_tools("ID=debian\n"), PackageTools::Apt);
        assert_eq!(
            package_tools("ID=linuxmint\nID_LIKE=\"ubuntu debian\"\n"),
            PackageTools::Apt
        );
        assert_eq!(package_tools("ID=\"fedora\"\n"), PackageTools::Dnf);
        assert_eq!(
            package_tools("ID=\"rocky\"\nID_LIKE=\"rhel centos fedora\"\n"),
            PackageTools::Dnf
        );
        assert_eq!(
            package_tools("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n"),
            PackageTools::Zypper
        );
        assert_eq!(
            package_tools("ID=cachyos\nID_LIKE=arch\n"),
            PackageTools::Pacman
        );
        assert_eq!(
            package_tools("ID=steamos\nID_LIKE=arch\n"),
            PackageTools::Pacman
        );
        assert_eq!(package_tools("ID=nixos\n"), PackageTools::Unknown);
        assert_eq!(package_tools(""), PackageTools::Unknown);
    }

    #[test]
    fn os_release_id_reads_plain_and_quoted_values() {
        assert_eq!(
            os_release_id("NAME=\"SteamOS\"\nID=steamos\n"),
            Some("steamos".to_owned())
        );
        assert_eq!(
            os_release_id("ID=\"fedora\"\nVERSION_ID=41\n"),
            Some("fedora".to_owned())
        );
        assert_eq!(os_release_id("NAME=Arch\n"), None);
    }
}
