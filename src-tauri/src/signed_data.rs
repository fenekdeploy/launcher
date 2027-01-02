//! Signed data from the update server: lists the launcher is built with that
//! can change without a launcher update.
//!
//! Each kind is one file at `https://upd.lapi.sh/v1/signed/<kind>.json`, as
//! `{list, signature}`: `list` is the exact signed text of `{kind, serial, expires,
//! data}`, `signature` a minisign signature with the update key whose trusted comment
//! names the kind and the serial. CI signs it (the "Launcher data" workflow, with
//! the update service's own tool) when the repository's copy changes on main and again every
//! month; the key never goes on the server.
//!
//! The launcher asks for every kind with the update check, takes a file only when the
//! signature verifies with the built-in public key, the comment and the list name this
//! kind and the serial, the serial is higher than the one it has, and the list holds
//! (at most [`MAX_VALID_SECONDS`]), and keeps it in `shared/signed/<kind>.json`. A kept
//! file is read and checked again at the next start. What `data` holds is checked by
//! its own reader as strictly as the built-in copy ([`phone_runtimes`],
//! [`compat_mesa`]); when there is no file, it is damaged, it has expired or its reader
//! refuses it, the launcher uses what it was built with. Nothing about the player is
//! sent: each request is a plain GET of one file.

use std::collections::BTreeMap;
use std::io::Read as _;
use std::sync::{Arc, Mutex, RwLock};

use base64::Engine as _;
use serde::Deserialize;
use serde_json::Value;

use crate::download::resolve_managed_path;
use crate::error::ErrorCode;
use crate::net::{PublicClient, SourcePolicy};
use crate::storage::paths::DataRoot;

/// The kinds there are, and the most bytes each signed file may have (the server's
/// bounds are the same).
pub const KINDS: &[(&str, u64)] = &[
    // The phone's downloadable Javas: `shared/phone-runtimes.json`.
    ("phone-runtimes", 32 * 1024),
    // Mesa for compatibility mode: `data/compat-mesa.txt` and its licenses.
    ("compat-mesa", 96 * 1024),
    // The launcher's own Java helpers: the legacy tweaker and the compat agent.
    ("launcher-jars", 512 * 1024),
    // Mod IDs the launcher knows more of: `shared/mod-knowledge.json`.
    ("mod-knowledge", 32 * 1024),
    // Hardware thresholds the phone lab and players' numbers tune: `shared/tuning.json`.
    ("tuning", 8 * 1024),
    // More patterns for the causes of a crash the launcher knows: `shared/crash-patterns.json`.
    ("crash-patterns", 64 * 1024),
    // The error codes and languages the site has help pages for: `shared/help-errors.json`.
    ("help-pages", 8 * 1024),
    // The game's languages and the launcher tags that pick each:
    // `shared/game-languages.json`.
    ("game-languages", 64 * 1024),
    // The automatic percent of each phone chip's family, approved in the panel.
    ("phone-auto", 4 * 1024),
    // Parts of steady frames turned off for some phones: `shared/phone-pace.json`.
    ("phone-pace", 16 * 1024),
    // The safe chat's word lists: `shared/chat-guard.json`.
    ("chat-guard", 64 * 1024),
    // The servers a game the launcher starts will not connect to: kept in the
    // owner's panel and signed every hour it changed, in place of Mojang's list.
    ("blocked-servers", 1024 * 1024),
    // The phones whose 26.2+ games draw with Vulkan: `shared/phone-vulkan.json`.
    ("phone-vulkan", 16 * 1024),
    // Folder names that mark a cloud's folder: `shared/risky-folders.json`.
    ("risky-folders", 16 * 1024),
    // The words free Minecraft nicks are made of: `shared/nick-words.json`.
    ("nick-words", 32 * 1024),
    // Mesa for zink on Adreno phones (stage 8): `shared/phone-mesa.json`.
    ("phone-mesa", 16 * 1024),
    // Native libraries a phone's game needs that its APK lacks:
    // `shared/phone-natives.json`.
    ("phone-natives", 16 * 1024),
    // Libraries that mods carry only for computers, built for phones:
    // `shared/phone-mod-libraries.json`.
    ("phone-mod-libraries", 128 * 1024),
    // The LabyMod builds the launcher installs, every file pinned:
    // `shared/labymod.json`. One with no builds turns LabyMod off.
    ("labymod", 256 * 1024),
    // What Smooth play puts in for each bottleneck: `shared/smooth-plan.json`.
    ("smooth-plan", 16 * 1024),
    // Policy for the BMCLAPI public mirror: `shared/public-mirror.json`.
    ("public-mirror", 4 * 1024),
    // Fixed launcher external links (locked strictly to built-in hosts): `shared/external-links.json`.
    ("external-links", 8 * 1024),
    // Pinned lwjgl3ify companion mods and libraries: `shared/lwjgl3ify-mods.json`.
    ("lwjgl3ify-mods", 16 * 1024),
    // Pinned LiteLoader builds and libraries: `shared/liteloader.json`.
    ("liteloader", 32 * 1024),
    // Pinned ModLoader builds: `shared/modloader.json`.
    ("modloader", 64 * 1024),
    // Catalog server build limits: `shared/server-builds.json`.
    ("server-builds", 4 * 1024),
    // Upstream metadata and Maven endpoints: `shared/upstream-endpoints.json`.
    ("upstream-endpoints", 8 * 1024),
    // Discord Rich Presence kill-switch and optional App ID: `shared/discord-config.json`.
    ("discord-config", 2 * 1024),
    // The launcher's own achievements and their rules: `shared/achievements.json`.
    ("achievements", 1024 * 1024),
    // The help's guides' screens Fenek shows: `shared/help-guide.json`.
    ("help-guide", 96 * 1024),
    // The natives games on desktop Linux on ARM run with:
    // `shared/linux-arm-natives.json`.
    ("linux-arm-natives", 64 * 1024),
    // Graphics cards that cannot run the game as they are, of every maker:
    // `shared/graphics-cards.json`.
    ("graphics-cards", 16 * 1024),
    // Mod versions known to break the game, as the crash service keeps them
    // once a person confirmed each.
    ("broken-mods", 256 * 1024),
    // Graphics driver versions known to crash the game, as the stats service
    // keeps them once a thread or the owner listed each.
    ("broken-drivers", 64 * 1024),
    // Loader builds this launcher would refuse to install:
    // `shared/refused-builds.json`.
    ("refused-builds", 128 * 1024),
    // The loaders' installer tools whose steps the launcher does itself:
    // `shared/loader-tools.json`.
    ("loader-tools", 32 * 1024),
    // The Studio mods' filming worlds, fetched only for their window ([`ON_DEMAND`]).
    ("filming", 512 * 1024),
];
/// The phone's Javas.
pub const PHONE_RUNTIMES: &str = "phone-runtimes";
/// Mesa for compatibility mode.
pub const COMPAT_MESA: &str = "compat-mesa";
/// The launcher's own Java helpers.
pub const LAUNCHER_JARS: &str = "launcher-jars";
/// Mod IDs the launcher knows more of.
pub const MOD_KNOWLEDGE: &str = "mod-knowledge";
/// Hardware thresholds.
pub const TUNING: &str = "tuning";
/// More crash patterns.
pub const CRASH_PATTERNS: &str = "crash-patterns";
/// Help pages on the site.
pub const HELP_PAGES: &str = "help-pages";
/// The game's languages.
pub const GAME_LANGUAGES: &str = "game-languages";
/// The automatic percent by chip.
pub const PHONE_AUTO: &str = "phone-auto";
/// Parts of steady frames turned off for some phones.
pub const PHONE_PACE: &str = "phone-pace";
/// The safe chat's word lists.
pub const CHAT_GUARD: &str = "chat-guard";
/// The game's closed servers.
pub const BLOCKED_SERVERS: &str = "blocked-servers";
/// The phones whose games draw with Vulkan.
pub const PHONE_VULKAN: &str = "phone-vulkan";
/// Folder names that mark a cloud's folder.
pub const RISKY_FOLDERS: &str = "risky-folders";
/// Mesa for zink on Adreno phones.
pub const PHONE_MESA: &str = "phone-mesa";
/// Native libraries a phone's game needs that its APK lacks.
pub const PHONE_NATIVES: &str = "phone-natives";
/// Libraries that mods carry only for computers, built for phones.
pub const PHONE_MOD_LIBRARIES: &str = "phone-mod-libraries";
/// The LabyMod builds the launcher installs.
pub const LABYMOD: &str = "labymod";
/// What Smooth play puts in for each bottleneck.
pub const SMOOTH_PLAN: &str = "smooth-plan";
/// Policy for the BMCLAPI public mirror.
pub const PUBLIC_MIRROR: &str = "public-mirror";
/// Destination URLs for fixed launcher external links.
pub const EXTERNAL_LINKS: &str = "external-links";
/// Pinned lwjgl3ify companion mods and libraries.
pub const LWJGL3IFY_MODS: &str = "lwjgl3ify-mods";
/// Pinned LiteLoader builds and libraries.
pub const LITELOADER: &str = "liteloader";
/// Pinned ModLoader builds.
pub const MODLOADER: &str = "modloader";
/// Catalog server build limits.
pub const SERVER_BUILDS: &str = "server-builds";
/// Upstream metadata and Maven endpoints.
pub const UPSTREAM_ENDPOINTS: &str = "upstream-endpoints";
/// Discord Rich Presence configuration.
pub const DISCORD_CONFIG: &str = "discord-config";
/// The help's guides' screens.
pub const HELP_GUIDE: &str = "help-guide";
/// The natives games on desktop Linux on ARM run with.
pub const LINUX_ARM_NATIVES: &str = "linux-arm-natives";
/// Graphics cards that cannot run the game as they are.
pub const GRAPHICS_CARDS: &str = "graphics-cards";
/// Mod versions known to break the game.
pub const BROKEN_MODS: &str = "broken-mods";
/// Graphics driver versions known to crash the game.
pub const BROKEN_DRIVERS: &str = "broken-drivers";
/// Loader builds the launcher would refuse to install.
pub const REFUSED_BUILDS: &str = "refused-builds";
/// The loaders' installer tools whose steps the launcher does itself.
pub const LOADER_TOOLS: &str = "loader-tools";
/// The Studio mods' filming worlds.
pub const FILMING: &str = "filming";
/// Kinds only a few people need: [`refresh`] leaves them out, and [`refresh_one`] asks for one
/// when its window opens.
const ON_DEMAND: &[&str] = &[FILMING];
/// Where they are on the update server: `<PATH_PREFIX><kind>.json`.
pub const PATH_PREFIX: &str = "/v1/signed/";
/// The serial index on the update server (`{"serials": {"<kind>": <serial>}}`).
pub const INDEX_PATH: &str = "/v1/signed/index.json";
/// Hard upper bound for `INDEX_PATH`.
const MAX_INDEX_BYTES: usize = 4 * 1024;
/// Where the launcher keeps them under DATA_ROOT.
const KEPT_DIR: &str = "shared/signed";
/// The longest a signed file holds; the workflow signs again every month.
pub const MAX_VALID_SECONDS: u64 = 120 * 24 * 60 * 60;

/// Whether `kind` is ever read on this operating system.
///
/// Skipping OS-irrelevant kinds avoids fetching ~225 KiB of desktop-only data
/// on Android and avoids fetching Android/Windows-only kinds on other desktop
/// systems, while keeping `KINDS` and `is_path` complete across platforms.
pub fn active_on_this_platform(kind: &str) -> bool {
    match kind {
        PHONE_RUNTIMES | PHONE_AUTO | PHONE_PACE | PHONE_VULKAN | PHONE_MESA | PHONE_NATIVES
        | PHONE_MOD_LIBRARIES => crate::smooth::PHONE,
        COMPAT_MESA | GRAPHICS_CARDS | BROKEN_DRIVERS => cfg!(windows),
        LINUX_ARM_NATIVES => {
            !crate::smooth::PHONE && cfg!(all(target_os = "linux", target_arch = "aarch64"))
        }
        LABYMOD | RISKY_FOLDERS => !crate::smooth::PHONE,
        _ => true,
    }
}

fn max_bytes(kind: &str) -> Option<u64> {
    KINDS.iter().find(|(k, _)| *k == kind).map(|(_, max)| *max)
}

/// The update server's path of a kind's file: only the kinds above have one.
pub fn is_path(path: &str) -> bool {
    path.strip_prefix(PATH_PREFIX)
        .and_then(|rest| rest.strip_suffix(".json"))
        .is_some_and(|kind| max_bytes(kind).is_some())
}

#[derive(Deserialize)]
struct Envelope {
    list: String,
    signature: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    kind: String,
    serial: u64,
    expires: u64,
    data: Value,
}

/// A verified file.
#[derive(Debug, Clone, PartialEq)]
pub struct Signed {
    pub serial: u64,
    pub expires: u64,
    pub data: Value,
}

/// The file of `kind` in `bytes` when its signature verifies with `public_key`
/// (Tauri's base64 form), the signature and the list name this kind and serial, and
/// the list holds at `now`.
pub fn verify(public_key: &str, kind: &str, bytes: &[u8], now: u64) -> Option<Signed> {
    let max = max_bytes(kind)?;
    if bytes.len() as u64 > max {
        return None;
    }
    let envelope: Envelope = serde_json::from_slice(bytes).ok()?;
    let b64 = |s: &str| {
        base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let key = minisign_verify::PublicKey::decode(&b64(public_key)?).ok()?;
    let signature = minisign_verify::Signature::decode(&b64(&envelope.signature)?).ok()?;
    key.verify(envelope.list.as_bytes(), &signature, false)
        .ok()?;
    let list: List = serde_json::from_str(&envelope.list).ok()?;
    let field = |name: &str| {
        signature
            .trusted_comment()
            .split('\t')
            .find_map(|f| f.strip_prefix(name))
    };
    let named = list.kind == kind
        && field("kind:") == Some(kind)
        && field("serial:") == Some(list.serial.to_string().as_str());
    let holds = list.serial > 0
        && list.expires > list.serial
        && list.expires - list.serial <= MAX_VALID_SECONDS
        && list.expires > now;
    (named && holds).then_some(Signed {
        serial: list.serial,
        expires: list.expires,
        data: list.data,
    })
}

/// A file in use: its serial, when it stops holding, and its data.
type InUse = (u64, u64, Arc<Value>);

/// The files in use, by kind. A file taken stays for the rest of the run unless a
/// newer one comes.
static IN_USE: RwLock<BTreeMap<&'static str, InUse>> = RwLock::new(BTreeMap::new());

fn kind_name(kind: &str) -> Option<&'static str> {
    KINDS.iter().find(|(k, _)| *k == kind).map(|(k, _)| *k)
}

fn serial_in_use(kind: &str) -> Option<u64> {
    IN_USE.read().ok()?.get(kind).map(|(serial, _, _)| *serial)
}

fn use_signed(kind: &str, signed: Signed) -> bool {
    let Some(name) = kind_name(kind) else {
        return false;
    };
    {
        let Ok(mut map) = IN_USE.write() else {
            return false;
        };
        if map
            .get(name)
            .is_some_and(|(serial, _, _)| signed.serial <= *serial)
        {
            return false;
        }
        map.insert(name, (signed.serial, signed.expires, Arc::new(signed.data)));
    }
    if name == PUBLIC_MIRROR {
        crate::public_mirror::shared().apply_policy();
    }
    true
}

/// The data of `kind` in use, while it holds; `None` means the built-in copy.
pub fn current(kind: &str) -> Option<Arc<Value>> {
    current_at(kind, now())
}

fn current_at(kind: &str, now: u64) -> Option<Arc<Value>> {
    let map = IN_USE.read().ok()?;
    let (_, expires, data) = map.get(kind)?;
    (*expires > now).then(|| Arc::clone(data))
}

pub(crate) fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn kept_path(root: &DataRoot, kind: &str) -> Option<std::path::PathBuf> {
    resolve_managed_path(root, &format!("{KEPT_DIR}/{kind}.json")).ok()
}

/// Uses the files kept on disk that verify and still hold.
pub fn load_kept(root: &DataRoot, public_key: &str) {
    for (kind, max) in KINDS {
        if !active_on_this_platform(kind) {
            continue;
        }
        let Some(path) = kept_path(root, kind) else {
            continue;
        };
        let mut bytes = Vec::new();
        let read = std::fs::File::open(path)
            .and_then(|f| f.take(max + 1).read_to_end(&mut bytes))
            .is_ok();
        if read && let Some(signed) = verify(public_key, kind, &bytes, now()) {
            use_signed(kind, signed);
        }
    }
}

/// What [`take`] did with a fetched file.
#[derive(Debug, PartialEq, Eq)]
pub enum Taken {
    /// Kept and in use: newer than the one before.
    New,
    /// Not newer than the file in use.
    Same,
    /// Not signed with the update key as this kind, or expired.
    Refused,
}

/// Keeps `bytes` and uses them when they verify as `kind` and are newer.
pub fn take(root: &DataRoot, public_key: &str, kind: &str, bytes: &[u8], now: u64) -> Taken {
    let Some(signed) = verify(public_key, kind, bytes, now) else {
        return Taken::Refused;
    };
    if serial_in_use(kind).is_some_and(|serial| signed.serial <= serial) {
        return Taken::Same;
    }
    let Some(path) = kept_path(root, kind) else {
        return Taken::Refused;
    };
    let written = path
        .parent()
        .is_some_and(|dir| std::fs::create_dir_all(dir).is_ok())
        && crate::storage::atomic::write(&path, bytes).is_ok();
    if written && use_signed(kind, signed) {
        Taken::New
    } else {
        Taken::Same
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SignedIndex {
    serials: BTreeMap<String, u64>,
}

/// Cached ETag and last parsed serials from `INDEX_PATH`.
type IndexCache = (Option<String>, BTreeMap<String, u64>);
static INDEX_CACHE: Mutex<Option<IndexCache>> = Mutex::new(None);

fn parse_index(bytes: &[u8]) -> Option<BTreeMap<String, u64>> {
    if bytes.len() > MAX_INDEX_BYTES {
        return None;
    }
    let parsed: SignedIndex = serde_json::from_slice(bytes).ok()?;
    Some(parsed.serials)
}

/// Whether the index names a serial of `kind` newer than the active verified copy, or that
/// copy is missing or expired.
fn is_newer(serials: &BTreeMap<String, u64>, kind: &str, at: u64) -> bool {
    serials.get(kind).is_some_and(|&index_serial| {
        index_serial > 0
            && (current_at(kind, at).is_none()
                || serial_in_use(kind).is_none_or(|in_use| index_serial > in_use))
    })
}

/// The platform-active `(kind, max_bytes)` entries every launcher keeps up to date and that
/// have something newer.
fn kinds_to_fetch(serials: &BTreeMap<String, u64>, at: u64) -> Vec<(&'static str, u64)> {
    KINDS
        .iter()
        .copied()
        .filter(|(kind, _)| {
            active_on_this_platform(kind)
                && !ON_DEMAND.contains(kind)
                && is_newer(serials, kind, at)
        })
        .collect()
}

/// Fetches `/v1/signed/index.json` with `If-None-Match` and gzip. Returns the
/// serial map on `200 OK` or `304 Not Modified`, or `None` when unreachable or invalid.
async fn fetch_index(client: &PublicClient) -> Option<BTreeMap<String, u64>> {
    let url = SourcePolicy::Routes
        .check(&format!(
            "{}{INDEX_PATH}",
            crate::routes::base(crate::routes::Service::Upd)
        ))
        .ok()?;
    let cached_etag = INDEX_CACHE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .and_then(|(etag, _)| etag.clone());
    let (status, headers, body) = client
        .fetch_document(
            &url,
            |mut req| {
                req = req.timeout(std::time::Duration::from_secs(20));
                if let Some(etag) = cached_etag.as_deref() {
                    req = req.header(reqwest::header::IF_NONE_MATCH, etag);
                }
                req
            },
            MAX_INDEX_BYTES,
        )
        .await
        .ok()?;
    if status == reqwest::StatusCode::NOT_MODIFIED {
        return INDEX_CACHE
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|(_, serials)| serials.clone());
    }
    if status != reqwest::StatusCode::OK {
        return None;
    }
    let serials = parse_index(&body)?;
    let etag = PublicClient::etag_header(&headers);
    *INDEX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((etag, serials.clone()));
    Some(serials)
}

/// Asks the update server, on the way in use, for `/v1/signed/index.json` and
/// fetches only platform-active kinds with a newer serial, keeping each as
/// [`take`] says.
pub async fn refresh(
    root: &DataRoot,
    client: &PublicClient,
    public_key: &str,
) -> Vec<(&'static str, Taken)> {
    let Some(serials) = fetch_index(client).await else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (kind, max) in kinds_to_fetch(&serials, now()) {
        if let Some(taken) = fetch_and_take(root, client, public_key, kind, max).await {
            out.push((kind, taken));
        }
    }
    out
}

/// Brings one kind of [`ON_DEMAND`] up to date, for the window that is about to read it.
/// Without an answer the copy kept from the last time stays in use.
pub async fn refresh_one(
    root: &DataRoot,
    client: &PublicClient,
    public_key: &str,
    kind: &'static str,
) {
    let Some(serials) = fetch_index(client).await else {
        return;
    };
    if let Some(max) = max_bytes(kind).filter(|_| is_newer(&serials, kind, now())) {
        fetch_and_take(root, client, public_key, kind, max).await;
    }
}

async fn fetch_and_take(
    root: &DataRoot,
    client: &PublicClient,
    public_key: &str,
    kind: &'static str,
    max: u64,
) -> Option<Taken> {
    let Some(bytes) = fetch(client, kind, max).await? else {
        return Some(Taken::Refused);
    };
    let (root, key) = (root.clone(), public_key.to_owned());
    Some(
        tokio::task::spawn_blocking(move || take(&root, &key, kind, &bytes, now()))
            .await
            .unwrap_or(Taken::Same),
    )
}

/// The file's bytes; `Some(None)` when it is larger than its bound.
async fn fetch(client: &PublicClient, kind: &str, max: u64) -> Option<Option<Vec<u8>>> {
    let url = SourcePolicy::Routes
        .check(&format!(
            "{}{PATH_PREFIX}{kind}.json",
            crate::routes::base(crate::routes::Service::Upd)
        ))
        .ok()?;
    match client
        .fetch_document(
            &url,
            |req| req.timeout(std::time::Duration::from_secs(30)),
            usize::try_from(max).unwrap_or(usize::MAX),
        )
        .await
    {
        Ok((reqwest::StatusCode::OK, _, bytes)) => Some(Some(bytes)),
        Ok(_) => None,
        Err(error) if error.code == ErrorCode::UnsupportedVersionMetadata => Some(None),
        Err(_) => None,
    }
}

/// The phone's Javas: `data` is `shared/phone-runtimes.json` as it is.
pub mod phone_runtimes {
    /// The list's text in use, when a signed one holds.
    pub fn text() -> Option<String> {
        let data = super::current(super::PHONE_RUNTIMES)?;
        data.get("runtimes")?;
        serde_json::to_string(&*data).ok()
    }
}

/// Mesa for compatibility mode: `data` is `{"pins": <data/compat-mesa.txt>,
/// "licenses": <data/compat-mesa-licenses.txt>}`.
pub mod compat_mesa {
    /// The most characters the licenses may have.
    pub const MAX_LICENSES: usize = 64 * 1024;

    /// The pins' text and their licenses in use, when a signed file holds.
    pub fn texts() -> Option<(String, String)> {
        let data = super::current(super::COMPAT_MESA)?;
        let pins = data.get("pins")?.as_str()?;
        let licenses = data.get("licenses")?.as_str()?;
        (pins.len() <= 16 * 1024 && !licenses.is_empty() && licenses.len() <= MAX_LICENSES)
            .then(|| (pins.to_owned(), licenses.to_owned()))
    }
}

/// The launcher's own Java helpers: `data` is `{"jars": [{"name", "interface",
/// "jar"}]}`, each jar in Base64, named in `data/launcher-jars.json` with the number
/// of what it and the launcher expect of each other. A signed jar is used only when its
/// number is the launcher's own and it holds the classes the launcher names, in the
/// launcher's package only; otherwise the jar built into the launcher.
pub mod launcher_jars {
    use std::io::Read as _;

    use base64::Engine as _;

    /// The most bytes a jar may have.
    pub const MAX_JAR: usize = 256 * 1024;
    const MAX_ENTRIES: usize = 256;
    const MAX_ENTRY: u64 = 256 * 1024;
    #[cfg(test)]
    pub const MAX_ENTRY_TEST: usize = MAX_ENTRY as usize;

    /// The signed jar `name` for the launcher's `interface`, when one holds and every
    /// class of `classes` (`to/fenek/legacy/LegacyTweaker.class`) is in it.
    pub fn jar(name: &str, interface: u64, classes: &[&str]) -> Option<Vec<u8>> {
        let data = super::current(super::LAUNCHER_JARS)?;
        let entry = data
            .get("jars")?
            .as_array()?
            .iter()
            .find(|j| j.get("name").and_then(serde_json::Value::as_str) == Some(name))?;
        if entry.get("interface")?.as_u64()? != interface {
            return None;
        }
        let text = entry.get("jar")?.as_str()?;
        if text.len() > MAX_JAR * 4 / 3 + 4 {
            return None;
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(text)
            .ok()?;
        checked(&bytes, classes).then_some(bytes)
    }

    /// A jar of the launcher's own: a zip of at most [`MAX_JAR`] bytes whose entries
    /// are its manifest and files under `to/fenek/`, with every class of `classes`.
    pub fn checked(bytes: &[u8], classes: &[&str]) -> bool {
        if bytes.len() > MAX_JAR || !bytes.starts_with(b"PK\x03\x04") {
            return false;
        }
        let Ok(mut archive) = zip::ZipArchive::new(std::io::Cursor::new(bytes)) else {
            return false;
        };
        if archive.len() > MAX_ENTRIES {
            return false;
        }
        let mut found = 0;
        for i in 0..archive.len() {
            let Ok(mut file) = archive.by_index(i) else {
                return false;
            };
            let Ok(name) = file.name().map(|n| n.into_owned()) else {
                return false;
            };
            let ours = name == "META-INF/MANIFEST.MF"
                || name == "META-INF/"
                || ["to/", "to/fenek/"].contains(&name.as_str())
                || (name.starts_with("to/fenek/")
                    && !name.contains("..")
                    && !name.contains('\\')
                    && name.bytes().all(|b| {
                        b.is_ascii_alphanumeric() || matches!(b, b'/' | b'.' | b'$' | b'_')
                    }));
            if !ours || file.size() > MAX_ENTRY {
                return false;
            }
            // Read whole, so a damaged entry is found now and not in the game.
            let mut sink = Vec::new();
            if file
                .by_ref()
                .take(MAX_ENTRY + 1)
                .read_to_end(&mut sink)
                .is_err()
            {
                return false;
            }
            if classes.contains(&name.as_str()) {
                found += 1;
            }
        }
        found == classes.len()
    }
}

/// A mod ID as loaders write them, lower case.
fn mod_id_ok(id: &str) -> bool {
    (1..=64).contains(&id.len())
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// The most IDs one list may add.
pub const MAX_IDS: usize = 64;

/// The plain mod IDs of a list in `data`, the bad ones left out, at most [`MAX_IDS`].
fn ids_of(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|ids| {
            ids.iter()
                .filter_map(Value::as_str)
                .filter(|id| mod_id_ok(id))
                .take(MAX_IDS)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

/// Mod IDs the launcher knows more of than it was built with (`shared/mod-knowledge.json`).
/// Every list only adds to the built-in one, and each makes the launcher more careful:
/// a renderer RTX Remix does not start beside, a mod that means the folder has a
/// controller mod already, so none is added. `screenKeys` only keeps a key conflict
/// out of sight, and only one beside walking or attacking. Smooth play's own come with its plan
/// (`smooth_plan`).
pub mod mod_knowledge {
    use serde_json::Value;

    fn list(path: &[&str]) -> Vec<String> {
        let Some(data) = super::current(super::MOD_KNOWLEDGE) else {
            return Vec::new();
        };
        let mut value: Option<&Value> = Some(&data);
        for key in path {
            value = value.and_then(|v| v.get(*key));
        }
        super::ids_of(value)
    }

    /// More renderers RTX Remix conflicts with.
    pub fn rtx_conflicts() -> Vec<String> {
        list(&["rtxConflicts"])
    }

    /// More mod IDs that mean the folder has a controller mod already.
    pub fn gamepad_has() -> Vec<String> {
        list(&["gamepadHas"])
    }

    /// The controller mods that stop a phone's game: the signed list, or the
    /// built-in one where the signed one does not name them.
    pub fn gamepad_phone() -> crate::gamepad::OnPhone {
        super::current(super::MOD_KNOWLEDGE)
            .and_then(|data| gamepad_phone_in(&data))
            .unwrap_or_else(crate::gamepad::OnPhone::built_in)
    }

    /// `{"gamepadPhone": {"needsLibrary": [mod], "stops": {mod: [game]}}}`.
    pub(crate) fn gamepad_phone_in(data: &Value) -> Option<crate::gamepad::OnPhone> {
        let phone = data.get("gamepadPhone")?.as_object()?;
        // Either list may be empty, but one that is missing says nothing.
        let library = phone.get("needsLibrary").filter(|ids| ids.is_array())?;
        let stops = phone
            .get("stops")?
            .as_object()?
            .iter()
            .filter(|(id, _)| super::mod_id_ok(id))
            .take(super::MAX_IDS)
            .map(|(id, games)| {
                let games = games
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .filter(|game| game_ok(game))
                    .take(super::MAX_IDS)
                    .map(str::to_owned)
                    .collect();
                (id.clone(), games)
            })
            .collect();
        Some(crate::gamepad::OnPhone::new(
            super::ids_of(Some(library)),
            stops,
        ))
    }

    /// A game version's name, such as `1.12.2`.
    fn game_ok(game: &str) -> bool {
        (1..=32).contains(&game.len())
            && game
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
    }

    /// More starts of key action IDs that work only on a screen such as the inventory
    /// a conflict of theirs with walking or attacking is none.
    pub fn screen_keys() -> Vec<String> {
        let Some(data) = super::current(super::MOD_KNOWLEDGE) else {
            return Vec::new();
        };
        screen_keys_in(&data)
    }

    /// The starts `data` holds: plain, with a dot, at most 64 of 64 characters.
    pub(crate) fn screen_keys_in(data: &Value) -> Vec<String> {
        data.get("screenKeys")
            .and_then(Value::as_array)
            .map(|starts| {
                starts
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|s| screen_key_ok(s))
                    .take(super::MAX_IDS)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// A start such as `key.jei.`: letters, digits, `.`, `_` and `-`, ending with a dot,
    /// so it never stands for one whole action of the game's own.
    pub(crate) fn screen_key_ok(start: &str) -> bool {
        (3..=64).contains(&start.len())
            && start.ends_with('.')
            && !start.starts_with('.')
            && start
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            && !["key.", "key.keyboard.", "key.mouse."].contains(&start)
    }
}

/// Hardware thresholds (`shared/tuning.json`): each a whole number the launcher takes
/// only within bounds it was built with, else its own value.
pub mod tuning {
    /// A threshold: its name in the file, the launcher's own value and the bounds a
    /// signed one must keep.
    pub struct Knob {
        pub name: &'static str,
        pub built_in: u64,
        pub min: u64,
        pub max: u64,
    }

    impl Knob {
        /// The value in use.
        pub fn get(&self) -> u64 {
            super::current(super::TUNING).map_or(self.built_in, |data| self.from(&data))
        }

        /// The value `data` gives, or the launcher's own.
        pub fn from(&self, data: &serde_json::Value) -> u64 {
            data.get(self.name)
                .and_then(serde_json::Value::as_u64)
                .filter(|v| (self.min..=self.max).contains(v))
                .unwrap_or(self.built_in)
        }
    }
}

/// The automatic percent of each phone chip's family: `{"chips": {"adreno-6xx":
/// 80}}`, the percents the owner approved from the players' anonymous counts. Only a
/// family the launcher names and a percent its setting takes count.
pub mod phone_auto {
    /// The percent "auto" takes on a phone of `chip`'s family, if the data names one.
    pub fn percent(chip: &str) -> Option<u8> {
        super::current(super::PHONE_AUTO).and_then(|data| percent_in(&data, chip))
    }

    pub fn percent_in(data: &serde_json::Value, chip: &str) -> Option<u8> {
        if matches!(chip, "other" | "unknown")
            || !crate::launch::phone::GPU_FAMILIES.contains(&chip)
        {
            return None;
        }
        let percent = data.get("chips")?.get(chip)?.as_u64()?;
        crate::phone_resolution::valid_percent(percent)
            .then(|| u8::try_from(percent).ok())
            .flatten()
    }
}

/// More patterns for the causes of a crash (`shared/crash-patterns.json`), read by
/// `crash_analyze::CrashPattern`. Each names a cause the launcher already explains; it is
/// tried only when the built-in rules found no cause beyond the crash report's category
/// (`launch/crash.rs`).
pub mod crash_patterns {
    use crash_analyze::{CrashPattern, bundled_patterns};

    /// The patterns in use, in order: the launcher's own copy until the server's is here.
    pub fn entries() -> Vec<CrashPattern> {
        super::current(super::CRASH_PATTERNS).map_or_else(
            || bundled_patterns().to_vec(),
            |data| CrashPattern::read(&data),
        )
    }
}

/// The site's help pages (`shared/help-errors.json`): `{codes, languages, pages}`. All
/// only add to the launcher's own lists, and every link still goes to the site's host
/// (`external.rs`).
pub mod help_pages {
    /// The most codes, languages and named pages taken.
    pub const MAX_CODES: usize = 64;
    pub const MAX_LANGUAGES: usize = 64;
    pub const MAX_PAGES: usize = 64;

    /// Error codes with a page: plain `UPPER_SNAKE` names; the caller keeps only known ones.
    pub fn codes() -> Vec<String> {
        super::current(super::HELP_PAGES)
            .map(|data| codes_in(&data))
            .unwrap_or_default()
    }

    /// The site's languages, as its addresses write them ([`is_language`]).
    pub fn languages() -> Vec<String> {
        super::current(super::HELP_PAGES)
            .map(|data| languages_in(&data))
            .unwrap_or_default()
    }

    /// Named help page slugs (`touch-controls`, etc.) allowed under `/help/<slug>/`.
    pub fn pages() -> Vec<String> {
        super::current(super::HELP_PAGES)
            .map(|data| pages_in(&data))
            .unwrap_or_default()
    }

    fn strings<'a>(data: &'a serde_json::Value, field: &str, max: usize) -> Vec<&'a str> {
        data.get(field)
            .and_then(serde_json::Value::as_array)
            .map(|list| {
                list.iter()
                    .take(max)
                    .filter_map(serde_json::Value::as_str)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn codes_in(data: &serde_json::Value) -> Vec<String> {
        strings(data, "codes", MAX_CODES)
            .into_iter()
            .filter(|c| {
                (1..=40).contains(&c.len())
                    && c.bytes().all(|b| b.is_ascii_uppercase() || b == b'_')
                    && !c.starts_with('_')
                    && !c.ends_with('_')
            })
            .map(str::to_owned)
            .collect()
    }

    /// A site language as its address writes it: two or three lower-case letters, then
    /// perhaps a region of two to four (`pt-br`).
    pub(crate) fn is_language(l: &str) -> bool {
        let (primary, region) = l.split_once('-').map_or((l, None), |(p, r)| (p, Some(r)));
        (2..=3).contains(&primary.len())
            && primary.bytes().all(|b| b.is_ascii_lowercase())
            && region.is_none_or(|r| {
                (2..=4).contains(&r.len())
                    && r.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
    }

    pub(crate) fn languages_in(data: &serde_json::Value) -> Vec<String> {
        strings(data, "languages", MAX_LANGUAGES)
            .into_iter()
            .filter(|l| is_language(l))
            .map(str::to_owned)
            .collect()
    }

    pub(crate) fn pages_in(data: &serde_json::Value) -> Vec<String> {
        strings(data, "pages", MAX_PAGES)
            .into_iter()
            .filter(|p| {
                (1..=40).contains(&p.len())
                    && p.bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
                    && !p.starts_with('-')
                    && !p.ends_with('-')
            })
            .map(str::to_owned)
            .collect()
    }
}

#[cfg(test)]
mod tests;

/// The safe chat's word lists (`shared/chat-guard.json`): `{about, roots, words,
/// allow, scam, tlds}`, each a list of short strings. The launcher writes the lists in use
/// to the run's file the skins mod reads (`ChatGuard` checks them again by the same bounds).
/// A signed copy replaces the built-in one as a whole, so a word can also be taken out.
pub mod chat_guard {
    use serde_json::{Map, Value};

    /// The lists, in the order the file has them.
    pub const LISTS: [&str; 5] = ["roots", "words", "allow", "scam", "tlds"];
    /// The most entries in all lists, and the longest entry, in characters: the mod's bounds.
    pub const MAX_ENTRIES: usize = 8_000;
    pub const MAX_ENTRY_CHARS: usize = 64;

    const BUILT_IN: &str = include_str!("../../shared/chat-guard.json");

    /// The run's file for the mod: the signed lists when they hold and pass, else the
    /// built-in ones.
    pub fn file() -> Option<String> {
        super::current(super::CHAT_GUARD)
            .and_then(|data| file_of(&data))
            .or_else(|| file_of(&serde_json::from_str(BUILT_IN).ok()?))
    }

    /// The five lists as one JSON object, or `None` when any field is junk: an unknown
    /// field, a list that is not of strings, an empty or overlong entry, a control
    /// character, too many entries.
    pub(crate) fn file_of(data: &Value) -> Option<String> {
        let object = data.as_object()?;
        if object
            .keys()
            .any(|k| k != "about" && !LISTS.contains(&k.as_str()))
        {
            return None;
        }
        let mut out = Map::new();
        let mut entries = 0usize;
        for name in LISTS {
            let list = object.get(name)?.as_array()?;
            entries += list.len();
            if entries > MAX_ENTRIES {
                return None;
            }
            let mut kept = Vec::with_capacity(list.len());
            for entry in list {
                let text = entry.as_str()?;
                let chars = text.chars().count();
                if chars == 0 || chars > MAX_ENTRY_CHARS || text.chars().any(char::is_control) {
                    return None;
                }
                kept.push(Value::String(text.to_owned()));
            }
            out.insert(name.to_owned(), Value::Array(kept));
        }
        serde_json::to_string(&Value::Object(out)).ok()
    }
}

/// The game's closed servers: `{hashes}`, the SHA-1 of each address the game
/// refuses, as Mojang's list has them, sorted and each once. The launcher writes them one
/// a line to the run's file the compat agent points the game at; without a signed list
/// that holds, the game reads Mojang's list as it would.
pub mod blocked_servers {
    use serde_json::Value;

    /// The most hashes, as the update service allows.
    pub const MAX_HASHES: usize = 20_000;

    /// The run's file: one hash a line, or `None` without a signed list that holds.
    pub fn file() -> Option<String> {
        super::current(super::BLOCKED_SERVERS).and_then(|data| file_of(&data))
    }

    /// The hashes one a line, or `None` when any of it is junk: another field, no hash or
    /// too many, a hash not 40 lower-case hex digits, out of order or twice.
    pub(crate) fn file_of(data: &Value) -> Option<String> {
        let object = data.as_object()?;
        if object.len() != 1 {
            return None;
        }
        let list = object.get("hashes")?.as_array()?;
        if list.is_empty() || list.len() > MAX_HASHES {
            return None;
        }
        let mut out = String::with_capacity(list.len() * 41);
        let mut last: Option<&str> = None;
        for hash in list {
            let hash = hash.as_str().filter(|h| {
                h.len() == 40 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })?;
            if last.is_some_and(|l| l >= hash) {
                return None;
            }
            last = Some(hash);
            out.push_str(hash);
            out.push('\n');
        }
        Some(out)
    }
}

/// Upstream metadata and Maven endpoints (`shared/upstream-endpoints.json`).
///
/// Every override is locked strictly to its built-in HTTPS host and checked by the
/// caller's [`SourcePolicy`], so signed data can rotate path versions (for example
/// Mojang's Java runtime product hash or Fabric meta API version) without widening
/// `ALL_SOURCE_HOSTS`.
pub mod upstream_endpoints {
    use serde_json::Value;

    use crate::net::SourcePolicy;

    const MAX_URL_BYTES: usize = 256;

    /// Returns the signed override for `key` when it stays strictly on `built_in`'s HTTPS
    /// host and passes `policy`, else returns `built_in`.
    pub fn resolve(key: &str, built_in: &str, policy: SourcePolicy) -> String {
        super::current(super::UPSTREAM_ENDPOINTS)
            .and_then(|data| resolve_in(&data, key, built_in, policy))
            .unwrap_or_else(|| built_in.to_owned())
    }

    pub(crate) fn resolve_in(
        data: &Value,
        key: &str,
        built_in: &str,
        policy: SourcePolicy,
    ) -> Option<String> {
        let object = data.as_object()?;
        if object.keys().any(|k| k != "about" && k != "endpoints") {
            return None;
        }
        let candidate = object.get("endpoints")?.as_object()?.get(key)?.as_str()?;
        if candidate.len() > MAX_URL_BYTES || !candidate.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        let expected_host = url::Url::parse(built_in).ok()?.host_str()?.to_owned();
        let rest = candidate
            .strip_prefix("https://")?
            .strip_prefix(expected_host.as_str())?;
        if (!rest.is_empty() && !rest.starts_with('/'))
            || rest.ends_with('/')
            || rest.contains('\\')
            || rest.contains("..")
            || rest.contains('?')
            || rest.contains('#')
        {
            return None;
        }
        let parsed = policy.check(candidate).ok()?;
        if parsed.scheme() != "https"
            || parsed.host_str() != Some(expected_host.as_str())
            || parsed.port().is_some()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return None;
        }
        Some(candidate.to_owned())
    }
}

/// Discord Rich Presence kill-switch and optional application ID override
/// (`shared/discord-config.json`).
pub mod discord_config {
    use serde_json::Value;

    /// The fields the launcher reads; a file with any other is refused whole.
    const KEYS: [&str; 4] = ["about", "enabled", "appId", "community"];

    /// Whether our community Discord server is open: the launcher shows its
    /// card in the menu and its button in About only then. Off without the data.
    pub fn community() -> bool {
        super::current(super::DISCORD_CONFIG).is_some_and(|data| community_in(&data))
    }

    pub(crate) fn community_in(data: &Value) -> bool {
        data.as_object().is_some_and(|o| {
            o.keys().all(|k| KEYS.contains(&k.as_str()))
                && o.get("community").and_then(Value::as_bool) == Some(true)
        })
    }

    /// Resolves the active Discord application ID from signed data when present and valid,
    /// falling back to `built_in` (`LAUNCHER_DISCORD_APP_ID`).
    pub fn resolve(built_in: Option<&str>) -> Option<String> {
        if let Some(data) = super::current(super::DISCORD_CONFIG)
            && let Some(resolved) = resolve_in(&data, built_in)
        {
            return resolved;
        }
        built_in.map(str::to_owned)
    }

    /// Returns `None` when `data` is malformed (caller falls back to `built_in`),
    /// `Some(None)` when `enabled == false` (kill-switch), or `Some(Some(id))` when enabled.
    pub(crate) fn resolve_in(data: &Value, built_in: Option<&str>) -> Option<Option<String>> {
        let object = data.as_object()?;
        if object.keys().any(|k| !KEYS.contains(&k.as_str())) {
            return None;
        }
        let enabled = object.get("enabled")?.as_bool()?;
        let override_id = match object.get("appId") {
            None | Some(Value::Null) => None,
            Some(Value::String(id))
                if (17..=20).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_digit()) =>
            {
                Some(id.clone())
            }
            Some(_) => return None,
        };
        if !enabled {
            return Some(None);
        }
        Some(override_id.or_else(|| built_in.map(str::to_owned)))
    }
}
