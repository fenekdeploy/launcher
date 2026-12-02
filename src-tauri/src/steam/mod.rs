//! Tiles in Steam: an installation, or the launcher itself, as a non-Steam game
//! in the player's library, with covers the launcher draws.
//!
//! Steam keeps its non-Steam games in `userdata/<account>/config/shortcuts.vdf` and
//! rewrites the file from memory while it runs, so the launcher writes it only while
//! Steam is closed: the player presses "Close Steam and add", the launcher asks Steam to
//! close with its own command (`steam -shutdown`), waits, writes and starts Steam again.
//! Steam's debugging port (what Prism Console turns on) is never touched.
//!
//! - The account is the one that signed in last (`config/loginusers.vdf`).
//! - Our entries are known by their launch options (`--from steam --instance <id>`, or
//!   `--from steam` for the launcher) and the program they run; anything else in the file
//!   is never changed. Before every write the file is copied to `shortcuts.vdf.bak`, and
//!   it is written through a temporary file. A file the launcher does not understand
//!   (`vdf`) is never written.
//! - Covers go into `config/grid` under the tile's app id, marked as ours in the PNG; a
//!   picture there that is not ours is never written over.
//! - Nothing leaves the computer: no SteamGridDB, no network.

pub mod vdf;

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde::Serialize;

use crate::storage::paths::InstanceId;
use vdf::Value;

/// A Steam ID of an individual account is this plus the account's number.
const STEAM_ID_BASE: u64 = 76_561_197_960_265_728;
/// How long Steam has to close.
const CLOSE_WAIT: Duration = Duration::from_secs(20);
/// The longest tile name.
const MAX_NAME: usize = 64;
/// The text chunk that marks a cover as the launcher's.
const COVER_MARK: (&str, &str) = ("Software", "launcher-steam-tile");
/// The launcher's tile's name.
pub const LAUNCHER_NAME: &str = "Fenek Launcher";
/// The file in the data folder that says the player declined the launcher's tile.
pub const DECLINED: &str = "steam-offer-declined";
/// A cover larger than this is refused.
const MAX_COVER_BYTES: usize = 8 * 1024 * 1024;

/// What a tile starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// An installation's game.
    Instance(InstanceId),
    /// The launcher, in the gamepad mode.
    Launcher,
}

impl Target {
    pub fn launch_options(self) -> String {
        match self {
            Self::Instance(id) => format!("--from steam --instance {id}"),
            Self::Launcher => "--from steam".to_owned(),
        }
    }

    fn launch_options_for(self, flatpak: Option<&str>) -> String {
        match flatpak {
            Some(id) => format!("run {id} {}", self.launch_options()),
            None => self.launch_options(),
        }
    }

    fn of(options: &str) -> Option<Self> {
        let rest = if let Some(after) = options.strip_prefix("run ") {
            let (id, tail) = after.split_once(' ')?;
            crate::app_menu::valid_flatpak_id(id)?;
            tail
        } else {
            options
        };
        if rest == "--from steam" {
            return Some(Self::Launcher);
        }
        let id = rest.strip_prefix("--from steam --instance ")?;
        id.parse().ok().map(Self::Instance)
    }
}

/// The pictures of a tile, as PNG files.
#[derive(Debug, Default, Clone)]
pub struct Covers {
    /// The library's tile, 600×900.
    pub portrait: Option<Vec<u8>>,
    /// The wide tile of recent games, 920×430.
    pub wide: Option<Vec<u8>>,
    /// The game page's banner, 1920×620.
    pub hero: Option<Vec<u8>>,
    /// The name over the banner, at most 1280×720.
    pub logo: Option<Vec<u8>>,
    /// The small icon, 256×256.
    pub icon: Option<Vec<u8>>,
}

/// Where Steam keeps one account's files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Steam's own folder.
    pub root: PathBuf,
    /// `userdata/<account>/config`.
    pub config: PathBuf,
}

impl Place {
    fn shortcuts(&self) -> PathBuf {
        self.config.join("shortcuts.vdf")
    }

    fn grid(&self) -> PathBuf {
        self.config.join("grid")
    }
}

/// What the interface is told.
#[derive(Debug, Clone, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct State {
    /// Steam is on this computer with an account.
    pub found: bool,
    /// Steam runs now: adding closes it for a few seconds.
    pub running: bool,
    /// The launcher can close Steam itself (not on macOS: the player quits it).
    pub can_close: bool,
    /// Installations with a tile.
    pub instances: Vec<String>,
    /// The launcher has its own tile.
    pub launcher: bool,
    /// Tiles of ours that run a launcher no longer there (an AppImage moved).
    pub stale: u32,
    /// The computer runs SteamOS (a Steam Deck).
    pub steamos: bool,
    /// The file is not one the launcher understands: nothing is written.
    pub unreadable: bool,
}

/// How adding or removing went.
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Done,
    /// Steam runs and was not to be closed, or did not close.
    SteamOpen,
    NotFound,
    /// The file is not one the launcher understands.
    Unreadable,
    Failed,
}

// ----------------------------------------------------------------- finding Steam

#[cfg(any(target_os = "macos", target_os = "linux"))]
fn home() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
}

/// Steam's own folder on this computer.
pub fn root() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let key = windows_registry::CURRENT_USER
            .open(r"Software\Valve\Steam")
            .ok()?;
        let path = PathBuf::from(key.get_string("SteamPath").ok()?);
        return (path.is_absolute() && path.join("steam.exe").is_file()).then_some(path);
    }
    #[cfg(target_os = "macos")]
    {
        let path = home()?.join("Library/Application Support/Steam");
        return path.join("userdata").is_dir().then_some(path);
    }
    #[cfg(target_os = "linux")]
    {
        let home = home()?;
        return [home.join(".local/share/Steam"), home.join(".steam/steam")]
            .into_iter()
            .filter_map(|p| p.canonicalize().ok())
            .find(|p| p.join("userdata").is_dir());
    }
    #[allow(unreachable_code)]
    None
}

/// The account that signed in last, from `config/loginusers.vdf`.
fn account(root: &Path) -> Option<u32> {
    let path = root.join("config").join("loginusers.vdf");
    let text = read_small(&path)?;
    let top = vdf::read_text(std::str::from_utf8(&text).ok()?)?;
    let Value::Map(users) = top.get("users")? else {
        return None;
    };
    let id_of = |key: &[u8]| -> Option<u32> {
        let id: u64 = std::str::from_utf8(key).ok()?.parse().ok()?;
        u32::try_from(id.checked_sub(STEAM_ID_BASE)?).ok()
    };
    let recent = users
        .iter()
        .find(|(_, user)| user.text("MostRecent") == Some("1"))
        .or_else(|| {
            users.iter().max_by_key(|(_, user)| {
                user.text("Timestamp")
                    .and_then(|t| t.parse::<u64>().ok())
                    .unwrap_or(0)
            })
        })?;
    id_of(&recent.0)
}

/// Steam's folder and the account's files, when Steam is here with an account.
pub fn place() -> Option<Place> {
    let root = root()?;
    place_in(&root)
}

fn place_in(root: &Path) -> Option<Place> {
    let account = account(root)?;
    let config = root
        .join("userdata")
        .join(account.to_string())
        .join("config");
    config.parent().is_some_and(Path::is_dir).then(|| Place {
        root: root.to_owned(),
        config,
    })
}

/// Whether this computer runs SteamOS (`/run/host/etc/os-release` in Flatpak, else `/etc/os-release`).
pub fn steamos() -> bool {
    #[cfg(target_os = "linux")]
    {
        crate::app_menu::host_os_release().is_some_and(|text| os_release_is_steamos(&text))
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

#[cfg(any(target_os = "linux", test))]
fn os_release_is_steamos(text: &str) -> bool {
    crate::app_menu::os_release_id(text).as_deref() == Some("steamos")
}

fn read_small(path: &Path) -> Option<Vec<u8>> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > vdf::MAX_FILE as u64 {
        return None;
    }
    std::fs::read(path).ok()
}

// ----------------------------------------------------------------- Steam running

const PROCESS_NAMES: &[&str] = if cfg!(windows) {
    &["steam.exe"]
} else if cfg!(target_os = "macos") {
    &["steam_osx"]
} else {
    &["steam"]
};

/// Whether Steam runs now.
pub fn running() -> bool {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System};
    let mut system = System::new();
    system.refresh_processes_specifics(ProcessesToUpdate::All, true, ProcessRefreshKind::nothing());
    system.processes().values().any(|p| {
        let name = p.name().to_string_lossy();
        PROCESS_NAMES.iter().any(|n| name.eq_ignore_ascii_case(n))
    })
}

/// Whether the launcher can ask Steam to close (false inside Flatpak: no host-escape grant).
pub fn can_close() -> bool {
    cfg!(windows) || (cfg!(target_os = "linux") && !crate::app_menu::is_flatpak())
}

/// Steam's program, to ask it to close or to start it.
fn steam_program(root: &Path) -> Option<PathBuf> {
    if cfg!(windows) {
        return Some(root.join("steam.exe")).filter(|p| p.is_file());
    }
    if cfg!(target_os = "linux") {
        // The system's `steam` wraps Steam's own script; the script is the fallback.
        return ["/usr/bin/steam", "/usr/games/steam"]
            .iter()
            .map(PathBuf::from)
            .chain(std::iter::once(root.join("steam.sh")))
            .find(|p| p.is_file());
    }
    None
}

fn run_steam(root: &Path, args: &[&str]) -> bool {
    let Some(program) = steam_program(root) else {
        return false;
    };
    std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}

/// Asks Steam to close with its own command and waits for it; true once it is closed.
fn close(root: &Path) -> bool {
    if !can_close() || !run_steam(root, &["-shutdown"]) {
        return false;
    }
    let started = Instant::now();
    while started.elapsed() < CLOSE_WAIT {
        std::thread::sleep(Duration::from_millis(500));
        if !running() {
            // Steam writes its files as it goes: a moment more.
            std::thread::sleep(Duration::from_secs(1));
            return true;
        }
    }
    false
}

/// Starts Steam again after the launcher closed it.
fn reopen(root: &Path) {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("open")
            .args(["-a", "Steam"])
            .spawn();
        return;
    }
    let _ = run_steam(root, &[]);
}

// ----------------------------------------------------------------- the shortcuts file

/// Steam's id of a non-Steam game: the CRC-32 of its program and name, top bit set. It
/// names the tile's covers in `grid`.
pub fn app_id(exe: &str, name: &str) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in exe.as_bytes().iter().chain(name.as_bytes()) {
        crc ^= u32::from(byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc | 0x8000_0000
}

fn safe_path(path: &Path) -> Option<&str> {
    let text = path.to_str()?;
    (!text.contains('"') && !text.chars().any(char::is_control)).then_some(text)
}

fn quoted(path: &Path) -> Option<String> {
    safe_path(path).map(|text| format!("\"{text}\""))
}

fn unquoted(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|t| t.strip_suffix('"'))
        .unwrap_or(text)
}

/// The file's top map, an empty one for no file, or `None` for a file not understood.
fn read_file(path: &Path) -> Option<Value> {
    if !path.exists() {
        return Some(empty());
    }
    let top = vdf::read_binary(&read_small(path)?)?;
    // The top holds `shortcuts`, a map; a file with only the end byte is fine too.
    match top.get("shortcuts") {
        Some(Value::Map(_)) => Some(top),
        None if matches!(&top, Value::Map(items) if items.is_empty()) => Some(empty()),
        _ => None,
    }
}

fn empty() -> Value {
    Value::Map(vec![(b"shortcuts".to_vec(), Value::Map(Vec::new()))])
}

fn entries(top: &mut Value) -> Option<&mut Vec<(Vec<u8>, Value)>> {
    let Value::Map(items) = top else {
        return None;
    };
    items
        .iter_mut()
        .find(|(k, _)| k.eq_ignore_ascii_case(b"shortcuts"))
        .and_then(|(_, v)| match v {
            Value::Map(entries) => Some(entries),
            _ => None,
        })
}

const FLATPAK_BIN: &str = "/usr/bin/flatpak";

/// What an entry of ours starts, when it is ours: its launch options name a target and
/// it runs this launcher (directly, through Flatpak, or an AppImage no longer where it
/// was while this launcher is an AppImage too).
fn ours(entry: &Value, program: &Path) -> Option<(Target, bool)> {
    ours_for(entry, program, crate::app_menu::flatpak_id().as_deref())
}

fn ours_for(entry: &Value, program: &Path, flatpak: Option<&str>) -> Option<(Target, bool)> {
    let target = Target::of(entry.text("LaunchOptions")?)?;
    let exe = Path::new(unquoted(entry.text("Exe")?));
    if let Some(id) = flatpak {
        if exe == Path::new(FLATPAK_BIN) && entry.text("FlatpakAppID") == Some(id) {
            return Some((target, false));
        }
        return None;
    }
    if exe == program {
        return Some((target, false));
    }
    (appimage(exe) && appimage(program) && !exe.exists()).then_some((target, true))
}

fn appimage(path: &Path) -> bool {
    path.extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("appimage"))
}

/// The tiles of ours in a file, and how many run a launcher no longer there.
fn ours_in(top: &Value, program: &Path) -> (Vec<Target>, u32) {
    let mut targets = Vec::new();
    let mut stale = 0;
    if let Some(Value::Map(items)) = top.get("shortcuts") {
        for (_, entry) in items {
            if let Some((target, moved)) = ours(entry, program) {
                targets.push(target);
                stale += u32::from(moved);
            }
        }
    }
    (targets, stale)
}

/// Puts the tile into the file, over our entry for the same target. Its app id.
fn upsert(
    top: &mut Value,
    target: Target,
    name: &str,
    program: &Path,
    grid: &Path,
    has_icon: bool,
) -> Option<u32> {
    upsert_for(
        top,
        target,
        name,
        program,
        grid,
        has_icon,
        crate::app_menu::flatpak_id().as_deref(),
    )
}

fn upsert_for(
    top: &mut Value,
    target: Target,
    name: &str,
    program: &Path,
    grid: &Path,
    has_icon: bool,
    flatpak: Option<&str>,
) -> Option<u32> {
    let (exe, start_dir, flatpak_app_id) = match flatpak {
        Some(id) => (
            quoted(Path::new(FLATPAK_BIN))?,
            quoted(Path::new("/usr/bin"))?,
            id,
        ),
        None => (quoted(program)?, quoted(program.parent()?)?, ""),
    };
    let name: String = name
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NAME)
        .collect();
    let name = if name.trim().is_empty() {
        "Minecraft".to_owned()
    } else {
        name
    };
    let entries = entries(top)?;
    let at = entries
        .iter()
        .position(|(_, e)| ours_for(e, program, flatpak).is_some_and(|(t, _)| t == target));
    // A tile keeps its id, so its covers and play time stay with it.
    let app = at
        .and_then(|i| entries[i].1.int("appid"))
        .unwrap_or_else(|| app_id(&exe, &name));
    // Steam's library list reads `icon` from shortcuts.vdf: point it at the crisp 256 px
    // grid icon when one is present (falling back to the executable otherwise).
    let icon_file = grid.join(format!("{app}_icon.png"));
    let icon = if has_icon || icon_file.is_file() {
        safe_path(&icon_file).unwrap_or_else(|| unquoted(&exe))
    } else {
        unquoted(&exe)
    };
    let entry = Value::Map(vec![
        (b"appid".to_vec(), Value::Int(app)),
        (b"AppName".to_vec(), Value::str(&name)),
        (b"Exe".to_vec(), Value::str(&exe)),
        (b"StartDir".to_vec(), Value::str(&start_dir)),
        (b"icon".to_vec(), Value::str(icon)),
        (b"ShortcutPath".to_vec(), Value::str("")),
        (
            b"LaunchOptions".to_vec(),
            Value::str(&target.launch_options_for(flatpak)),
        ),
        (b"IsHidden".to_vec(), Value::Int(0)),
        (b"AllowDesktopConfig".to_vec(), Value::Int(1)),
        (b"AllowOverlay".to_vec(), Value::Int(1)),
        (b"OpenVR".to_vec(), Value::Int(0)),
        (b"Devkit".to_vec(), Value::Int(0)),
        (b"DevkitGameID".to_vec(), Value::str("")),
        (b"DevkitOverrideAppID".to_vec(), Value::Int(0)),
        (b"LastPlayTime".to_vec(), Value::Int(0)),
        (b"FlatpakAppID".to_vec(), Value::str(flatpak_app_id)),
        (b"tags".to_vec(), Value::Map(Vec::new())),
    ]);
    match at {
        Some(i) => {
            // Its play time stays.
            let last = entries[i].1.int("LastPlayTime").unwrap_or(0);
            let mut entry = entry;
            if let Value::Map(fields) = &mut entry
                && let Some(field) = fields.iter_mut().find(|(k, _)| k == b"LastPlayTime")
            {
                field.1 = Value::Int(last);
            }
            entries[i].1 = entry;
        }
        None => entries.push((Vec::new(), entry)),
    }
    renumber(entries);
    Some(app)
}

/// Takes our tile for `target` out of the file. Its app id.
fn take_out(top: &mut Value, target: Target, program: &Path) -> Option<u32> {
    let entries = entries(top)?;
    let at = entries
        .iter()
        .position(|(_, e)| ours(e, program).is_some_and(|(t, _)| t == target))?;
    let app = entries[at].1.int("appid");
    entries.remove(at);
    renumber(entries);
    app
}

/// Points our tiles that run a launcher no longer there at this one.
fn point_at(top: &mut Value, program: &Path) -> u32 {
    let (Some(exe), Some(start_dir)) = (quoted(program), program.parent().and_then(quoted)) else {
        return 0;
    };
    let Some(entries) = entries(top) else {
        return 0;
    };
    let mut fixed = 0;
    for (_, entry) in entries.iter_mut() {
        if !ours(entry, program).is_some_and(|(_, moved)| moved) {
            continue;
        }
        let old_exe = entry.text("Exe").map(unquoted).map(str::to_owned);
        if let Value::Map(fields) = entry {
            for (key, value) in fields.iter_mut() {
                if key.eq_ignore_ascii_case(b"Exe") {
                    *value = Value::str(&exe);
                } else if key.eq_ignore_ascii_case(b"StartDir") {
                    *value = Value::str(&start_dir);
                } else if key.eq_ignore_ascii_case(b"icon") {
                    // Keep a grid icon or custom icon path; only repoint an icon that named the old executable.
                    let current = match value {
                        Value::Str(bytes) => std::str::from_utf8(bytes).ok(),
                        _ => None,
                    };
                    if current.is_none_or(|c| c.is_empty() || old_exe.as_deref() == Some(c)) {
                        *value = Value::str(unquoted(&exe));
                    }
                }
            }
            fixed += 1;
        }
    }
    fixed
}

/// Steam numbers its entries 0, 1, 2…
fn renumber(entries: &mut [(Vec<u8>, Value)]) {
    for (i, (key, _)) in entries.iter_mut().enumerate() {
        *key = i.to_string().into_bytes();
    }
}

/// Writes the file: a copy of the old one first, then through a temporary file.
fn write_file(path: &Path, top: &Value) -> std::io::Result<()> {
    let bytes = vdf::write_binary(top).ok_or_else(|| std::io::Error::other("not writable"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if path.is_file() {
        std::fs::copy(path, path.with_extension("vdf.bak"))?;
    }
    crate::storage::atomic::write(path, &bytes)
}

// ----------------------------------------------------------------- covers

/// The size a cover must have: exact, or at most for the logo.
fn cover_size(kind: &str) -> (u32, u32, bool) {
    match kind {
        "p" => (600, 900, true),
        "" => (920, 430, true),
        "_hero" => (1920, 620, true),
        "_logo" => (1280, 720, false),
        _ => (256, 256, true),
    }
}

/// A cover from the interface, checked and written again as RGBA with our mark.
fn cover_png(bytes: &[u8], kind: &str) -> Option<Vec<u8>> {
    if bytes.len() > MAX_COVER_BYTES {
        return None;
    }
    let (width, height, exact) = cover_size(kind);
    let mut decoder = png::Decoder::new_with_limits(
        std::io::Cursor::new(bytes),
        png::Limits {
            bytes: 64 * 1024 * 1024,
        },
    );
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().ok()?;
    let (w, h) = (reader.info().width, reader.info().height);
    let fits = if exact {
        w == width && h == height
    } else {
        (1..=width).contains(&w) && (1..=height).contains(&h)
    };
    if !fits {
        return None;
    }
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut pixels).ok()?;
    if frame.color_type != png::ColorType::Rgba || frame.bit_depth != png::BitDepth::Eight {
        return None;
    }
    pixels.truncate(frame.buffer_size());
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .add_text_chunk(COVER_MARK.0.to_owned(), COVER_MARK.1.to_owned())
        .ok()?;
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&pixels).ok()?;
    writer.finish().ok()?;
    Some(out)
}

/// Whether the picture at `path` is a cover of ours.
fn our_cover(path: &Path) -> bool {
    let Some(bytes) = std::fs::metadata(path)
        .ok()
        .filter(|m| m.is_file() && m.len() <= MAX_COVER_BYTES as u64)
        .and_then(|_| std::fs::read(path).ok())
    else {
        return false;
    };
    let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.read_info().is_ok_and(|reader| {
        reader
            .info()
            .uncompressed_latin1_text
            .iter()
            .any(|t| t.keyword == COVER_MARK.0 && t.text == COVER_MARK.1)
    })
}

const COVER_KINDS: [&str; 5] = ["p", "", "_hero", "_logo", "_icon"];

/// Validates and re-encodes every provided cover with our mark.
fn prepare_covers(covers: &Covers) -> Vec<(&'static str, Vec<u8>)> {
    let pictures = [
        &covers.portrait,
        &covers.wide,
        &covers.hero,
        &covers.logo,
        &covers.icon,
    ];
    COVER_KINDS
        .iter()
        .zip(pictures)
        .filter_map(|(&kind, picture)| {
            let png = picture.as_deref().and_then(|b| cover_png(b, kind))?;
            Some((kind, png))
        })
        .collect()
}

/// Writes the prepared covers: over none, or over ours only.
fn write_prepared_covers(grid: &Path, app: u32, prepared: &[(&str, Vec<u8>)]) {
    if prepared.is_empty() || std::fs::create_dir_all(grid).is_err() {
        return;
    }
    for (kind, png) in prepared {
        let path = grid.join(format!("{app}{kind}.png"));
        if path.exists() && !our_cover(&path) {
            continue;
        }
        let _ = crate::storage::atomic::write(&path, png);
    }
}

/// Removes the covers of ours of a tile taken out.
fn remove_covers(grid: &Path, app: u32) {
    for kind in COVER_KINDS {
        let path = grid.join(format!("{app}{kind}.png"));
        if our_cover(&path) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

// ----------------------------------------------------------------- what the interface asks

/// Steam's state on this computer, for `program` (the launcher Steam would run).
pub fn state(program: Option<&Path>) -> State {
    let mut state = State {
        steamos: steamos(),
        can_close: can_close(),
        ..State::default()
    };
    let (Some(place), Some(program)) = (place(), program) else {
        return state;
    };
    state.found = true;
    state.running = running();
    match read_file(&place.shortcuts()) {
        None => state.unreadable = true,
        Some(top) => {
            let (targets, stale) = ours_in(&top, program);
            state.stale = stale;
            for target in targets {
                match target {
                    Target::Launcher => state.launcher = true,
                    Target::Instance(id) => state.instances.push(id.to_string()),
                }
            }
        }
    }
    state
}

/// What a change to the file does.
pub enum Change<'a> {
    Add {
        target: Target,
        name: &'a str,
        covers: &'a Covers,
    },
    Remove(Target),
    /// Points tiles at this launcher after it moved.
    Fix,
}

/// Changes the file: closes Steam first when it runs and `close` allows, and starts it
/// again after.
pub fn change(program: Option<&Path>, change: &Change<'_>, close_steam: bool) -> Outcome {
    let (Some(place), Some(program)) = (place(), program) else {
        return Outcome::NotFound;
    };
    let mut closed = false;
    if running() {
        if !close_steam || !close(&place.root) {
            return Outcome::SteamOpen;
        }
        closed = true;
    }
    let outcome = change_at(&place, program, change);
    if closed {
        reopen(&place.root);
    }
    outcome
}

fn change_at(place: &Place, program: &Path, change: &Change<'_>) -> Outcome {
    let path = place.shortcuts();
    let Some(mut top) = read_file(&path) else {
        return Outcome::Unreadable;
    };
    let grid = place.grid();
    let mut removed = None;
    let mut added = None;
    match change {
        Change::Add {
            target,
            name,
            covers,
        } => {
            let prepared = prepare_covers(covers);
            let has_icon = prepared.iter().any(|(kind, _)| *kind == "_icon");
            match upsert(&mut top, *target, name, program, &grid, has_icon) {
                Some(app) => added = Some((app, prepared)),
                None => return Outcome::Failed,
            }
        }
        Change::Remove(target) => match take_out(&mut top, *target, program) {
            Some(app) => removed = Some(app),
            None => return Outcome::Done,
        },
        Change::Fix => {
            if point_at(&mut top, program) == 0 {
                return Outcome::Done;
            }
        }
    }
    if write_file(&path, &top).is_err() {
        return Outcome::Failed;
    }
    if let Some((app, prepared)) = added {
        write_prepared_covers(&grid, app, &prepared);
    }
    if let Some(app) = removed {
        remove_covers(&grid, app);
    }
    Outcome::Done
}

/// What leaving the computer did to Steam.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Left {
    /// Tiles of ours taken out, in every account on this computer.
    pub removed: u32,
    /// Tiles of ours that stay because Steam runs and rewrites its file.
    pub open: u32,
}

/// The most accounts looked at in `userdata`.
const MAX_ACCOUNTS: usize = 64;

/// Takes every tile of ours that runs `program` (or an AppImage of ours no longer there)
/// out of every account's file, with its covers, when the launcher leaves this computer
/// Steam is never closed for it: while it runs, the tiles are counted as left.
/// After a good write the copy made before it (`shortcuts.vdf.bak`, ours) goes too.
pub fn leave(program: &Path) -> Left {
    let Some(root) = root() else {
        return Left::default();
    };
    leave_in(&root, program, running)
}

fn leave_in(root: &Path, program: &Path, running: impl Fn() -> bool) -> Left {
    let mut left = Left::default();
    let Ok(accounts) = std::fs::read_dir(root.join("userdata")) else {
        return left;
    };
    let mut open = None;
    for account in accounts.filter_map(Result::ok).take(MAX_ACCOUNTS) {
        let name = account.file_name();
        if !name.to_str().is_some_and(|n| n.parse::<u32>().is_ok())
            || !account.file_type().is_ok_and(|t| t.is_dir())
        {
            continue;
        }
        let place = Place {
            root: root.to_owned(),
            config: account.path().join("config"),
        };
        let path = place.shortcuts();
        if !path.is_file() {
            continue;
        }
        let Some(mut top) = read_file(&path) else {
            continue;
        };
        let (targets, _) = ours_in(&top, program);
        if targets.is_empty() {
            continue;
        }
        let count = u32::try_from(targets.len()).unwrap_or(u32::MAX);
        if *open.get_or_insert_with(&running) {
            left.open = left.open.saturating_add(count);
            continue;
        }
        let apps: Vec<u32> = targets
            .iter()
            .filter_map(|t| take_out(&mut top, *t, program))
            .collect();
        if write_file(&path, &top).is_err() {
            left.open = left.open.saturating_add(count);
            continue;
        }
        if read_file(&path).is_some() {
            let _ = std::fs::remove_file(path.with_extension("vdf.bak"));
        }
        for app in apps {
            remove_covers(&place.grid(), app);
        }
        left.removed = left.removed.saturating_add(count);
    }
    left
}

#[cfg(test)]
mod tests;
