//! Launcher updates from upd.lapi.sh.
//!
//! At start and every [`EVERY`], the launcher asks the manifest of its
//! channel, platform and install type. [`decide`] says whether this install is
//! offered the version (rollout percent, revoked versions). An offered update
//! downloads in the background (in the automatic mode, and not on a metered
//! connection without a press) and is checked against its signature; it is
//! installed when the launcher closes with nothing running, or at once with
//! "Restart now". Where the launcher cannot install itself (a `.deb`), the
//! player is told and given the link. Every step's state is an
//! [`UpdateView`] in the app snapshot. A new version that does not start goes
//! back to the one before ([`rollback`]).

#[cfg(any(test, target_os = "android"))]
pub mod phone;
pub mod rollback;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::sync::lock;

/// upd.lapi.sh on the way in use, or the update server a test build was made for
/// (`LAUNCHER_UPDATE_URL` at build time; release builds never set it).
fn base() -> String {
    option_env!("LAUNCHER_UPDATE_URL")
        .filter(|u| !u.trim().is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| crate::routes::base(crate::routes::Service::Upd))
}
/// `{channel}` and, for a return, `{version}` are ours; the updater fills in the rest.
#[cfg(not(target_os = "android"))]
const ENDPOINT: &str = "/v1/{channel}/{{target}}-{{arch}}-{{bundle_type}}.json";
/// A phone has one install type, the APK (stage 8); the updater knows none.
#[cfg(target_os = "android")]
const ENDPOINT: &str = "/v1/{channel}/android-aarch64-apk.json";
const VERSION_ENDPOINT: &str = "/releases/{version}/{{target}}-{{arch}}-{{bundle_type}}.json";
pub const EVERY: Duration = Duration::from_secs(6 * 3600);
const WHATS_NEW_DIR: &str = "updates";

/// The update public key built in by the Package workflow; none means this
/// build does not look for updates.
pub fn public_key() -> Option<&'static str> {
    option_env!("LAUNCHER_UPDATE_PUBKEY").filter(|k| !k.trim().is_empty())
}

/// Whether this install receives binary updates from an external store or package
/// manager without an updater manifest of its own (Flatpak, or a non-bundle Linux
/// install such as AUR). `.deb` and `.rpm` keep `false` so the player still gets
/// the notice-only manifest.
fn externally_managed(
    flatpak: bool,
    linux: bool,
    bundle: Option<tauri::utils::config::BundleType>,
    appimage: bool,
) -> bool {
    flatpak || (linux && bundle.is_none() && !appimage)
}

/// Whether this install should check `upd.lapi.sh` for launcher binary updates.
/// Signed data, routes, and skins-mod refreshes still use [`public_key`] directly.
pub fn self_update_configured() -> bool {
    public_key().is_some()
        && !externally_managed(
            crate::app_menu::is_flatpak(),
            cfg!(target_os = "linux"),
            tauri::utils::platform::bundle_type(),
            std::env::var_os("APPIMAGE").is_some(),
        )
}

/// Asks the update server for the skins mod's signed list of the player's
/// channel and keeps it when it is newer; with the update check, under
/// the same conditions: a key built in, not offline, checks not turned off
/// (unless the player asked). Only a new list is noted in the console.
pub async fn refresh_skins_mod(state: &AppState, manual: bool) {
    let (Some(key), Some(root)) = (public_key(), state.data_root()) else {
        return;
    };
    let settings = state.settings();
    if !manual
        && (settings.update_mode == UpdateMode::Off
            || state.network() == crate::state::dto::NetworkStatus::Offline)
    {
        return;
    }
    let Ok(client) =
        crate::net::PublicClient::new(crate::net::SourcePolicy::SkinsModList, state.app_version())
    else {
        return;
    };
    let taken =
        crate::skins_mod::list::refresh(&root, &client, &base(), key, settings.update_channel)
            .await;
    match taken {
        Some(crate::skins_mod::list::Taken::New(version)) => state.console().info(format!(
            "Fenek Skins {version} is available for the next game"
        )),
        Some(crate::skins_mod::list::Taken::Refused | crate::skins_mod::list::Taken::Older) => {
            state
                .console()
                .warn("The skins mod list from the update server was refused");
        }
        _ => {}
    }
}

/// Asks the update server for the signed list of the ways to our servers
/// switches, Windows-only RTX Remix list, and signed data, and when
/// `probe` is true measures Cloudflare and every edge on the same HTTP client.
/// Kept files are loaded once via [`load_routes`].
pub async fn refresh_routes(state: &AppState, probe: bool, reconnected: bool) {
    let Some(root) = state.data_root() else {
        return;
    };
    load_routes(state);
    if state.network() == crate::state::dto::NetworkStatus::Offline {
        return;
    }
    let Ok(client) =
        crate::net::PublicClient::new(crate::net::SourcePolicy::Routes, state.app_version())
    else {
        return;
    };
    if let Some(key) = public_key() {
        if crate::routes::refresh(&root, &client, key).await == Some(crate::routes::Taken::Refused)
        {
            state
                .console()
                .warn("The list of the ways to our servers from the update server was refused");
        }
        // Where the player's address is, for the public mirror.
        if state.settings().public_mirrors
            && (reconnected || !crate::public_mirror::country_fresh(&root))
        {
            crate::public_mirror::learn_country(Some(&root), &client).await;
        }
        // Which features our server turned off.
        let now = chrono::Utc::now().timestamp();
        if reconnected || !crate::switches::fresh(now) {
            crate::switches::refresh(Some(&root), &client, now).await;
        }
        // NVIDIA's RTX Remix releases the security review checked (Windows-only).
        if cfg!(windows) {
            match crate::rtx::list::refresh(&root, &client, key).await {
                Some(crate::rtx::list::Taken::New(version)) => state
                    .console()
                    .info(format!("RTX Remix releases up to {version} are offered")),
                Some(crate::rtx::list::Taken::Refused) => state
                    .console()
                    .warn("The RTX Remix list from the update server was refused"),
                _ => {}
            }
        }
        // The lists the launcher was built with that change without an update.
        for (kind, taken) in crate::signed_data::refresh(&root, &client, key).await {
            match taken {
                crate::signed_data::Taken::New => state
                    .console()
                    .info(format!("Signed data from the update server in use: {kind}")),
                crate::signed_data::Taken::Refused => state.console().warn(format!(
                    "Signed data from the update server was refused: {kind}"
                )),
                crate::signed_data::Taken::Same => {}
            }
        }
    }
    if !probe {
        return;
    }
    let changed = crate::routes::probe::measure_and_choose(&root, &client).await;
    // What the measurement found and the way in use, for the anonymous
    // statistics: never which edge or how fast.
    use crate::stats::RouteStep;
    match crate::routes::view().why {
        crate::routes::Why::CloudflareFailed => {
            crate::stats::route(state, RouteStep::CloudflareFailed);
        }
        crate::routes::Why::NothingAnswered => {
            crate::stats::route(state, RouteStep::NothingAnswered);
        }
        _ => {}
    }
    if let Some(way) = &changed {
        crate::stats::route(
            state,
            if way.is_some() {
                RouteStep::ToEdge
            } else {
                RouteStep::ToCloudflare
            },
        );
    }
    crate::stats::route_day(state, crate::routes::current().is_some());
    if let Some(way) = changed {
        let way = way.map_or_else(|| "Cloudflare".to_owned(), |id| format!("the edge {id}"));
        state
            .console()
            .info(format!("The way to our servers is now {way}"));
    }
}

/// The player's pick of the way (Settings → Network), as the settings
/// keep it; going back to the launcher's own choice asks for a measurement.
pub fn use_route_pick(name: &str) {
    let pick = crate::routes::Pick::parse(name).unwrap_or_default();
    if crate::routes::pick(pick) {
        crate::routes::probe::ask();
    }
}

/// The player changed their pick of the way: one more of it in the anonymous
/// statistics, never which edge.
pub fn route_picked(state: &AppState, name: &str) {
    use crate::stats::RouteStep;
    let step = match crate::routes::Pick::parse(name).unwrap_or_default() {
        crate::routes::Pick::Automatic => RouteStep::PickedAuto,
        crate::routes::Pick::Cloudflare => RouteStep::PickedCloudflare,
        crate::routes::Pick::Edge(_) => RouteStep::PickedEdge,
    };
    crate::stats::route(state, step);
}

/// The kept list of the ways, the way chosen before, switches, RTX list,
/// signed data, and skins mod list loaded once from disk before anything asks
/// for an address.
pub fn load_routes(state: &AppState) {
    let settings = state.settings();
    use_route_pick(&settings.server_route);
    let (Some(key), Some(root)) = (public_key(), state.data_root()) else {
        return;
    };
    static LOADED: std::sync::Once = std::sync::Once::new();
    LOADED.call_once(|| {
        crate::routes::load_kept(&root, key);
        crate::routes::probe::load_chosen(&root);
        crate::switches::load_kept(&root);
        if cfg!(windows) {
            crate::rtx::list::load_kept(&root, key);
        }
        crate::signed_data::load_kept(&root, key);
        crate::skins_mod::list::load_kept(&root, key, settings.update_channel);
    });
}

/// Which versions the player gets (Settings → General).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateChannel {
    #[default]
    Stable,
    /// Test versions first; stable ones too, as beta is never behind.
    Beta,
}

impl UpdateChannel {
    pub fn path(self) -> &'static str {
        match self {
            Self::Stable => "stable",
            Self::Beta => "beta",
        }
    }
}

/// The player's choice in Settings → General.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateMode {
    /// Download by itself, install when the launcher closes.
    #[default]
    Auto,
    /// Only say that a version is there.
    Notify,
    /// Never look.
    Off,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// No update known.
    #[default]
    Idle,
    /// Offered; downloads on a press (notify mode, metered connection).
    Available,
    Downloading,
    /// Downloaded and checked; installs on close or with "Restart now".
    Ready,
    /// The launcher cannot install itself here: the player gets a link.
    Notice,
    Failed,
}

/// Why the last step failed; the interface says it in the player's language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateError {
    /// Not reachable or not answered; the next check tries again.
    Network,
    /// The signature did not match: nothing was installed.
    Signature,
    /// Installing failed; the download link is the way.
    Install,
}

/// The notes of the version now running, shown once after an update.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WhatsNew {
    pub version: String,
    pub notes: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateView {
    /// This build has the update key.
    pub configured: bool,
    pub phase: Phase,
    pub version: Option<String>,
    /// Release notes by language tag; `en` is the fallback.
    pub notes: BTreeMap<String, String>,
    pub mandatory: bool,
    /// Where to get the version by hand (`.deb`, or when installing failed).
    pub download_url: Option<String>,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub error: Option<UpdateError>,
    pub whats_new: Option<WhatsNew>,
    /// The launcher went back to this version: the newer one did not start.
    pub rolled_back: Option<rollback::RolledBack>,
    /// A phone may not install apps from the launcher yet: the player is shown how to
    /// allow it, and the install goes on when they come back.
    pub needs_permission: bool,
}

/// What the manifest offers this install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub installable: bool,
    pub mandatory: bool,
    pub notes: BTreeMap<String, String>,
    pub download_url: Option<String>,
}

/// What the manifest's own fields cannot be trusted for: the player's
/// channel and the update key that signs revocations.
pub struct Trust<'a> {
    pub channel: &'a str,
    pub key: Option<&'a str>,
}

/// The oldest version a signed revocation of `current` on `trust.channel`
/// lets this install go back to. The manifest itself is not signed: a
/// `revoked` list alone, which anyone who could change the manifest could
/// write, never sends a launcher back (`services/upd/src/revocation.rs`).
fn signed_back_to(
    manifest: &Value,
    current: &semver::Version,
    trust: &Trust,
) -> Option<semver::Version> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Revocation {
        kind: String,
        channels: Vec<String>,
        version: String,
        back_to: String,
    }
    let key = trust.key?;
    let b64 = |s: &str| {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD
            .decode(s.trim())
            .ok()
            .and_then(|b| String::from_utf8(b).ok())
    };
    let key = minisign_verify::PublicKey::decode(&b64(key)?).ok()?;
    manifest
        .get("revocations")?
        .as_array()?
        .iter()
        .take(20)
        .filter_map(|envelope| {
            let text = envelope
                .get("revocation")?
                .as_str()
                .filter(|t| t.len() <= 16 * 1024)?;
            let signature = envelope
                .get("signature")?
                .as_str()
                .filter(|t| t.len() <= 4096)?;
            let signature = minisign_verify::Signature::decode(&b64(signature)?).ok()?;
            key.verify(text.as_bytes(), &signature, false).ok()?;
            let revocation: Revocation = serde_json::from_str(text).ok()?;
            let field = |name: &str| {
                signature
                    .trusted_comment()
                    .split('\t')
                    .find_map(|f| f.strip_prefix(name))
            };
            let named = revocation.kind == "revocation"
                && field("kind:") == Some("revocation")
                && field("version:") == Some(revocation.version.as_str());
            let back_to = semver::Version::parse(&revocation.back_to).ok()?;
            (named
                && revocation.channels.iter().any(|c| c == trust.channel)
                && semver::Version::parse(&revocation.version).ok()? == *current
                && back_to < *current)
                .then_some(back_to)
        })
        .max()
}

/// Whether `signature` (a `.sig` as the manifest gives it) is a release of
/// `version` for this install's updater `target`: never another signed object (a
/// revocation, a list, which name a `kind:`), never a release of another version
/// and never one for another platform. The manifest is not signed, so without this
/// whoever answers for upd.lapi.sh could offer one platform's genuine file to
/// another, or an old genuine release, flaws and all, as a newer version. Every
/// release names both (`lapi-upd pack`); one that names neither is refused. The
/// updater checks the signature itself, the trusted comment included, before it
/// installs anything; a forged comment here only gets the offer refused.
fn signed_for(signature: &str, version: &str, target: &str) -> bool {
    use base64::Engine as _;
    let Some(signature) = base64::engine::general_purpose::STANDARD
        .decode(signature.trim())
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .and_then(|text| minisign_verify::Signature::decode(&text).ok())
    else {
        return false;
    };
    let comment = signature.trusted_comment();
    let field = |name: &str| comment.split('\t').find_map(|f| f.strip_prefix(name));
    let version = version.trim_start_matches('v');
    field("kind:").is_none()
        && field("version:").map(|v| v.trim_start_matches('v')) == Some(version)
        && field("target:") == Some(target)
}

/// [`signed_for`] this install: the updater's `target` is the system alone
/// (`linux`) unless set, as on a phone (`android-aarch64`), while a release names
/// system and processor.
fn fits_here(update: &Update) -> bool {
    let target = if update.target.contains('-') {
        update.target.clone()
    } else {
        format!("{}-{}", update.target, std::env::consts::ARCH)
    };
    signed_for(&update.signature, &update.version, &target)
}

/// Whether `manifest` offers this install a version: one newer than
/// `current` when `seed` falls within the rollout percent, or, when a signed
/// revocation names `current`, another one no older than it allows; never
/// `skipped`, the version that did not start here, and never a test version
/// on the stable channel.
pub fn decide(
    current: &str,
    manifest: &Value,
    seed: u32,
    skipped: Option<&str>,
    trust: &Trust,
) -> Option<Offer> {
    let current_version = semver::Version::parse(current).ok()?;
    let version = manifest.get("version")?.as_str()?.trim_start_matches('v');
    if skipped == Some(version) {
        return None;
    }
    let offered = semver::Version::parse(version).ok()?;
    if trust.channel == UpdateChannel::Stable.path() && !offered.pre.is_empty() {
        return None;
    }
    let back_to = signed_back_to(manifest, &current_version, trust);
    let revoked = back_to.is_some();
    let rollout = manifest
        .get("rollout")
        .and_then(Value::as_u64)
        .unwrap_or(100);
    let within = u64::from(seed % 100) < rollout;
    let wanted = (offered > current_version && within)
        || back_to.is_some_and(|back_to| offered != current_version && offered >= back_to);
    if !wanted {
        return None;
    }
    let mut notes: BTreeMap<String, String> = manifest
        .get("notesByLanguage")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned())))
                .collect()
        })
        .unwrap_or_default();
    if notes.is_empty()
        && let Some(text) = manifest
            .get("notes")
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
    {
        notes.insert("en".into(), text.to_owned());
    }
    Some(Offer {
        version: version.to_owned(),
        installable: manifest
            .get("installable")
            .and_then(Value::as_bool)
            .unwrap_or(true),
        mandatory: revoked
            || manifest
                .get("mandatory")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        notes,
        download_url: manifest
            .get("download")
            .and_then(Value::as_str)
            .filter(|u| u.starts_with("https://"))
            .map(str::to_owned),
    })
}

fn backup_dir(root: &Path, version: &str) -> PathBuf {
    root.join("backups").join(format!("before-{version}"))
}

/// Before the first start of a new version: copies the settings and the
/// installation records to `backups/before-<version>/`, and returns the
/// notes the update left for "What's new". A copy made already (before the
/// settings were read, after an update) stays as it is.
pub fn first_start(root: &Path, version: &str) -> std::io::Result<Option<WhatsNew>> {
    back_up(root, version)?;
    let notes = root
        .join(WHATS_NEW_DIR)
        .join(format!("notes-{version}.json"));
    Ok(std::fs::read(&notes)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok()))
}

fn back_up(root: &Path, version: &str) -> std::io::Result<()> {
    let backup = backup_dir(root, version);
    if backup.exists() {
        return Ok(());
    }
    let temp = root.join("backups").join(format!(".before-{version}.tmp"));
    let _ = std::fs::remove_dir_all(&temp);
    copy_records(root, &temp)?;
    std::fs::rename(&temp, &backup)
}

/// Settings, accounts and installation records from `root` into `backup`.
fn copy_records(root: &Path, backup: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(backup.join("instances"))?;
    for name in ["settings.json", "accounts.json"] {
        let from = root.join(name);
        if from.is_file() {
            // Accounts hold no tokens; they make the copy whole.
            std::fs::copy(&from, backup.join(name))?;
        }
    }
    if let Ok(entries) = std::fs::read_dir(root.join("instances")) {
        for entry in entries.flatten() {
            let record = entry.path().join("instance.json");
            if record.is_file() {
                std::fs::copy(
                    &record,
                    backup
                        .join("instances")
                        .join(format!("{}.json", entry.file_name().to_string_lossy())),
                )?;
            }
        }
    }
    Ok(())
}

/// Going back from `failed`: the settings and installation records as they
/// were before it first started, as the older version may not read what the
/// newer one wrote.
fn restore_before(root: &Path, failed: &str) -> std::io::Result<()> {
    let backup = backup_dir(root, failed);
    if !backup.is_dir() {
        return Ok(());
    }
    for name in ["settings.json", "accounts.json"] {
        let from = backup.join(name);
        if from.is_file() {
            crate::storage::atomic::write(&root.join(name), &std::fs::read(&from)?)?;
        }
    }
    if let Ok(entries) = std::fs::read_dir(backup.join("instances")) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(id) = name.strip_suffix(".json") else {
                continue;
            };
            let folder = root.join("instances").join(id);
            if folder.is_dir() {
                crate::storage::atomic::write(
                    &folder.join("instance.json"),
                    &std::fs::read(entry.path())?,
                )?;
            }
        }
    }
    Ok(())
}

/// At start, before the settings are read (stage 2): counts the start of
/// a new version and backs up what it may change; after the starts that did not
/// go well, installs the version before and starts it, so this does not return.
/// What went wrong on the way back is returned for the log.
pub fn at_start<R: Runtime>(app: &AppHandle<R>, root: &Path) -> Option<String> {
    let current = app.package_info().version.to_string();
    let dir = root.join(WHATS_NEW_DIR);
    match rollback::on_start(&dir, &current) {
        rollback::Start::Normal => None,
        rollback::Start::First => back_up(root, &current)
            .err()
            .map(|e| format!("Update: copying the settings before {current} failed: {e}")),
        rollback::Start::GoBack { to, failed } => {
            eprintln!("Version {failed} did not start; going back to {to}");
            let handle = app.clone();
            let root = root.to_path_buf();
            let back = std::thread::spawn(move || {
                tauri::async_runtime::block_on(go_back(&handle, &root, &to, &failed))
            })
            .join()
            .unwrap_or_else(|_| Err("going back stopped".to_owned()));
            match back {
                // Windows does not get here: the installer starts the version.
                Ok(()) => app.restart(),
                Err(e) => Some(format!(
                    "Update: this version did not start before; going back failed: {e}"
                )),
            }
        }
    }
}

/// Downloads the version `to` (signed, its own manifest on upd.lapi.sh),
/// puts the records back as they were before `failed` and installs it.
async fn go_back<R: Runtime>(
    app: &AppHandle<R>,
    root: &Path,
    to: &str,
    failed: &str,
) -> Result<(), String> {
    let key = public_key().ok_or("this build has no update key")?;
    let url = url::Url::parse(&format!(
        "{}{}",
        base(),
        VERSION_ENDPOINT.replace("{version}", to)
    ))
    .map_err(|e| e.to_string())?;
    let update = app
        .updater_builder()
        .pubkey(key)
        .endpoints(vec![url])
        .and_then(|b| {
            b.version_comparator(|_, _| true)
                .timeout(Duration::from_secs(300))
                .build()
        })
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or("upd.lapi.sh has no such version")?;
    if update.version.trim_start_matches('v') != to {
        return Err(format!("upd.lapi.sh answered version {}", update.version));
    }
    if !fits_here(&update) {
        return Err("upd.lapi.sh answered a file signed for another install".to_owned());
    }
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    restore_before(root, failed).map_err(|e| format!("restoring the settings: {e}"))?;
    rollback::record_going_back(&root.join(WHATS_NEW_DIR), failed, to)
        .map_err(|e| e.to_string())?;
    update.install(&bytes).map_err(|e| e.to_string())
}

/// The downloaded update waiting for the launcher to close.
#[derive(Default)]
pub struct Updates {
    offered: Mutex<Option<Update>>,
    ready: Mutex<Option<(Update, Vec<u8>)>>,
    /// A check or download runs.
    busy: AtomicBool,
    /// The interface has shown in this run.
    started: AtomicBool,
    /// When the last check began: a phone that comes back to the launcher later than
    /// [`EVERY`] after it checks again.
    checked: Mutex<Option<Instant>>,
}

/// Holds [`Updates::busy`] until dropped.
struct Busy<'a>(&'a AtomicBool);

impl Drop for Busy<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Updates {
    fn start(&self) -> Option<Busy<'_>> {
        (!self.busy.swap(true, Ordering::SeqCst)).then_some(Busy(&self.busy))
    }
}

/// What the player is told about an updater error; the details go to the log.
fn failure(state: &AppState, what: &str, error: &tauri_plugin_updater::Error) -> UpdateError {
    state
        .console()
        .warn(format!("Update: {what} failed: {error}"));
    let kind = match error {
        tauri_plugin_updater::Error::Minisign(_)
        | tauri_plugin_updater::Error::SignatureUtf8(_)
        | tauri_plugin_updater::Error::Base64(_)
        | tauri_plugin_updater::Error::SignedVersionMismatch { .. }
        | tauri_plugin_updater::Error::MissingSignedVersion => UpdateError::Signature,
        _ if what == "installing" => UpdateError::Install,
        _ => UpdateError::Network,
    };
    // The step and a bad signature, for the anonymous statistics.
    let step = match what {
        "checking" => "failed_check",
        "downloading" => "failed_download",
        _ => "failed_install",
    };
    crate::stats::event(state, crate::stats::Area::Update, step);
    if kind == UpdateError::Signature {
        crate::stats::event(state, crate::stats::Area::Update, "bad_signature");
    }
    kind
}

impl Updates {
    fn view(state: &AppState) -> UpdateView {
        let mut view = state.update();
        view.configured = self_update_configured();
        view
    }

    fn set(state: &AppState, edit: impl FnOnce(&mut UpdateView)) {
        let mut view = Self::view(state);
        edit(&mut view);
        state.set_update(view);
    }

    /// Asks the channel's manifest; `manual` reports a failure to the player.
    pub async fn check<R: Runtime>(&self, app: &AppHandle<R>, manual: bool) {
        let state = app.state::<AppState>();
        if !self_update_configured() {
            return;
        }
        let Some(key) = public_key() else {
            return;
        };
        let settings = state.settings();
        if !manual && settings.update_mode == UpdateMode::Off {
            return;
        }
        if state.network() == crate::state::dto::NetworkStatus::Offline && !manual {
            return;
        }
        let Some(busy) = self.start() else {
            return;
        };
        if matches!(Self::view(&state).phase, Phase::Downloading | Phase::Ready) {
            return;
        }
        *lock(&self.checked) = Some(Instant::now());
        let seed = match settings.update_seed {
            Some(seed) => seed,
            None => {
                let seed = rand_seed();
                let _ = state.edit_settings(|s| s.update_seed = Some(seed));
                seed
            }
        };
        let endpoint = format!(
            "{}{}",
            base(),
            ENDPOINT.replace("{channel}", settings.update_channel.path())
        );
        let built = url::Url::parse(&endpoint)
            .map_err(|_| tauri_plugin_updater::Error::UnsupportedOs)
            .and_then(|url| {
                let builder = app.updater_builder().pubkey(key);
                // The updater names no target on a phone.
                #[cfg(target_os = "android")]
                let builder = builder.target(phone::TARGET);
                builder
                    .endpoints(vec![url])?
                    // Any other version: `decide` says which are offered.
                    .version_comparator(|current, release| release.version != current)
                    .timeout(Duration::from_secs(60))
                    .build()
            });
        let found = match built {
            Ok(updater) => updater.check().await,
            Err(e) => Err(e),
        };
        let current = state.app_version().to_owned();
        let found = found.map(|update| {
            update.filter(|u| {
                let fits = fits_here(u);
                if !fits {
                    state
                        .console()
                        .warn("Update: the offered file is signed for another install");
                }
                fits
            })
        });
        match found {
            Ok(Some(update)) => match decide(
                &current,
                &update.raw_json,
                seed,
                settings.skipped_version.as_deref(),
                &Trust {
                    channel: settings.update_channel.path(),
                    key: Some(key),
                },
            ) {
                Some(offer) => {
                    crate::stats::event(&state, crate::stats::Area::Update, "found");
                    let installable = offer.installable;
                    Self::set(&state, |v| {
                        v.phase = if installable {
                            Phase::Available
                        } else {
                            Phase::Notice
                        };
                        v.version = Some(offer.version.clone());
                        v.notes = offer.notes.clone();
                        v.mandatory = offer.mandatory;
                        v.download_url = offer.download_url.clone();
                        v.error = None;
                    });
                    state
                        .console()
                        .info(format!("Update: version {} is available", offer.version));
                    if installable {
                        #[cfg(target_os = "android")]
                        if self.take_kept(&state, &update) {
                            return;
                        }
                        *lock(&self.offered) = Some(update);
                        // A phone on mobile data downloads on a press only.
                        #[cfg(target_os = "android")]
                        let metered = settings.metered || phone::metered();
                        #[cfg(not(target_os = "android"))]
                        let metered = settings.metered;
                        if settings.update_mode == UpdateMode::Auto && !metered {
                            drop(busy);
                            self.download_with(app, true).await;
                        }
                    }
                }
                None => self.nothing_offered(&state),
            },
            Ok(None) => self.nothing_offered(&state),
            Err(e) => {
                let message = failure(&state, "checking", &e);
                if manual {
                    Self::set(&state, |v| {
                        v.phase = Phase::Failed;
                        v.error = Some(message);
                    });
                }
            }
        }
    }

    /// The channel offers no version for this install now.
    fn nothing_offered(&self, state: &AppState) {
        // An APK kept for a version no longer offered is not installed.
        #[cfg(target_os = "android")]
        if let Some(root) = state.data_root() {
            phone::forget(root.path());
        }
        Self::set(state, |v| {
            v.phase = Phase::Idle;
            v.error = None;
        });
    }

    /// A phone that kept the checked APK of the offered version, downloaded before a
    /// restart, offers to install it at once; one of another version goes.
    #[cfg(target_os = "android")]
    fn take_kept(&self, state: &AppState, update: &Update) -> bool {
        let Some(root) = state.data_root() else {
            return false;
        };
        let kept = phone::kept(root.path());
        if kept.as_deref() != Some(update.version.as_str()) {
            if kept.is_some() {
                phone::forget(root.path());
            }
            return false;
        }
        let size = phone::apk_path(root.path(), &update.version)
            .and_then(|apk| std::fs::metadata(apk).ok())
            .map_or(0, |meta| meta.len());
        state.console().info(format!(
            "Update: version {} was downloaded and checked before; it waits for Install",
            update.version
        ));
        *lock(&self.ready) = Some((update.clone(), Vec::new()));
        Self::set(state, |v| {
            v.phase = Phase::Ready;
            v.downloaded = size;
            v.total = Some(size);
        });
        true
    }

    /// How long the launcher waits after its start before the first check: a phone
    /// with a downloaded update offers it almost at once.
    pub fn first_wait(state: &AppState) -> Duration {
        #[cfg(target_os = "android")]
        if state
            .data_root()
            .is_some_and(|root| phone::kept(root.path()).is_some())
        {
            return Duration::from_secs(3);
        }
        let _ = state;
        Duration::from_secs(30)
    }

    /// The player came back to the launcher on a phone: the install goes on if they went
    /// to allow it, and a launcher left in the background for long checks again.
    pub fn resumed<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>) {
        let state = app.state::<AppState>();
        if Self::view(&state).needs_permission {
            let _ = self.hand_to_android(app, false);
            return;
        }
        let due = lock(&self.checked).is_none_or(|at| at.elapsed() >= EVERY);
        if due {
            let updates = Arc::clone(self);
            let handle = app.clone();
            tauri::async_runtime::spawn(async move {
                updates.check(&handle, false).await;
            });
        }
    }

    /// Downloads the offered update and checks its signature.
    pub async fn download<R: Runtime>(&self, app: &AppHandle<R>) {
        self.download_with(app, false).await;
    }

    /// `background`: the automatic download, which goes quieter while the
    /// game runs; one the user asked for goes at full speed.
    async fn download_with<R: Runtime>(&self, app: &AppHandle<R>, background: bool) {
        let state = app.state::<AppState>();
        let Some(update) = lock(&self.offered).clone() else {
            return;
        };
        let Some(_busy) = self.start() else {
            return;
        };
        Self::set(&state, |v| {
            v.phase = Phase::Downloading;
            v.downloaded = 0;
            v.total = None;
            v.error = None;
        });
        let mut received = 0u64;
        let mut shown = Instant::now();
        let progress_state = app.state::<AppState>();
        let quiet = background.then(crate::download::quiet::shared);
        let _running = quiet.map(|quiet| quiet.enter());
        let result = update
            .download(
                |chunk, total| {
                    received += chunk as u64;
                    if let Some(wait) = quiet.and_then(|quiet| quiet.pace(chunk as u64)) {
                        pause_reading(wait);
                    }
                    // A few announcements a second are enough for a progress bar.
                    if shown.elapsed() >= Duration::from_millis(250) {
                        shown = Instant::now();
                        Self::set(&progress_state, |v| {
                            v.downloaded = received;
                            v.total = total;
                        });
                    }
                },
                || {},
            )
            .await;
        match result {
            Ok(bytes) => {
                if let Some(root) = state.data_root() {
                    let notes = WhatsNew {
                        version: update.version.clone(),
                        notes: Self::view(&state).notes,
                    };
                    let dir = root.path().join(WHATS_NEW_DIR);
                    let _ = std::fs::create_dir_all(&dir);
                    let _ = std::fs::write(
                        dir.join(format!("notes-{}.json", update.version)),
                        serde_json::to_vec(&notes).unwrap_or_default(),
                    );
                }
                state.console().info(format!(
                    "Update: version {} downloaded and checked; it installs when the launcher closes",
                    update.version
                ));
                let size = bytes.len() as u64;
                // A phone keeps the checked APK in a file for Android's installer, not
                // 100 MB in memory.
                #[cfg(target_os = "android")]
                let bytes = {
                    let kept = state
                        .data_root()
                        .ok_or_else(|| std::io::Error::other("no data folder"));
                    let kept =
                        kept.and_then(|root| phone::keep(root.path(), &update.version, &bytes));
                    if let Err(e) = kept {
                        state
                            .console()
                            .warn(format!("Update: keeping the downloaded APK failed: {e}"));
                        crate::stats::event(&state, crate::stats::Area::Update, "failed_download");
                        Self::set(&state, |v| {
                            v.phase = Phase::Failed;
                            v.error = Some(UpdateError::Install);
                        });
                        return;
                    }
                    Vec::new()
                };
                crate::stats::event(&state, crate::stats::Area::Update, "downloaded");
                *lock(&self.ready) = Some((update, bytes));
                Self::set(&state, |v| {
                    v.phase = Phase::Ready;
                    v.downloaded = size;
                    v.total = Some(size);
                });
            }
            Err(e) => {
                let message = failure(&state, "downloading", &e);
                Self::set(&state, |v| {
                    v.phase = Phase::Failed;
                    v.error = Some(message);
                });
            }
        }
    }

    /// Something runs that an install must not interrupt: a game, an install,
    /// or a world server, whose files must not change under it (W11).
    fn busy_now(state: &AppState) -> bool {
        state.current_run().is_some() || state.activity().is_busy()
    }

    /// When the launcher closes: installs a ready update unless a game or an
    /// install runs. On Windows the installer takes over after this returns.
    pub fn install_on_close(&self, state: &AppState) {
        // A phone installs only when the player presses «Install» and confirms.
        if cfg!(target_os = "android") {
            return;
        }
        let Some((update, bytes)) = lock(&self.ready).take() else {
            return;
        };
        if Self::busy_now(state) {
            state.console().info(
                "Update: a game, an install or a world is running; the update is fetched again and installed at a later close",
            );
            return;
        }
        state
            .console()
            .info(format!("Update: installing version {}", update.version));
        Self::watch(state, &update.version);
        if let Err(e) = update.restart_after_install(false).install(&bytes) {
            state
                .console()
                .warn(format!("Update: installing failed: {e}"));
            crate::stats::event(state, crate::stats::Area::Update, "failed_install");
        }
    }

    /// "Restart now": installs the ready update and starts the new version.
    pub fn restart_now<R: Runtime>(&self, app: &AppHandle<R>) -> LauncherResult<()> {
        let state = app.state::<AppState>();
        if Self::busy_now(&state) {
            return Err(LauncherError::new(
                ErrorCode::AppBusy,
                "Close the game and the world you’re hosting, wait for installs to finish, then restart the launcher to update.",
            ));
        }
        if cfg!(target_os = "android") {
            return self.install_on_phone(app);
        }
        let Some((update, bytes)) = lock(&self.ready).take() else {
            return Err(LauncherError::invalid_input(
                "No update has been downloaded.",
            ));
        };
        state.console().info(format!(
            "Update: installing version {} and restarting",
            update.version
        ));
        Self::watch(&state, &update.version);
        match update.install(&bytes) {
            // Windows does not get here: its installer restarts the launcher.
            Ok(()) => app.restart(),
            Err(e) => {
                let message = failure(&state, "installing", &e);
                let download = Self::view(&state).download_url;
                Self::set(&state, |v| {
                    v.phase = Phase::Failed;
                    v.error = Some(message);
                    v.download_url = download;
                });
                Err(LauncherError::new(
                    ErrorCode::Internal,
                    "Couldn’t install the update. Download it from the link instead.",
                ))
            }
        }
    }

    /// «Install» on a phone: hands the checked APK to Android's installer, which asks the
    /// player (and, the first time, for leave to install apps). The update stays ready
    /// until the new version is in: Android ends this process for it.
    /// The first press only asks whether the launcher may install apps; once the player
    /// has been shown how, the next press opens Android's page for it.
    fn install_on_phone<R: Runtime>(&self, app: &AppHandle<R>) -> LauncherResult<()> {
        let ask = Self::view(&app.state::<AppState>()).needs_permission;
        self.hand_to_android(app, ask)
    }

    #[cfg(not(target_os = "android"))]
    fn hand_to_android<R: Runtime>(&self, _app: &AppHandle<R>, _ask: bool) -> LauncherResult<()> {
        Err(LauncherError::invalid_input(
            "Only phones install updates with the Android installer.",
        ))
    }

    #[cfg(target_os = "android")]
    fn hand_to_android<R: Runtime>(&self, app: &AppHandle<R>, ask: bool) -> LauncherResult<()> {
        let state = app.state::<AppState>();
        let version = lock(&self.ready)
            .as_ref()
            .map(|(update, _)| update.version.clone())
            .ok_or_else(|| LauncherError::invalid_input("No update has been downloaded."))?;
        let apk = state
            .data_root()
            .and_then(|root| phone::apk_path(root.path(), &version))
            .filter(|apk| apk.is_file())
            .ok_or_else(|| {
                LauncherError::invalid_input(
                    "The downloaded update has gone missing, so it’ll be downloaded again.",
                )
            })?;
        state.console().info(format!(
            "Update: handing version {version} to Android's installer"
        ));
        // A command of the main thread: the Kotlin side answers on its own.
        let handle = app.clone();
        std::thread::spawn(move || {
            let state = handle.state::<AppState>();
            match phone::install(&apk, ask) {
                Ok(phone::Install::Asked) => {
                    crate::stats::event(&state, crate::stats::Area::Update, "asked_install");
                    Self::set(&state, |v| v.needs_permission = false);
                }
                Ok(phone::Install::NeedsPermission) => {
                    state.console().info(if ask {
                        "Update: Android's page for allowing installs from the launcher is open"
                    } else {
                        "Update: the launcher may not install apps yet; the player is shown how to allow it"
                    });
                    Self::set(&state, |v| v.needs_permission = true);
                }
                Err(e) => {
                    state
                        .console()
                        .warn(format!("Update: Android's installer refused the APK: {e}"));
                    crate::stats::event(&state, crate::stats::Area::Update, "failed_install");
                    Self::set(&state, |v| {
                        v.phase = Phase::Failed;
                        v.error = Some(UpdateError::Install);
                        v.needs_permission = false;
                    });
                }
            }
        });
        Ok(())
    }

    /// The new version's starts are counted until one goes well.
    fn watch(state: &AppState, to: &str) {
        if let Some(root) = state.data_root()
            && let Err(e) =
                rollback::before_install(&root.path().join(WHATS_NEW_DIR), state.app_version(), to)
        {
            state.console().warn(format!(
                "Update: the launcher could not note the update, so it cannot go back if {to} does not start: {e}"
            ));
        }
    }

    /// The interface has shown: once the launcher has stayed up a little
    /// longer, this start went well.
    pub fn interface_shown<R: Runtime>(&self, app: &AppHandle<R>) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(rollback::HEALTHY_AFTER).await;
            Self::went_well(&handle.state::<AppState>());
        });
    }

    /// A start with the system to the tray shows no interface. Once the launcher
    /// has stayed up as long as a good start must, the start is not counted, so
    /// a version is never left for starts nobody looked at; a start in which
    /// the window opened is judged as any other.
    pub fn started_in_background<R: Runtime>(app: &AppHandle<R>) {
        let handle = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(rollback::HEALTHY_AFTER).await;
            let updates = handle.state::<Arc<Updates>>();
            let state = handle.state::<AppState>();
            if updates.started.load(Ordering::SeqCst) {
                state
                    .console()
                    .info("Update: the window opened during a start in the tray");
                return;
            }
            let Some(root) = state.data_root() else {
                state
                    .console()
                    .warn("Update: a start in the tray has no data folder to note it in");
                return;
            };
            if rollback::uncounted(&root.path().join(WHATS_NEW_DIR), state.app_version()) {
                state.console().info(
                    "Update: a start in the tray stayed up, so it does not count against the new version",
                );
            }
        });
    }

    /// A normal close after the interface showed is a good start too.
    pub fn at_exit(&self, state: &AppState) {
        if self.started.load(Ordering::SeqCst) {
            Self::went_well(state);
        }
    }

    fn went_well(state: &AppState) {
        if let Some(root) = state.data_root() {
            rollback::healthy(&root.path().join(WHATS_NEW_DIR), state.app_version());
        }
    }

    /// "What's new", or the note about going back, was read.
    pub fn dismiss_whats_new(state: &AppState) {
        let view = Self::view(state);
        if let Some(root) = state.data_root() {
            let dir = root.path().join(WHATS_NEW_DIR);
            if let Some(seen) = view.whats_new {
                let _ = std::fs::remove_file(dir.join(format!("notes-{}.json", seen.version)));
            }
            if view.rolled_back.is_some() {
                rollback::forget(&dir);
            }
        }
        Self::set(state, |v| {
            v.whats_new = None;
            v.rolled_back = None;
        });
    }

    /// At start: notices a new version (backup, "What's new") or a return to
    /// this one, and records it.
    pub fn after_start(state: &AppState) {
        let version = state.app_version().to_owned();
        // The APK of this version is in now; one of a newer version waits for the check.
        #[cfg(target_os = "android")]
        if let Some(root) = state.data_root() {
            phone::tidy(root.path(), &version);
        }
        let rolled_back = state
            .data_root()
            .and_then(|root| rollback::went_back(&root.path().join(WHATS_NEW_DIR), &version));
        if let Some(back) = &rolled_back {
            state.console().warn(format!(
                "Update: version {} did not start, so the launcher went back to {version}; {} will not be offered again",
                back.failed, back.failed
            ));
            let failed = back.failed.clone();
            let _ = state.edit_settings(|s| {
                s.skipped_version = Some(failed);
                s.last_version = Some(version.clone());
            });
            Self::set(state, |v| v.rolled_back = rolled_back.clone());
            crate::stats::event(state, crate::stats::Area::Update, "rolled_back");
            return;
        }
        let last = state.settings().last_version;
        if last.as_deref() == Some(version.as_str()) {
            Self::set(state, |_| {});
            return;
        }
        // The first start of a version updated to: from which
        // version to which, both checked as version words.
        if let Some(from) = last.as_deref() {
            crate::stats::event(state, crate::stats::Area::Update, "installed");
            crate::stats::note(
                state,
                &crate::stats::Note::UpdatePath { from, to: &version },
            );
        }
        let whats_new = match state.data_root() {
            Some(root) if last.is_some() => match first_start(root.path(), &version) {
                Ok(notes) => {
                    state.console().info(format!(
                        "Update: first start of {version}; settings and installation records copied to backups/before-{version}"
                    ));
                    notes
                }
                Err(e) => {
                    state.console().warn(format!(
                        "Update: copying the settings before {version} failed: {e}"
                    ));
                    None
                }
            },
            _ => None,
        };
        let _ = state.edit_settings(|s| s.last_version = Some(version));
        Self::set(state, |v| v.whats_new = whats_new);
    }
}

fn rand_seed() -> u32 {
    let bytes = uuid::Uuid::new_v4().into_bytes();
    u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
}

/// Waits in the updater's own reading callback, which cannot await: the
/// stream slows while this worker thread sleeps and the others go on. Only on
/// a runtime of several threads; elsewhere the update goes at full speed.
fn pause_reading(wait: Duration) {
    let threads = tokio::runtime::Handle::try_current()
        .is_ok_and(|handle| handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread);
    if threads {
        tokio::task::block_in_place(|| std::thread::sleep(wait));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_hosted_world_postpones_the_install() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
        let state = AppState::initialize(
            Ok(root),
            "0.1.0",
            crate::validation::MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
            Box::new(crate::state::NoopSink),
        );
        assert!(!Updates::busy_now(&state));
        let permit = state
            .activity()
            .try_acquire_hosting(uuid::Uuid::new_v4(), "op")
            .unwrap();
        assert!(Updates::busy_now(&state), "a world server runs");
        drop(permit);
        assert!(!Updates::busy_now(&state));
    }

    const STABLE: Trust<'static> = Trust {
        channel: "stable",
        key: None,
    };

    fn manifest(version: &str, rollout: u64, revoked: &[&str]) -> Value {
        json!({
            "version": version,
            "notes": "Fixes",
            "url": "https://upd.lapi.sh/releases/x",
            "signature": "",
            "rollout": rollout,
            "mandatory": false,
            "revoked": revoked,
            "notesByLanguage": { "en": "Fixes", "ru": "Исправления" },
            "download": "https://upd.lapi.sh/download/",
            "installable": true,
        })
    }

    #[test]
    fn newer_versions_are_offered_within_the_rollout() {
        let offer = decide("0.1.0", &manifest("0.2.0", 100, &[]), 7, None, &STABLE).unwrap();
        assert_eq!(offer.version, "0.2.0");
        assert_eq!(offer.notes["ru"], "Исправления");
        assert!(!offer.mandatory && offer.installable);
        // 10 %: seeds ending 0..9 are in, others wait.
        assert!(decide("0.1.0", &manifest("0.2.0", 10, &[]), 109, None, &STABLE).is_some());
        assert!(decide("0.1.0", &manifest("0.2.0", 10, &[]), 110, None, &STABLE).is_none());
        assert!(
            decide("0.1.0", &manifest("0.2.0", 0, &[]), 0, None, &STABLE).is_none(),
            "paused"
        );
        assert!(
            decide("0.2.0", &manifest("0.2.0", 100, &[]), 1, None, &STABLE).is_none(),
            "same version"
        );
        assert!(
            decide("0.3.0", &manifest("0.2.0", 100, &[]), 1, None, &STABLE).is_none(),
            "older version"
        );
    }

    struct Keys {
        pk: minisign::PublicKey,
        sk: minisign::SecretKey,
    }

    fn keys() -> Keys {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        Keys {
            pk: pair.pk,
            sk: pair.sk,
        }
    }

    fn b64(text: &str) -> String {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    impl Keys {
        fn public(&self) -> String {
            b64(&self.pk.to_box().unwrap().to_string())
        }

        /// A revocation as `lapi-upd revocation` signs it in CI.
        fn revocation(&self, channels: &[&str], version: &str, back_to: &str) -> Value {
            let text = json!({
                "kind": "revocation", "channels": channels, "version": version,
                "backTo": back_to, "serial": 1,
            })
            .to_string();
            let comment =
                format!("timestamp:1\tfile:revocation\tkind:revocation\tversion:{version}");
            let signature =
                minisign::sign(None, &self.sk, text.as_bytes(), Some(&comment), None).unwrap();
            json!({ "revocation": text, "signature": b64(&signature.to_string()) })
        }
    }

    #[test]
    fn a_signed_revocation_leaves_a_version_even_for_an_older_one() {
        let keys = keys();
        let public = keys.public();
        let trust = Trust {
            channel: "stable",
            key: Some(&public),
        };
        let mut offered = manifest("0.2.0", 0, &["0.3.0"]);
        // The manifest's own list sends nobody back.
        assert!(decide("0.3.0", &offered, 99, None, &trust).is_none());
        offered["revocations"] = json!([keys.revocation(&["stable", "beta"], "0.3.0", "0.2.0")]);
        let offer = decide("0.3.0", &offered, 99, None, &trust).unwrap();
        assert_eq!(offer.version, "0.2.0");
        assert!(offer.mandatory);
        // Never further back than it allows, never for another version or
        // channel, never with another key.
        offered["version"] = json!("0.1.0");
        assert!(decide("0.3.0", &offered, 99, None, &trust).is_none());
        offered["version"] = json!("0.2.0");
        assert!(decide("0.3.1", &offered, 99, None, &trust).is_none());
        offered["revocations"] = json!([keys.revocation(&["beta"], "0.3.0", "0.2.0")]);
        assert!(decide("0.3.0", &offered, 99, None, &trust).is_none());
        offered["revocations"] =
            json!([super::tests::keys().revocation(&["stable"], "0.3.0", "0.2.0")]);
        assert!(decide("0.3.0", &offered, 99, None, &trust).is_none());
        // A signed revocation with its text changed.
        let mut changed = keys.revocation(&["stable"], "0.3.0", "0.2.0");
        changed["revocation"] = json!(
            changed["revocation"]
                .as_str()
                .unwrap()
                .replace("0.2.0", "0.0.1")
        );
        offered["revocations"] = json!([changed]);
        offered["version"] = json!("0.0.1");
        assert!(decide("0.3.0", &offered, 99, None, &trust).is_none());
    }

    #[test]
    fn an_offer_is_signed_for_this_target_and_is_no_other_object() {
        let keys = keys();
        let sig = |comment: &str| {
            let signature = minisign::sign(
                Some(&keys.pk),
                &keys.sk,
                &b"bundle"[..],
                Some(comment),
                None,
            )
            .unwrap();
            b64(&signature.to_string())
        };
        let ours = sig("timestamp:1\tfile:a.AppImage\tversion:9.9.9\ttarget:linux-x86_64");
        assert!(signed_for(&ours, "9.9.9", "linux-x86_64"));
        assert!(signed_for(&ours, "v9.9.9", "linux-x86_64"));
        assert!(!signed_for(&ours, "9.9.9", "linux-aarch64"));
        assert!(!signed_for(&ours, "9.9.9", "windows-x86_64"));
        // An old genuine release offered as a newer version.
        assert!(!signed_for(&ours, "9.9.10", "linux-x86_64"));
        assert!(!signed_for(&ours, "9.9.9-beta.1", "linux-x86_64"));
        assert!(!signed_for(&ours, "", "linux-x86_64"));
        // A release must name both its version and its target.
        for comment in [
            "timestamp:1\tfile:a.AppImage\tversion:9.9.9",
            "timestamp:1\tfile:a.AppImage\ttarget:linux-x86_64",
            "timestamp:1\tfile:a.AppImage",
            "",
        ] {
            assert!(
                !signed_for(&sig(comment), "9.9.9", "linux-x86_64"),
                "{comment:?}"
            );
        }
        // A field must be the whole field, not part of another one.
        assert!(!signed_for(
            &sig("timestamp:1\tfile:a.AppImage\tversion:9.9.9x\ttarget:linux-x86_64"),
            "9.9.9",
            "linux-x86_64"
        ));
        // A signed revocation or list is no install, even naming a version and target.
        assert!(!signed_for(
            &sig(
                "timestamp:1\tfile:revocation\tkind:revocation\tversion:9.9.9\ttarget:linux-x86_64"
            ),
            "9.9.9",
            "linux-x86_64"
        ));
        for junk in ["", "not base64!", &b64("not a signature")] {
            assert!(!signed_for(junk, "9.9.9", "linux-x86_64"), "{junk:?}");
        }
    }

    #[test]
    fn the_stable_channel_takes_no_test_versions() {
        assert!(
            decide(
                "0.1.0",
                &manifest("0.2.0-beta.1", 100, &[]),
                1,
                None,
                &STABLE
            )
            .is_none()
        );
        let beta = Trust {
            channel: "beta",
            key: None,
        };
        assert!(decide("0.1.0", &manifest("0.2.0-beta.1", 100, &[]), 1, None, &beta).is_some());
    }

    #[test]
    fn a_version_that_did_not_start_here_is_never_offered_again() {
        let skipped = Some("0.3.0");
        assert!(decide("0.2.0", &manifest("0.3.0", 100, &[]), 1, skipped, &STABLE).is_none());
        // Not even when this one is revoked and it is the channel's version.
        assert!(
            decide(
                "0.2.0",
                &manifest("0.3.0", 100, &["0.2.0"]),
                1,
                skipped,
                &STABLE
            )
            .is_none()
        );
        // A newer fix is.
        assert!(decide("0.2.0", &manifest("0.3.1", 100, &[]), 1, skipped, &STABLE).is_some());
    }

    #[test]
    fn going_back_restores_the_records_from_before_the_failed_version() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("settings.json"), b"old").unwrap();
        std::fs::create_dir_all(root.join("instances/abc")).unwrap();
        std::fs::write(root.join("instances/abc/instance.json"), b"old record").unwrap();
        back_up(root, "0.3.0").unwrap();
        // The new version rewrites them; a second copy does not replace the first.
        std::fs::write(root.join("settings.json"), b"new").unwrap();
        std::fs::write(root.join("instances/abc/instance.json"), b"new record").unwrap();
        assert_eq!(first_start(root, "0.3.0").unwrap(), None);
        restore_before(root, "0.3.0").unwrap();
        assert_eq!(std::fs::read(root.join("settings.json")).unwrap(), b"old");
        assert_eq!(
            std::fs::read(root.join("instances/abc/instance.json")).unwrap(),
            b"old record"
        );
        // Without a copy nothing is touched.
        restore_before(root, "0.9.0").unwrap();
        assert_eq!(std::fs::read(root.join("settings.json")).unwrap(), b"old");
    }

    #[test]
    fn notice_only_installs_get_the_link() {
        let mut deb = manifest("0.2.0", 100, &[]);
        deb["installable"] = json!(false);
        deb["download"] = json!("https://upd.lapi.sh/releases/0.2.0/Launcher_0.2.0_amd64.deb");
        let offer = decide("0.1.0", &deb, 1, None, &STABLE).unwrap();
        assert!(!offer.installable);
        assert_eq!(
            offer.download_url.as_deref(),
            Some("https://upd.lapi.sh/releases/0.2.0/Launcher_0.2.0_amd64.deb")
        );
        // Only HTTPS links are passed on.
        deb["download"] = json!("javascript:alert(1)");
        assert!(
            decide("0.1.0", &deb, 1, None, &STABLE)
                .unwrap()
                .download_url
                .is_none()
        );
        assert!(decide("0.1.0", &json!({"version": "nonsense"}), 1, None, &STABLE).is_none());
    }

    #[test]
    fn the_first_start_of_a_version_backs_up_settings_and_records() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("settings.json"), b"{\"theme\":\"dark\"}").unwrap();
        std::fs::create_dir_all(root.join("instances/abc")).unwrap();
        std::fs::write(root.join("instances/abc/instance.json"), b"{}").unwrap();
        std::fs::create_dir_all(root.join(WHATS_NEW_DIR)).unwrap();
        let notes = WhatsNew {
            version: "0.2.0".into(),
            notes: [("en".into(), "New".into())].into(),
        };
        std::fs::write(
            root.join(WHATS_NEW_DIR).join("notes-0.2.0.json"),
            serde_json::to_vec(&notes).unwrap(),
        )
        .unwrap();
        let found = first_start(root, "0.2.0").unwrap();
        assert_eq!(found, Some(notes));
        let backup = root.join("backups/before-0.2.0");
        assert_eq!(
            std::fs::read(backup.join("settings.json")).unwrap(),
            b"{\"theme\":\"dark\"}"
        );
        assert!(backup.join("instances/abc.json").is_file());
        assert_eq!(
            first_start(root, "0.3.0").unwrap(),
            None,
            "no notes for 0.3.0"
        );
    }

    #[test]
    fn flatpak_and_unbundled_linux_installs_are_externally_managed() {
        use tauri::utils::config::BundleType;
        assert!(externally_managed(true, true, None, false));
        assert!(externally_managed(true, true, Some(BundleType::Deb), false));
        // AUR / manual Linux binary without a Tauri bundle or AppImage.
        assert!(externally_managed(false, true, None, false));
        // AppImage, .deb, .rpm, and non-Linux installs keep update checks on.
        assert!(!externally_managed(false, true, None, true));
        assert!(!externally_managed(
            false,
            true,
            Some(BundleType::AppImage),
            true
        ));
        assert!(!externally_managed(
            false,
            true,
            Some(BundleType::Deb),
            false
        ));
        assert!(!externally_managed(
            false,
            true,
            Some(BundleType::Rpm),
            false
        ));
        assert!(!externally_managed(
            false,
            false,
            Some(BundleType::Nsis),
            false
        ));
        assert!(!externally_managed(false, false, None, false));
    }
}
