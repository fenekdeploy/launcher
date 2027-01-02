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

mod package;
#[cfg(any(test, target_os = "android"))]
pub mod phone;
pub mod rollback;
pub mod space;
pub mod staged;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::sync::lock;
use space::UpdateSpace;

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
/// How long, and how often, a phone waits for Android's installer to refuse an update.
#[cfg(target_os = "android")]
const REFUSAL_WATCH: Duration = Duration::from_secs(600);
#[cfg(target_os = "android")]
const REFUSAL_LOOK: Duration = Duration::from_secs(2);
/// The longest upd.lapi.sh may go without sending a byte, for a manifest or a package:
/// a stalled answer ends as a network error instead of holding a check, a download or
/// the start that goes back to the version before.
const STALL: Duration = Duration::from_secs(30);
/// Tries in a row at a package that bring nothing before the download is given up.
const TRIES: u32 = 4;
/// What the network cut short is tried again after this, then twice as long each time,
/// up to [`AGAIN_MOST`], and at once when the internet returns.
const AGAIN: Duration = Duration::from_secs(60);
const AGAIN_MOST: Duration = Duration::from_secs(30 * 60);

/// The update public key built in by the Package workflow; none means this
/// build does not look for updates.
pub fn public_key() -> Option<&'static str> {
    option_env!("LAUNCHER_UPDATE_PUBKEY").filter(|k| !k.trim().is_empty())
}

/// How this copy of the launcher receives updates, so the UI can show tailored
/// guidance (copyable `apt`/`dnf`/`flatpak` command vs in-app install).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InstallKind {
    /// Self-updating binary (Windows NSIS, macOS `.app`, Linux AppImage, Android APK).
    #[default]
    #[serde(rename = "self")]
    SelfUpdate,
    /// Debian/Ubuntu `.deb` with our APT repository.
    Deb,
    /// Fedora/RHEL `.rpm` with our DNF repository.
    Rpm,
    /// openSUSE `.rpm` with the same repository read by zypper.
    Zypper,
    /// Sandboxed Flatpak install (`flatpak update to.fenek.launcher`).
    Flatpak,
    /// Unbundled Linux install managed externally (e.g. AUR / system package).
    External,
    /// A phone that got the APK from an app store (IzzyOnDroid, RuStore, …), which then
    /// brings its updates.
    Store,
}

fn detect_install_kind(
    store: bool,
    flatpak: bool,
    linux: bool,
    bundle: Option<tauri::utils::config::BundleType>,
    appimage: bool,
    tools: crate::app_menu::PackageTools,
) -> InstallKind {
    use crate::app_menu::PackageTools;
    if store {
        return InstallKind::Store;
    }
    if flatpak {
        return InstallKind::Flatpak;
    }
    if !linux {
        return InstallKind::SelfUpdate;
    }
    match bundle {
        // The AUR package carries the .deb's program, marker included: pacman updates it.
        Some(tauri::utils::config::BundleType::Deb) if tools == PackageTools::Pacman => {
            InstallKind::External
        }
        Some(tauri::utils::config::BundleType::Deb) => InstallKind::Deb,
        Some(tauri::utils::config::BundleType::Rpm) if tools == PackageTools::Zypper => {
            InstallKind::Zypper
        }
        Some(tauri::utils::config::BundleType::Rpm) => InstallKind::Rpm,
        Some(tauri::utils::config::BundleType::AppImage) => InstallKind::SelfUpdate,
        None if appimage => InstallKind::SelfUpdate,
        _ => InstallKind::External,
    }
}

/// The update delivery kind of this running build.
pub fn current_install_kind() -> InstallKind {
    detect_install_kind(
        from_store(),
        crate::app_menu::is_flatpak(),
        cfg!(target_os = "linux"),
        tauri::utils::platform::bundle_type(),
        std::env::var_os("APPIMAGE").is_some(),
        crate::app_menu::host_package_tools(),
    )
}

/// A phone whose launcher came from an app store: the store updates it, and the launcher
/// never downloads an APK of its own there.
#[cfg(target_os = "android")]
fn from_store() -> bool {
    phone::from_store()
}
#[cfg(not(target_os = "android"))]
fn from_store() -> bool {
    false
}

/// Whether this install receives binary updates from an external store or package
/// manager without an updater manifest of its own (Flatpak, a non-bundle Linux
/// install such as AUR, a phone's app store). `.deb` and `.rpm` keep `false` so the
/// player still gets the notice-only manifest.
fn externally_managed(
    store: bool,
    flatpak: bool,
    linux: bool,
    bundle: Option<tauri::utils::config::BundleType>,
    appimage: bool,
    tools: crate::app_menu::PackageTools,
) -> bool {
    matches!(
        detect_install_kind(store, flatpak, linux, bundle, appimage, tools),
        InstallKind::Flatpak | InstallKind::External | InstallKind::Store
    )
}

/// Whether this install should check `upd.lapi.sh` for launcher binary updates.
/// Signed data, routes, and skins-mod refreshes still use [`public_key`] directly.
pub fn self_update_configured() -> bool {
    public_key().is_some()
        && !externally_managed(
            from_store(),
            crate::app_menu::is_flatpak(),
            cfg!(target_os = "linux"),
            tauri::utils::platform::bundle_type(),
            std::env::var_os("APPIMAGE").is_some(),
            crate::app_menu::host_package_tools(),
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
    if !manual && (settings.update_mode == UpdateMode::Off || state.offline()) {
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

/// Measures Cloudflare and every edge and uses the best. The background
/// loop in `lib.rs` runs it before the signed lists ([`refresh_lists`], a task of its
/// own), so a dead or throttled Cloudflare costs no list's timeout and a list that
/// hangs never holds back the next measurement (the outage drill)
/// measured two minutes and more before this). Kept files are loaded once via
/// [`load_routes`].
pub async fn measure_ways(state: &AppState) {
    let Some(root) = state.data_root() else {
        return;
    };
    load_routes(state);
    if state.offline() {
        return;
    }
    let Ok(client) =
        crate::net::PublicClient::new(crate::net::SourcePolicy::Routes, state.app_version())
    else {
        return;
    };
    measure_routes(state, &root, &client).await;
}

/// Asks the update server, on the way in use, for the signed list of the ways to our
/// servers, switches, Windows-only RTX Remix list, and signed data. A newer list
/// of the ways asks for a measurement when `measured` (a way it did not know yet).
pub async fn refresh_lists(state: &AppState, measured: bool, reconnected: bool) {
    let Some(root) = state.data_root() else {
        return;
    };
    load_routes(state);
    if state.offline() {
        return;
    }
    let Ok(client) =
        crate::net::PublicClient::new(crate::net::SourcePolicy::Routes, state.app_version())
    else {
        return;
    };
    if let Some(key) = public_key() {
        match crate::routes::refresh(&root, &client, key).await {
            Some(crate::routes::Taken::Refused) => state
                .console()
                .warn("The list of the ways to our servers from the update server was refused"),
            Some(crate::routes::Taken::New) if measured => crate::routes::probe::ask(),
            _ => {}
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
        let mut new = Vec::new();
        for (kind, taken) in crate::signed_data::refresh(&root, &client, key).await {
            match taken {
                crate::signed_data::Taken::New => new.push(kind.to_string()),
                crate::signed_data::Taken::Refused => state.console().warn(format!(
                    "Signed data from the update server was refused: {kind}"
                )),
                crate::signed_data::Taken::Same => {}
            }
        }
        // One entry for all of them: a first start takes some twenty.
        if !new.is_empty() {
            state.console().info(format!(
                "Signed data from the update server in use: {}",
                new.join(", ")
            ));
        }
    }
}

/// Measures the ways and uses the best, counting what it found for the
/// anonymous statistics and saying a change in the console.
async fn measure_routes(
    state: &AppState,
    root: &crate::storage::paths::DataRoot,
    client: &crate::net::PublicClient,
) {
    let changed = crate::routes::probe::measure_and_choose(root, client).await;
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
    /// No room for the new version: the launcher says how much it takes
    /// ([`UpdateView::space`]), or a phone's installer refused it.
    Storage,
    /// A phone's installer was not allowed to install it (a work profile, parental rules,
    /// Play Protect).
    Blocked,
    /// A phone's installer found a launcher signed by someone else (a store's copy): the
    /// download link is the way, after removing that copy.
    Conflict,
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
    /// Why there is no room ([`UpdateError::Storage`]): the update goes on by itself once
    /// there is ([`Updates::room_again`]).
    pub space: Option<UpdateSpace>,
    pub whats_new: Option<WhatsNew>,
    /// The launcher went back to this version: the newer one did not start.
    pub rolled_back: Option<rollback::RolledBack>,
    /// A phone may not install apps from the launcher yet: the player is shown how to
    /// allow it, and the install goes on when they come back.
    pub needs_permission: bool,
    /// How this copy of the launcher receives updates (`self`, `deb`, `rpm`, `flatpak`, `external`).
    pub install_kind: InstallKind,
    /// macOS: set when the launcher runs from a disk image or App Translocation and
    /// needs to move into Applications before it can self-update.
    pub misplaced: Option<crate::app_place::Place>,
    /// A copy moved out of its installed folder: it installs an update only with
    /// "Restart now", never when it closes.
    pub restart_only: bool,
}

/// What the manifest offers this install.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub version: String,
    pub installable: bool,
    pub mandatory: bool,
    /// A signed revocation of the running version sends the launcher to it: once there,
    /// a failed start never goes back to the revoked version.
    pub revoked: bool,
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

/// The package's address on the way in use: the manifest names it on
/// Cloudflare's name, which a launcher on an edge may not reach. Any other address
/// stays; the package's signature is checked wherever it comes from.
fn on_current_way(update: &mut Update) {
    if let Some(moved) = crate::routes::rerouted(&update.download_url) {
        update.download_url = moved;
    }
}

/// The page a notice links to, on the way in use as the package is.
fn link_on_current_way(link: Option<String>) -> Option<String> {
    link.map(|link| {
        url::Url::parse(&link)
            .ok()
            .and_then(|url| crate::routes::rerouted(&url))
            .map_or(link, String::from)
    })
}

/// The updater with the update key, whose every read waits at most [`STALL`]: its own
/// limit covers the manifest only, never the package's body.
fn updater_with<R: Runtime>(app: &AppHandle<R>, key: &str) -> tauri_plugin_updater::UpdaterBuilder {
    app.updater_builder()
        .pubkey(key)
        .configure_client(|client| client.read_timeout(STALL))
}

/// Whether a silent install would land where this launcher runs. The Windows package
/// installs into the folder the system has registered for the launcher, whatever folder
/// it is started from: a copy moved elsewhere, or one on a computer where nothing is
/// registered, would update another install, or none, and stay as it is. Such a copy
/// gets the download link instead.
#[cfg(windows)]
pub fn installed_here() -> bool {
    let here = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    match (here, registered_folder()) {
        (Some(here), Some(registered)) => same_folder(&here, &registered),
        _ => false,
    }
}

#[cfg(not(windows))]
pub fn installed_here() -> bool {
    true
}

/// Whether this launcher can update itself: in its installed folder through the
/// package, or, as a copy moved elsewhere, through the updating splash, which puts the
/// new program files into the copy's own folder and leaves the installed one alone. A
/// moved copy installs only with "Restart now", the one path through the splash.
fn updates_here() -> bool {
    installed_here() || staged::splash_available()
}

/// The folder the Windows package registered (its own key first, then its uninstall
/// entry), as the installer's updating helper reads it.
#[cfg(windows)]
fn registered_folder() -> Option<PathBuf> {
    let read = |key: &str, name: &str| {
        windows_registry::CURRENT_USER
            .open(key)
            .ok()?
            .get_string(name)
            .ok()
    };
    read(r"Software\Fenek Launcher contributors\Fenek Launcher", "")
        .or_else(|| {
            read(
                r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Fenek Launcher",
                "InstallLocation",
            )
        })
        .map(|folder| folder.trim().trim_matches('"').to_owned())
        .filter(|folder| !folder.is_empty())
        .map(PathBuf::from)
}

/// Whether two paths name the same existing folder; Windows' names ignore case.
#[cfg_attr(not(windows), allow(dead_code))]
fn same_folder(a: &Path, b: &Path) -> bool {
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(a), Ok(b)) => {
            a == b || a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
        }
        _ => false,
    }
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
        revoked,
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

/// The copy for a new attempt at `version`: one left from an earlier update to the
/// same version holds what the records were then, not now, and goes first.
fn back_up_afresh(root: &Path, version: &str) -> std::io::Result<()> {
    let backup = backup_dir(root, version);
    if backup.exists() {
        std::fs::remove_dir_all(&backup)?;
    }
    back_up(root, version)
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

/// What [`at_start`] found, for the launcher's log once it has one.
pub struct StartNote {
    pub line: String,
    /// Why an update that was handed to the installer is not there: counted with the
    /// installs that failed, which a silent installer would otherwise hide.
    pub why_not: Option<&'static str>,
}

/// At start, before the settings are read (stage 2): counts the start of
/// a new version and backs up what it may change; after the starts that did not
/// go well, installs the version before and starts it, so this does not return.
/// What went wrong on the way back, or an update that never got installed, is returned
/// for the log.
pub fn at_start<R: Runtime>(app: &AppHandle<R>, root: &Path) -> Option<StartNote> {
    let current = app.package_info().version.to_string();
    let dir = root.join(WHATS_NEW_DIR);
    let problem = |line: String| StartNote {
        line,
        why_not: None,
    };
    match rollback::on_start(&dir, &current) {
        rollback::Start::Normal => None,
        rollback::Start::NotInstalled { to, by } => Some(StartNote {
            line: format!(
                "Update: version {to} was handed to the installer and did not install; this is still {current}"
            ),
            why_not: Some(staged::why_not(by)),
        }),
        rollback::Start::First { fresh } => if fresh {
            back_up_afresh(root, &current)
        } else {
            back_up(root, &current)
        }
        .err()
        .map(|e| {
            problem(format!(
                "Update: copying the settings before {current} failed: {e}"
            ))
        }),
        rollback::Start::NoWayBack { revoked } => Some(problem(format!(
            "Update: this version did not start before, but {revoked}, the version before, was withdrawn; the launcher stays on {current}"
        ))),
        rollback::Start::GoBack { .. } if !installed_here() => Some(problem(
            "Update: this version did not start before, but this launcher runs outside its installed folder, so it cannot go back by itself".to_owned(),
        )),
        rollback::Start::GoBack { to, failed } => {
            eprintln!("Version {failed} did not start; going back to {to}");
            let handle = app.clone();
            let root = root.to_path_buf();
            let back = std::thread::spawn(move || {
                tauri::async_runtime::block_on(go_back(&handle, &root, &to, &failed))
            })
            .join()
            .unwrap_or_else(|_| Err("going back stopped".to_owned()))
            // Installed here, on the main thread: a Mac asks for the administrator's
            // password through it, which a thread waited on here would never get.
            .and_then(|(update, bytes)| update.install(&bytes).map_err(|e| e.to_string()));
            match back {
                // Windows does not get here: the installer starts the version.
                Ok(()) => app.restart(),
                Err(e) => Some(problem(format!(
                    "Update: this version did not start before; going back failed: {e}"
                ))),
            }
        }
    }
}

/// Downloads the version `to` (signed, its own manifest on upd.lapi.sh) and puts the
/// records back as they were before `failed`: the update and its file, to install.
async fn go_back<R: Runtime>(
    app: &AppHandle<R>,
    root: &Path,
    to: &str,
    failed: &str,
) -> Result<(Update, Vec<u8>), String> {
    let key = public_key().ok_or("this build has no update key")?;
    // It runs before the launcher loads its ways: the list kept and the way
    // chosen before lead to the version too, for a player Cloudflare does not reach.
    if let Ok(data) = crate::storage::paths::DataRoot::new(root.to_path_buf()) {
        crate::routes::load_kept(&data, key);
        crate::routes::probe::load_chosen(&data);
    }
    let url = url::Url::parse(&format!(
        "{}{}",
        base(),
        VERSION_ENDPOINT.replace("{version}", to)
    ))
    .map_err(|e| e.to_string())?;
    // The window waits for this: a stalled answer ends after STALL, and a package
    // that keeps coming downloads as long as it takes.
    let update = updater_with(app, key)
        .endpoints(vec![url])
        .and_then(|b| {
            b.version_comparator(|_, _| true)
                .timeout(Duration::from_secs(60))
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
    let mut update = update;
    on_current_way(&mut update);
    let bytes = update
        .download(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
    restore_before(root, failed).map_err(|e| format!("restoring the settings: {e}"))?;
    rollback::record_going_back(&root.join(WHATS_NEW_DIR), failed, to)
        .map_err(|e| e.to_string())?;
    Ok((update, bytes))
}

/// A verified update ready to install; on desktop the payload normally lives on
/// disk (`staged::keep`) rather than pinned in RAM, falling back to `Some(bytes)`
/// only if disk staging failed.
struct ReadyUpdate {
    update: Update,
    origin: Origin,
    #[cfg_attr(
        target_os = "android",
        expect(dead_code, reason = "a phone keeps its checked APK in a file")
    )]
    bytes: Option<Vec<u8>>,
    /// The package's size: what is shown of an update may be about another download.
    size: u64,
}

/// Where an offer came from: the channel that offered it, which must still be the
/// player's when it installs, and whether a signed revocation of the running version
/// sent it.
#[derive(Clone)]
struct Origin {
    channel: String,
    #[cfg_attr(
        target_os = "android",
        expect(dead_code, reason = "a phone does not go back to a version before")
    )]
    from_revoked: bool,
}

/// The downloaded update waiting for the launcher to close.
#[derive(Default)]
pub struct Updates {
    offered: Mutex<Option<(Update, Origin)>>,
    ready: Mutex<Option<ReadyUpdate>>,
    /// Held while the room is asked again ([`Updates::room_again`]).
    asking: Mutex<()>,
    /// A check or download runs.
    busy: AtomicBool,
    /// The interface has shown in this run.
    started: AtomicBool,
    /// When the last check began: a phone that comes back to the launcher later than
    /// [`EVERY`] after it checks again.
    checked: Mutex<Option<Instant>>,
    /// What the network cut short.
    left: Mutex<Option<Left>>,
    /// How often in a row it did.
    cut: AtomicU32,
    /// [`Updates::left`] changed.
    changed: tokio::sync::Notify,
}

/// A check or a download to try again, and when.
#[derive(Clone, Copy)]
struct Left {
    /// The player pressed for the download: the next check downloads what is offered then
    /// also where it would not by itself.
    pressed: bool,
    at: Instant,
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
        // Made only when the flag was free: a `Busy` made and dropped for a refused start
        // would free the flag of the check that holds it.
        (!self.busy.swap(true, Ordering::SeqCst)).then(|| Busy(&self.busy))
    }

    /// Leaves a check or a download the network cut short for [`Updates::look`]. A download
    /// the player pressed for stays one when a later check is cut short too.
    fn leave(&self, pressed: bool) {
        let cut = self.cut.fetch_add(1, Ordering::Relaxed);
        let wait = AGAIN.saturating_mul(1 << cut.min(5)).min(AGAIN_MOST);
        let mut left = lock(&self.left);
        *left = Some(Left {
            pressed: pressed || left.is_some_and(|before| before.pressed),
            at: Instant::now() + wait,
        });
        drop(left);
        self.changed.notify_one();
    }

    /// The package came, or there is none: nothing is left to try again.
    fn went_through(&self) {
        self.cut.store(0, Ordering::Relaxed);
        *lock(&self.left) = None;
    }

    /// The internet returned: what it cut short goes on now.
    pub fn network_back(&self) {
        if let Some(left) = lock(&self.left).as_mut() {
            left.at = Instant::now();
            self.changed.notify_one();
        }
    }

    /// Waits for the next [`Updates::look`]: [`EVERY`], or sooner for what the network
    /// cut short.
    pub async fn rest(&self) {
        let next = Instant::now() + EVERY;
        loop {
            let at = lock(&self.left).map_or(next, |left| left.at.min(next));
            tokio::select! {
                () = tokio::time::sleep_until(at.into()) => return,
                () = self.changed.notified() => {}
            }
        }
    }

    /// Whether a verified update is downloaded and waiting to be installed.
    pub fn is_ready(&self) -> bool {
        lock(&self.ready).is_some()
    }
}

/// Removes an APK or staged package kept for an update that will not install.
fn staged_forget(state: &AppState) {
    if let Some(root) = state.data_root() {
        package::forget(root.path());
        #[cfg(target_os = "android")]
        phone::forget(root.path());
        #[cfg(not(target_os = "android"))]
        staged::forget(root.path());
    }
}

/// The version never offered here again: the one the settings keep, or, while they
/// could not keep it, the one the note about going back names.
fn skipped_version(
    state: &AppState,
    settings: &crate::storage::models::Settings,
) -> Option<String> {
    settings.skipped_version.clone().or_else(|| {
        let root = state.data_root()?;
        rollback::went_back(&root.path().join(WHATS_NEW_DIR), state.app_version())
            .map(|back| back.failed)
    })
}

/// An install that failed here is counted here: the next start does not count it again
/// as an update that never got installed ([`at_start`]).
fn not_installing(state: &AppState) {
    if let Some(root) = state.data_root() {
        rollback::not_installing(&root.path().join(WHATS_NEW_DIR));
    }
}

/// An update that did not go in, and why, by a word of `stats::usage::UPDATE_FAILS`.
pub(crate) fn count_failed_install(state: &AppState, why: &'static str) {
    use crate::stats::{Area, event, usage};
    event(state, Area::Update, "failed_install");
    event(state, Area::UpdateFail, why);
    event(state, Area::UpdateFailOs, usage::this_os());
}

/// Why the updater could not install, as a word of `stats::usage::UPDATE_FAILS`.
fn install_error_word(error: &tauri_plugin_updater::Error) -> &'static str {
    use tauri_plugin_updater::Error;
    match error {
        Error::Io(e) => match e.kind() {
            std::io::ErrorKind::PermissionDenied => "denied",
            std::io::ErrorKind::StorageFull => "disk",
            _ => "other",
        },
        Error::AuthenticationFailed => "denied",
        Error::Minisign(_)
        | Error::SignatureUtf8(_)
        | Error::Base64(_)
        | Error::SignedVersionMismatch { .. }
        | Error::MissingSignedVersion => "signature",
        _ => "other",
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
    match what {
        "checking" => crate::stats::event(state, crate::stats::Area::Update, "failed_check"),
        "downloading" => crate::stats::event(state, crate::stats::Area::Update, "failed_download"),
        _ => {
            not_installing(state);
            count_failed_install(state, install_error_word(error));
        }
    }
    if kind == UpdateError::Signature {
        crate::stats::event(state, crate::stats::Area::Update, "bad_signature");
    }
    kind
}

/// Whether the player is currently sitting in a voice call (must never be
/// interrupted by a background update restart).
fn voice_in_call<R: Runtime>(app: &AppHandle<R>) -> bool {
    app.try_state::<Arc<crate::voice::call::Voice>>()
        .is_some_and(|voice| voice.state().room.is_some())
}

impl Updates {
    fn view(state: &AppState) -> UpdateView {
        let mut view = state.update();
        view.configured = self_update_configured();
        view.install_kind = current_install_kind();
        view.misplaced = crate::app_place::place();
        view.restart_only = !installed_here();
        view
    }

    fn set(state: &AppState, edit: impl FnOnce(&mut UpdateView)) {
        let mut view = Self::view(state);
        edit(&mut view);
        if view.phase != Phase::Failed || view.error != Some(UpdateError::Storage) {
            view.space = None;
        }
        state.set_update(view);
    }

    /// Says that the update waits for room.
    fn no_room(state: &AppState, space: UpdateSpace) {
        state.console().warn(format!(
            "Update: not enough free space: it needs {} bytes, {} are free",
            space.need, space.free
        ));
        Self::set(state, |v| {
            v.phase = Phase::Failed;
            v.error = Some(UpdateError::Storage);
            v.space = Some(space);
        });
    }

    /// The room a downloaded package of `size` bytes lacks to be put in.
    fn short_to_install(state: &AppState, size: u64) -> Option<UpdateSpace> {
        space::short(state.data_root()?.path(), size, 0)
    }

    /// The package waits to be installed, or first for room.
    fn show_ready(state: &AppState, size: u64) {
        Self::set(state, |v| {
            v.phase = Phase::Ready;
            v.downloaded = size;
            v.total = Some(size);
        });
        if let Some(space) = Self::short_to_install(state, size) {
            Self::no_room(state, space);
        }
    }

    /// What the update still waits for, asked again. With room for it, it goes on: a
    /// downloaded one is ready, another downloads.
    pub fn room_again<R: Runtime>(self: &Arc<Self>, app: &AppHandle<R>) -> Option<UpdateSpace> {
        let state = app.state::<AppState>();
        // The window and the bar behind it both ask: only the first one with room goes on.
        let _one = lock(&self.asking);
        let was = Self::view(&state).space?;
        let here = self.is_ready();
        let coming = if here {
            0
        } else {
            let version = lock(&self.offered).as_ref()?.0.version.clone();
            let held = package::place(state.data_root()?.path(), &version)
                .map_or(0, |path| package::held(&path));
            was.package.saturating_sub(held)
        };
        let now = space::short(state.data_root()?.path(), was.package, coming);
        if let Some(space) = &now {
            // Another disk may be the short one by now.
            if (space.need, &space.disk, space.data_disk) != (was.need, &was.disk, was.data_disk) {
                Self::set(&state, |v| v.space = Some(space.clone()));
            }
            return now;
        }
        // Held while the phase is set: an update dropped since the disks were asked is not
        // shown again, and one dropped from here on says so after this.
        if here {
            let ready = lock(&self.ready);
            if ready.is_some() {
                Self::set(&state, |v| {
                    v.phase = Phase::Ready;
                    v.downloaded = was.package;
                    v.total = Some(was.package);
                });
            }
        } else {
            let offered = lock(&self.offered);
            if offered.is_none() {
                return None;
            }
            Self::set(&state, |v| {
                v.phase = Phase::Available;
                v.error = None;
            });
            drop(offered);
            let updates = Arc::clone(self);
            let handle = app.clone();
            tauri::async_runtime::spawn(async move { updates.download(&handle).await });
        }
        None
    }

    /// Whether a downloaded update must wait for room before it is put in; the player is
    /// told, and the package stays.
    fn waits_for_room(&self, state: &AppState) -> bool {
        let Some(size) = lock(&self.ready).as_ref().map(|ready| ready.size) else {
            return false;
        };
        let Some(space) = Self::short_to_install(state, size) else {
            return false;
        };
        Self::no_room(state, space);
        true
    }

    /// Notice-only check for externally managed builds (Flatpak / AUR, a phone's store):
    /// surfaces an update ONLY when the channel marks it `mandatory` (or revokes
    /// the running version), so players never stay stuck on a broken build.
    async fn check_external_mandatory(&self, state: &AppState, key: &str, seed: u32) {
        let settings = state.settings();
        let Ok(client) =
            crate::net::PublicClient::new(crate::net::SourcePolicy::Routes, state.app_version())
        else {
            return;
        };
        // A phone reads its own manifest: its versions are the APK's.
        #[cfg(target_os = "android")]
        let endpoint = format!(
            "{}{}",
            base(),
            ENDPOINT.replace("{channel}", settings.update_channel.path())
        );
        // Flatpak and the AUR read the .deb's manifest of this processor (x86_64 or
        // aarch64): its versions are the same.
        #[cfg(not(target_os = "android"))]
        let endpoint = format!(
            "{}/v1/{}/linux-{}-deb.json",
            base(),
            settings.update_channel.path(),
            std::env::consts::ARCH
        );
        let Ok(url) = url::Url::parse(&endpoint) else {
            return;
        };
        let manifest = match client.fetch_document(&url, |r| r, 256 * 1024).await {
            Ok((status, _, body)) if status.is_success() => {
                serde_json::from_slice::<Value>(&body).ok()
            }
            _ => None,
        };
        let Some(manifest) = manifest else {
            // Counted like a failed check of a self-updating build.
            crate::stats::event(state, crate::stats::Area::Update, "failed_check");
            return;
        };
        let current = state.app_version().to_owned();
        let skipped = skipped_version(state, &settings);
        let offer = decide(
            &current,
            &manifest,
            seed,
            skipped.as_deref(),
            &Trust {
                channel: settings.update_channel.path(),
                key: Some(key),
            },
        );
        match offer {
            Some(offer) if offer.mandatory => {
                crate::stats::event(state, crate::stats::Area::Update, "found");
                // Flatpak, the AUR and a phone's store update through their own stores:
                // the manifest's link is none of them (find-bugs P14).
                let download_url: Option<String> = None;
                Self::set(state, |v| {
                    v.phase = Phase::Notice;
                    v.version = Some(offer.version.clone());
                    v.notes = offer.notes.clone();
                    v.mandatory = true;
                    v.download_url = download_url;
                    v.error = None;
                });
                state.console().info(format!(
                    "Update: mandatory version {} is available",
                    offer.version
                ));
            }
            _ => self.nothing_offered(state),
        }
    }

    /// Asks the channel's manifest; `manual` reports a failure to the player.
    pub async fn check<R: Runtime>(&self, app: &AppHandle<R>, manual: bool) {
        self.check_then(app, manual, false).await;
    }

    /// [`Self::check`]. `pressed`: the network cut short a download the player pressed
    /// for, and what the channel offers now is downloaded for it.
    async fn check_then<R: Runtime>(&self, app: &AppHandle<R>, manual: bool, pressed: bool) {
        let state = app.state::<AppState>();
        let Some(key) = public_key() else {
            return;
        };
        let settings = state.settings();
        if !manual && !pressed && settings.update_mode == UpdateMode::Off {
            return;
        }
        if manual && let Some(connection) = app.try_state::<Arc<crate::connectivity::Monitor>>() {
            connection
                .look_again(&state, crate::connectivity::LOOK_AGAIN)
                .await;
        }
        if state.offline() {
            self.leave(pressed);
            // Not over a download or an update that is ready.
            if manual && let Some(_busy) = self.start() {
                Self::set(&state, |v| {
                    if !matches!(v.phase, Phase::Downloading | Phase::Ready) {
                        v.phase = Phase::Failed;
                        v.error = Some(UpdateError::Network);
                    }
                });
            }
            return;
        }
        let Some(busy) = self.start() else {
            if pressed {
                self.leave(true);
            }
            return;
        };
        // An update downloaded on the channel the player has left is not theirs now.
        let channel = settings.update_channel.path();
        let other_channel = lock(&self.ready)
            .as_ref()
            .is_some_and(|ready| ready.origin.channel != channel);
        if other_channel {
            self.drop_ready(&state, "it came from another channel");
        }
        // A download under way finishes first. A ready update is checked again like any
        // offer: one the channel no longer offers (paused, revoked, replaced) goes before
        // it can install on close.
        if Self::view(&state).phase == Phase::Downloading {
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
        if !self_update_configured() {
            // Flatpak / AUR / a phone's app store: binary self-updates stay off, but
            // mandatory / revoked releases still surface as a clear notice.
            if matches!(
                current_install_kind(),
                InstallKind::Flatpak | InstallKind::External | InstallKind::Store
            ) {
                self.check_external_mandatory(&state, key, seed).await;
            }
            return;
        }
        let endpoint = format!(
            "{}{}",
            base(),
            ENDPOINT.replace("{channel}", settings.update_channel.path())
        );
        let built = url::Url::parse(&endpoint)
            .map_err(|_| tauri_plugin_updater::Error::UnsupportedOs)
            .and_then(|url| {
                let builder = updater_with(app, key);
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
        let skipped = skipped_version(&state, &settings);
        if found.is_ok() {
            // The pauses stay long (`cut`): a package that never comes would otherwise be
            // asked for every minute, each time after a check that went well.
            *lock(&self.left) = None;
        }
        match found {
            Ok(Some(update)) => match decide(
                &current,
                &update.raw_json,
                seed,
                skipped.as_deref(),
                &Trust {
                    channel: settings.update_channel.path(),
                    key: Some(key),
                },
            ) {
                Some(offer) => {
                    let ready = lock(&self.ready)
                        .as_ref()
                        .map(|ready| ready.update.version.trim_start_matches('v').to_owned());
                    if let Some(ready) = ready {
                        if ready == offer.version.trim_start_matches('v') && offer.installable {
                            // It may have waited for room.
                            if let Some(space) = Self::view(&state).space {
                                Self::show_ready(&state, space.package);
                            }
                            return;
                        }
                        self.drop_ready(&state, "the channel offers another version now");
                    }
                    // Notice-only manifests (.deb / .rpm) carry no binary signature;
                    // installable offers must always carry a signature matching this
                    // platform and version.
                    if offer.installable && !fits_here(&update) {
                        state
                            .console()
                            .warn("Update: the offered file is signed for another install");
                        crate::stats::event(&state, crate::stats::Area::Update, "bad_signature");
                        // A check the player asked for says it found a file it refused,
                        // never that the launcher is up to date.
                        if manual {
                            staged_forget(&state);
                            Self::set(&state, |v| {
                                v.phase = Phase::Failed;
                                v.error = Some(UpdateError::Signature);
                            });
                        } else {
                            self.nothing_offered(&state);
                        }
                        return;
                    }
                    crate::stats::event(&state, crate::stats::Area::Update, "found");
                    let here = !offer.installable || updates_here();
                    if !here {
                        state.console().info(
                            "Update: this launcher runs outside its installed folder; the update is shown with its download link",
                        );
                    }
                    let installable = offer.installable && here;
                    let misplaced = crate::app_place::place();
                    Self::set(&state, |v| {
                        v.phase = if installable {
                            Phase::Available
                        } else {
                            Phase::Notice
                        };
                        v.version = Some(offer.version.clone());
                        v.notes = offer.notes.clone();
                        v.mandatory = offer.mandatory;
                        v.download_url = link_on_current_way(offer.download_url.clone());
                        v.misplaced = misplaced;
                        v.error = None;
                    });
                    state
                        .console()
                        .info(format!("Update: version {} is available", offer.version));
                    if installable {
                        let origin = Origin {
                            channel: channel.to_owned(),
                            from_revoked: offer.revoked,
                        };
                        #[cfg(target_os = "android")]
                        if self.take_kept(&state, &update, &origin).await {
                            return;
                        }
                        #[cfg(not(target_os = "android"))]
                        if misplaced.is_none() && self.take_staged(&state, &update, &origin).await {
                            return;
                        }
                        *lock(&self.offered) = Some((update, origin));
                        // On macOS, wait until the player moves the launcher out of its
                        // disk image / App Translocation before downloading an update
                        // that cannot overwrite the read-only bundle.
                        if misplaced.is_some() {
                            return;
                        }
                        // A phone on mobile data downloads on a press only.
                        #[cfg(target_os = "android")]
                        let metered = settings.metered || phone::metered();
                        #[cfg(not(target_os = "android"))]
                        let metered = settings.metered;
                        if (pressed || settings.update_mode == UpdateMode::Auto) && !metered {
                            drop(busy);
                            self.download_with(app, !pressed).await;
                        }
                    }
                }
                None => self.nothing_offered(&state),
            },
            Ok(None) => self.nothing_offered(&state),
            Err(e) => {
                let message = failure(&state, "checking", &e);
                if message == UpdateError::Network {
                    self.leave(pressed);
                    look_at_the_network(app);
                }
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
        self.went_through();
        // A ready update, an APK or staged package kept for a version no longer offered
        // is not installed.
        let dropped = lock(&self.ready).take().is_some();
        // Nor is one that only waits for room or for a press.
        *lock(&self.offered) = None;
        if dropped {
            state
                .console()
                .info("Update: the downloaded update was dropped: the channel no longer offers it");
        }
        staged_forget(state);
        Self::set(state, |v| {
            v.phase = Phase::Idle;
            v.error = None;
        });
    }

    /// A downloaded update that may not install any more (`why`): it goes, with its
    /// file, and the next check starts over.
    fn drop_ready(&self, state: &AppState, why: &str) {
        let dropped = lock(&self.ready).take().is_some();
        *lock(&self.offered) = None;
        staged_forget(state);
        if dropped {
            state
                .console()
                .info(format!("Update: the downloaded update was dropped: {why}"));
        }
        Self::set(state, |v| {
            v.phase = Phase::Idle;
            v.error = None;
        });
    }

    /// The ready update, when it may still install: offered on the player's channel
    /// now, and into this launcher's own folder.
    #[cfg(not(target_os = "android"))]
    fn take_ready(&self, state: &AppState) -> Option<ReadyUpdate> {
        let ready = lock(&self.ready).take()?;
        if ready.origin.channel != state.settings().update_channel.path() {
            self.drop_ready(state, "it came from another channel");
            return None;
        }
        if !updates_here() {
            self.drop_ready(state, "this launcher runs outside its installed folder");
            return None;
        }
        Some(ready)
    }

    /// The ready package could not be read back: it goes, and the player sees a failure
    /// from which a new check and download start, not a Ready with nothing behind it.
    #[cfg(not(target_os = "android"))]
    fn package_lost(state: &AppState, when: &str, error: &str) {
        state.console().warn(format!(
            "Update: could not read staged package {when}: {error}"
        ));
        staged_forget(state);
        Self::set(state, |v| {
            v.phase = Phase::Failed;
            v.error = Some(UpdateError::Install);
        });
    }

    /// Desktop equivalent of [`Self::take_kept`]: promotes a previously staged
    /// package for `update.version` directly to `Phase::Ready` without re-downloading.
    #[cfg(not(target_os = "android"))]
    async fn take_staged(&self, state: &AppState, update: &Update, origin: &Origin) -> bool {
        let Some(root) = state.data_root() else {
            return false;
        };
        let kept = staged::kept(root.path());
        if kept.as_deref() != Some(update.version.as_str()) {
            if kept.is_some() {
                staged::forget(root.path());
            }
            return false;
        }
        // Only a package that still matches this offer's signature waits as ready; a
        // short or changed one goes, and the offer downloads again (find-bugs P11).
        let version = update.version.clone();
        let kept = root.clone();
        let Some(size) = checked_size(update, move || staged::read(kept.path(), &version)).await
        else {
            staged::forget(root.path());
            return false;
        };
        state.console().info(format!(
            "Update: version {} was already downloaded and waits to be installed",
            update.version
        ));
        *lock(&self.ready) = Some(ReadyUpdate {
            update: update.clone(),
            origin: origin.clone(),
            bytes: None,
            size,
        });
        Self::show_ready(state, size);
        true
    }

    /// A phone that kept the checked APK of the offered version, downloaded before a
    /// restart, offers to install it at once; one of another version goes.
    #[cfg(target_os = "android")]
    async fn take_kept(&self, state: &AppState, update: &Update, origin: &Origin) -> bool {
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
        // Only an APK that still matches this offer's signature waits as ready: a short
        // or damaged one goes, and the update downloads again.
        let apk = phone::apk_path(root.path(), &update.version);
        let read =
            move || apk.map_or_else(|| Err(std::io::ErrorKind::NotFound.into()), std::fs::read);
        let Some(size) = checked_size(update, read).await else {
            phone::forget(root.path());
            return false;
        };
        state.console().info(format!(
            "Update: version {} was downloaded and checked before; it waits for Install",
            update.version
        ));
        *lock(&self.ready) = Some(ReadyUpdate {
            update: update.clone(),
            origin: origin.clone(),
            bytes: None,
            size,
        });
        Self::show_ready(state, size);
        true
    }

    /// How long the launcher waits after its start before the first check: a phone
    /// or desktop with a staged update offers it almost at once.
    pub fn first_wait(state: &AppState) -> Duration {
        #[cfg(target_os = "android")]
        if state
            .data_root()
            .is_some_and(|root| phone::kept(root.path()).is_some())
        {
            return Duration::from_secs(3);
        }
        #[cfg(not(target_os = "android"))]
        if state
            .data_root()
            .is_some_and(|root| staged::kept(root.path()).is_some())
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

    /// The launcher's own look: a check, which goes on with a download the network cut
    /// short. The channel is asked first: the version may be withdrawn or replaced since.
    pub async fn look<R: Runtime>(&self, app: &AppHandle<R>) {
        let left = lock(&self.left).take();
        let pressed = left.is_some_and(|left| left.pressed);
        if pressed {
            let state = app.state::<AppState>();
            // Pressed on Wi-Fi, it never goes on over mobile data by itself: it waits.
            #[cfg(target_os = "android")]
            let metered = state.settings().metered || phone::metered();
            #[cfg(not(target_os = "android"))]
            let metered = state.settings().metered;
            if metered {
                self.leave(true);
                return;
            }
        }
        self.check_then(app, false, pressed).await;
    }

    /// Downloads the offered update and checks its signature.
    pub async fn download<R: Runtime>(&self, app: &AppHandle<R>) {
        self.download_with(app, false).await;
    }

    /// `background`: the automatic download, which goes quieter while the
    /// game runs; one the user asked for goes at full speed.
    async fn download_with<R: Runtime>(&self, app: &AppHandle<R>, background: bool) {
        let state = app.state::<AppState>();
        let Some((mut update, origin)) = lock(&self.offered).clone() else {
            return;
        };
        on_current_way(&mut update);
        let Some(_busy) = self.start() else {
            return;
        };
        if origin.channel != state.settings().update_channel.path() {
            drop(_busy);
            self.drop_ready(&state, "it came from another channel");
            return;
        }
        Self::set(&state, |v| {
            v.phase = Phase::Downloading;
            v.downloaded = 0;
            v.total = None;
            v.error = None;
        });
        let mut shown = Instant::now();
        let progress_state = app.state::<AppState>();
        let quiet = background.then(crate::download::quiet::shared);
        let _running = quiet.map(|quiet| quiet.enter());
        let mut on_chunk = |chunk: usize, received: u64, total: Option<u64>| {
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
        };
        let mut tried_again = false;
        let mut from_start = false;
        let mut empty = 0;
        let result = loop {
            let place = state
                .data_root()
                .ok_or_else(|| std::io::Error::other("no data folder"))
                .and_then(|root| package::place(root.path(), &update.version));
            let path = match place {
                Ok(path) => path,
                Err(e) => break Err(e.into()),
            };
            let had = package::held(&path);
            let error = match bring(&state, &update, &path, &mut on_chunk).await {
                Ok(bytes) => break Ok(bytes),
                Err(Stopped::Room(space)) => {
                    Self::no_room(&state, space);
                    return;
                }
                Err(Stopped::Error(error)) => error,
            };
            if !matches!(error, tauri_plugin_updater::Error::Network(_)) {
                // Not the signed file. A piece of an earlier try may be why: once more,
                // from the start.
                let _ = std::fs::remove_file(&path);
                if had > 0 && !from_start {
                    from_start = true;
                    continue;
                }
                break Err(error);
            }
            // A package that did not come may have met a way that is down or
            // throttled: the ways are measured, and once the package is asked again
            // when another way is chosen. Its signature is checked either way.
            if !tried_again && crate::routes::rerouted(&update.download_url).is_some() {
                tried_again = true;
                crate::routes::probe::measure_now(crate::routes::probe::MEASURE_WAIT).await;
                let before = update.download_url.clone();
                on_current_way(&mut update);
                if update.download_url != before {
                    state
                        .console()
                        .info("Update: the package is asked again on another way");
                    continue;
                }
            }
            empty = if package::held(&path) > had {
                0
            } else {
                empty + 1
            };
            // Offline it goes on when the internet returns.
            if empty >= TRIES || state.offline() {
                break Err(error);
            }
            state
                .console()
                .info(format!("Update: {error}; the download goes on in a moment"));
            tokio::time::sleep(crate::tunnel::endpoint::again_in(empty)).await;
        };
        match result {
            Ok(bytes) => {
                self.went_through();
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
                let size = bytes.len() as u64;
                // A phone keeps the checked APK in a file for Android's installer, not
                // 100 MB in memory.
                #[cfg(target_os = "android")]
                let ram_bytes: Option<Vec<u8>> = {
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
                    None
                };
                // Desktop stages the verified payload on disk so it neither pins
                // 60–100 MB in RAM while idling in the tray nor vanishes on reboot.
                #[cfg(not(target_os = "android"))]
                let ram_bytes: Option<Vec<u8>> = match state
                    .data_root()
                    .ok_or_else(|| std::io::Error::other("no data folder"))
                    .and_then(|root| staged::keep(root.path(), &update.version, &bytes))
                {
                    Ok(_) => None,
                    Err(e) => {
                        state.console().warn(format!(
                            "Update: staging on disk failed, keeping in memory: {e}"
                        ));
                        Some(bytes)
                    }
                };
                crate::stats::event(&state, crate::stats::Area::Update, "downloaded");
                let version = update.version.clone();
                *lock(&self.ready) = Some(ReadyUpdate {
                    update,
                    origin,
                    bytes: ram_bytes,
                    size,
                });
                // Said only once the update is kept and ready: a close between the
                // download's end and this point installs nothing, and the line before
                // the package was on disk let the update test (and a quick player)
                // close into that gap.
                state.console().info(format!(
                    "Update: version {version} downloaded and checked; it installs when the launcher closes"
                ));
                Self::show_ready(&state, size);
            }
            Err(e) => {
                let message = failure(&state, "downloading", &e);
                if message == UpdateError::Network {
                    self.leave(!background);
                    look_at_the_network(app);
                }
                Self::set(&state, |v| {
                    v.phase = Phase::Failed;
                    v.error = Some(message);
                });
            }
        }
    }

    /// Reads the ready package bytes (from RAM fallback or disk staging).
    #[cfg(not(target_os = "android"))]
    fn take_ready_bytes(
        state: &AppState,
        ready: ReadyUpdate,
    ) -> Result<(Update, Vec<u8>, bool), String> {
        let bytes = match ready.bytes {
            Some(bytes) => bytes,
            None => {
                let root = state
                    .data_root()
                    .ok_or_else(|| "no data folder".to_owned())?;
                staged::read(root.path(), &ready.update.version).map_err(|e| e.to_string())?
            }
        };
        Ok((ready.update, bytes, ready.origin.from_revoked))
    }

    /// Something runs that an install must not interrupt: a game, an install,
    /// or a world server, whose files must not change under it (W11).
    fn busy_now(state: &AppState) -> bool {
        state.current_run().is_some() || state.activity().is_busy()
    }

    /// When the launcher closes: installs a ready update unless a game or an
    /// install runs. On Windows the installer takes over silently (`/S /UPDATE`).
    pub fn install_on_close(&self, state: &AppState) {
        // A phone installs only when the player presses «Install» and confirms.
        #[cfg(target_os = "android")]
        {
            let _ = state;
        }
        #[cfg(not(target_os = "android"))]
        {
            if Self::busy_now(state) {
                state.console().info(
                    "Update: a game, an install or a world is running; the staged update will be installed at a later close",
                );
                return;
            }
            // Windows ends the installer with the session, wherever it is in its work; the
            // checked package stays on disk for the next close.
            #[cfg(windows)]
            if close_button::session_ending() {
                state.console().info(
                    "Update: Windows is shutting down; the staged update will be installed at a later close",
                );
                return;
            }
            if !installed_here() {
                state.console().info(
                    "Update: this copy runs outside its installed folder; it updates with Restart now",
                );
                return;
            }
            if self.waits_for_room(state) {
                return;
            }
            let Some(ready) = self.take_ready(state) else {
                return;
            };
            let (update, bytes, from_revoked) = match Self::take_ready_bytes(state, ready) {
                Ok(taken) => taken,
                Err(e) => {
                    Self::package_lost(state, "on close", &e);
                    return;
                }
            };
            state
                .console()
                .info(format!("Update: installing version {}", update.version));
            Self::watch(state, &update.version, from_revoked);
            // On Windows the splash runs it, so a launcher opened meanwhile waits for it
            // and what stopped it is known; the updater's own way is for a build without.
            if update.verify(&bytes).is_ok()
                && Self::hand_to_splash(state, &bytes, &update.version, staged::After::Closed)
            {
                return;
            }
            if let Err(e) = update.restart_after_install(false).install(&bytes) {
                state
                    .console()
                    .warn(format!("Update: installing failed: {e}"));
                not_installing(state);
                count_failed_install(state, install_error_word(&e));
            }
        }
    }

    /// Windows: gives the package to the updating splash, which waits for this launcher to
    /// end; `false` when it cannot take it, and always elsewhere.
    #[cfg(not(target_os = "android"))]
    fn hand_to_splash(state: &AppState, bytes: &[u8], version: &str, after: staged::After) -> bool {
        let settings = state.settings();
        let dark = match settings.theme {
            crate::storage::models::Theme::Dark => Some(true),
            crate::storage::models::Theme::Light => Some(false),
            crate::storage::models::Theme::System => None,
        };
        staged::hand_to_updating_splash(bytes, version, settings.language.as_str(), dark, after)
    }

    /// Called when the player closes the main window into the tray/Dock while a
    /// verified update is ready and nothing active (game, install, world, voice call)
    /// would be interrupted. Installs silently and restarts quietly back into the tray.
    pub fn install_for_tray_restart<R: Runtime>(&self, app: &AppHandle<R>) -> bool {
        #[cfg(target_os = "android")]
        {
            let _ = app;
            false
        }
        #[cfg(not(target_os = "android"))]
        {
            let state = app.state::<AppState>();
            if Self::busy_now(&state)
                || voice_in_call(app)
                || !installed_here()
                || self.waits_for_room(&state)
            {
                return false;
            }
            let Some(ready) = self.take_ready(&state) else {
                return false;
            };
            let (update, bytes, from_revoked) = match Self::take_ready_bytes(&state, ready) {
                Ok(taken) => taken,
                Err(e) => {
                    Self::package_lost(&state, "for tray restart", &e);
                    return false;
                }
            };
            state.console().info(format!(
                "Update: installing version {} silently while closing to tray",
                update.version
            ));
            Self::watch(&state, &update.version, from_revoked);
            // On Windows: the splash opens it in the tray again, the old one when the
            // package fails.
            if update.verify(&bytes).is_ok()
                && Self::hand_to_splash(&state, &bytes, &update.version, staged::After::Tray)
            {
                std::process::exit(0);
            }
            if let Some(root) = state.data_root() {
                staged::mark_start_in_tray(root.path(), &update.version);
            }
            match update.restart_after_install(true).install(&bytes) {
                // Windows without the splash exits inside `install`, and NSIS
                // `/S /UPDATE /R` relaunches into the tray by the one-shot `start-in-tray`
                // marker.
                Ok(()) => {
                    app.restart();
                }
                Err(e) => {
                    if let Some(root) = state.data_root() {
                        staged::drop_start_in_tray(root.path());
                    }
                    let message = failure(&state, "installing", &e);
                    let download = Self::view(&state).download_url;
                    Self::set(&state, |v| {
                        v.phase = Phase::Failed;
                        v.error = Some(message);
                        v.download_url = download;
                    });
                    false
                }
            }
        }
    }

    /// "Restart now": installs the ready update and starts the new version.
    pub fn restart_now<R: Runtime>(&self, app: &AppHandle<R>) -> LauncherResult<()> {
        let state = app.state::<AppState>();
        if Self::busy_now(&state) || voice_in_call(app) {
            return Err(LauncherError::new(
                ErrorCode::AppBusy,
                "Close the game and the world you’re hosting, wait for installs to finish, then restart the launcher to update.",
            ));
        }
        #[cfg(target_os = "android")]
        {
            self.install_on_phone(app)
        }
        #[cfg(not(target_os = "android"))]
        {
            // The view says it in place of "Restart now".
            if self.waits_for_room(&state) {
                return Ok(());
            }
            let Some(ready) = self.take_ready(&state) else {
                return Err(LauncherError::invalid_input(
                    "No update has been downloaded.",
                ));
            };
            let (update, bytes, from_revoked) =
                Self::take_ready_bytes(&state, ready).map_err(|e| {
                    Self::package_lost(&state, "to restart", &e);
                    LauncherError::new(
                        ErrorCode::Internal,
                        "Couldn’t install the update. Download it from the link instead.",
                    )
                })?;
            state.console().info(format!(
                "Update: installing version {} and restarting",
                update.version
            ));
            Self::watch(&state, &update.version, from_revoked);
            // The splash says the update is going in: only once the package is known
            // to be good, or it would hang over a refused one (find-bugs P12).
            if let Err(e) = update.verify(&bytes) {
                if let Some(root) = state.data_root() {
                    staged::forget(root.path());
                }
                let message = failure(&state, "installing", &e);
                let download = Self::view(&state).download_url;
                Self::set(&state, |v| {
                    v.phase = Phase::Failed;
                    v.error = Some(message);
                    v.download_url = download;
                });
                return Err(LauncherError::new(
                    ErrorCode::Internal,
                    "Couldn’t install the update. Download it from the link instead.",
                ));
            }
            // On Windows the updating splash takes the package and runs it itself,
            // silently (`/S /UPDATE /R`), under its Workbench card: one installer
            // process until the updated launcher opens.
            if Self::hand_to_splash(&state, &bytes, &update.version, staged::After::Open) {
                // As the updater does after starting its installer: the splash waits
                // for this process to end before the package replaces its files.
                std::process::exit(0);
            }
            // A moved copy has no other way: the updater's own installer would update
            // the installed folder, not this one.
            if !installed_here() {
                not_installing(&state);
                count_failed_install(&state, "start");
                let download = Self::view(&state).download_url;
                Self::set(&state, |v| {
                    v.phase = Phase::Failed;
                    v.error = Some(UpdateError::Install);
                    v.download_url = download;
                });
                return Err(LauncherError::new(
                    ErrorCode::Internal,
                    "Couldn’t install the update. Download it from the link instead.",
                ));
            }
            // Marked before: on Windows the updater's installer ends this process inside
            // `install` and starts the new version with this start's arguments, a
            // `--background` of a start with the system too.
            if let Some(root) = state.data_root() {
                staged::mark_start_shown(root.path());
            }
            match update.install(&bytes) {
                // Windows does not get here: its installer restarts the launcher.
                Ok(()) => app.restart(),
                Err(e) => {
                    if let Some(root) = state.data_root() {
                        staged::take_start_shown(root.path());
                    }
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
    }

    /// «Install» on a phone: hands the checked APK to Android's installer, which asks the
    /// player (and, the first time, for leave to install apps). The update stays ready
    /// until the new version is in: Android ends this process for it.
    /// The first press only asks whether the launcher may install apps; once the player
    /// has been shown how, the next press opens Android's page for it.
    #[cfg_attr(not(target_os = "android"), allow(dead_code))]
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
        // The sheet says it in place of "Install".
        if self.waits_for_room(&state) {
            return Ok(());
        }
        let version = lock(&self.ready)
            .as_ref()
            .map(|r| r.update.version.clone())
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
                    Self::follow_android(&state);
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
                    count_failed_install(&state, "start");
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

    /// Android's installer answers on its own after the player's word: a refusal (no
    /// room, blocked, another signature) is shown in place of the sheet's button, with the
    /// download link. A successful install ends this process, so the watch ends with it;
    /// otherwise it ends after REFUSAL_WATCH.
    #[cfg(target_os = "android")]
    fn follow_android(state: &AppState) {
        let until = std::time::Instant::now() + REFUSAL_WATCH;
        while std::time::Instant::now() < until {
            std::thread::sleep(REFUSAL_LOOK);
            let Some(word) = phone::refused() else {
                continue;
            };
            let error = match word.as_str() {
                "storage" => UpdateError::Storage,
                "blocked" => UpdateError::Blocked,
                "conflict" => UpdateError::Conflict,
                _ => UpdateError::Install,
            };
            state.console().warn(format!(
                "Update: Android's installer refused the update ({error:?})"
            ));
            count_failed_install(
                state,
                match error {
                    UpdateError::Storage => "disk",
                    UpdateError::Blocked => "blocked",
                    UpdateError::Conflict => "conflict",
                    _ => "other",
                },
            );
            Self::set(state, |v| {
                v.phase = Phase::Failed;
                v.error = Some(error);
            });
            return;
        }
    }

    /// The new version's starts are counted until one goes well.
    #[cfg(not(target_os = "android"))]
    fn watch(state: &AppState, to: &str, from_revoked: bool) {
        crate::journal::updating_to(to);
        if let Some(root) = state.data_root()
            && let Err(e) = rollback::before_install(
                &root.path().join(WHATS_NEW_DIR),
                state.app_version(),
                to,
                from_revoked,
            )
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
            // The note is the last word that the failed version must not come back
            // until the settings keep it.
            if let Some(back) = &view.rolled_back {
                let kept = state.settings().skipped_version.as_deref()
                    == Some(back.failed.as_str())
                    || state
                        .edit_settings(|s| s.skipped_version = Some(back.failed.clone()))
                        .is_ok();
                if kept {
                    rollback::forget(&dir);
                }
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
        // The APK or staged desktop package of this version is in now; one of a newer
        // version waits for the check.
        if let Some(root) = state.data_root() {
            #[cfg(target_os = "android")]
            phone::tidy(root.path(), &version);
            #[cfg(not(target_os = "android"))]
            staged::tidy(root.path(), &version);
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
            // The note stays until the player closes it: the return counts once, on the
            // start that first finds it, not again on every start after.
            let first_seen =
                state.settings().skipped_version.as_deref() != Some(back.failed.as_str());
            if let Err(e) = state.edit_settings(|s| {
                s.skipped_version = Some(failed);
                s.last_version = Some(version.clone());
            }) {
                state.console().warn(format!(
                    "Update: the settings could not keep the version that did not start; its note keeps it: {e}"
                ));
            }
            Self::set(state, |v| v.rolled_back = rolled_back.clone());
            if first_seen {
                crate::stats::event(state, crate::stats::Area::Update, "rolled_back");
            }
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

/// Why [`bring`] came back without the package.
enum Stopped {
    /// The disks have no room for it.
    Room(UpdateSpace),
    Error(tauri_plugin_updater::Error),
}

impl<E: Into<tauri_plugin_updater::Error>> From<E> for Stopped {
    fn from(error: E) -> Self {
        Self::Error(error.into())
    }
}

/// One try at the package of `update`, from what `path` holds: its bytes, once they are
/// the signed ones.
async fn bring(
    state: &AppState,
    update: &Update,
    path: &Path,
    on_chunk: impl FnMut(usize, u64, Option<u64>),
) -> Result<Vec<u8>, Stopped> {
    let network = tauri_plugin_updater::Error::Network;
    let client = reqwest::Client::builder()
        .user_agent(format!("Launcher/{}", state.app_version()))
        // Not even over a redirect; only a test build's own server speaks plain HTTP.
        .https_only(base().starts_with("https:"))
        .no_gzip()
        .connect_timeout(STALL)
        .read_timeout(STALL)
        .build()
        .map_err(|_| network("no HTTPS client".to_owned()))?;
    let root = state.data_root();
    let short = |package, coming| space::short(root.as_ref()?.path(), package, coming);
    package::fetch(&client, update.download_url.clone(), path, short, on_chunk)
        .await
        .map_err(|broken| match broken {
            package::Broken::Way(said) => Stopped::Error(network(said)),
            package::Broken::Disk(e) => e.into(),
            package::Broken::Room(space) => Stopped::Room(space),
        })?;
    let (update, file) = (update.clone(), path.to_path_buf());
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let bytes = std::fs::read(file)?;
        update.verify(&bytes)?;
        Ok::<_, tauri_plugin_updater::Error>(bytes)
    })
    .await
    .map_err(std::io::Error::other)??;
    let _ = std::fs::remove_file(path);
    Ok(bytes)
}

/// The size of a kept package that still matches the signature of `update`. Read and
/// checked off the shared worker threads: it is up to a hundred megabytes.
async fn checked_size(
    update: &Update,
    read: impl FnOnce() -> std::io::Result<Vec<u8>> + Send + 'static,
) -> Option<u64> {
    let update = update.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let bytes = read().ok()?;
        (!bytes.is_empty() && update.verify(&bytes).is_ok()).then_some(bytes.len() as u64)
    })
    .await
    .ok()
    .flatten()
}

/// Asks whether the internet is there at once, so its return is noticed.
fn look_at_the_network<R: Runtime>(app: &AppHandle<R>) {
    if let Some(monitor) = app.try_state::<Arc<crate::connectivity::Monitor>>() {
        monitor.check_soon();
    }
}

/// Waits in the package's reading callback, which cannot await: the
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

    #[test]
    fn a_refused_start_never_frees_the_check_that_runs() {
        let updates = Updates::default();
        let running = updates.start().expect("free at first");
        assert!(updates.start().is_none());
        assert!(updates.start().is_none(), "still held after a refusal");
        drop(running);
        assert!(updates.start().is_some());
    }

    /// "Check for updates" pressed offline must not turn a download the player pressed for
    /// into a mere check.
    #[test]
    fn a_check_cut_short_keeps_the_download_pressed_for() {
        let updates = Updates::default();
        let pressed = || lock(&updates.left).map(|left| left.pressed);
        updates.leave(false);
        assert_eq!(pressed(), Some(false));
        updates.leave(true);
        updates.leave(false);
        assert_eq!(pressed(), Some(true));
        updates.went_through();
        updates.leave(false);
        assert_eq!(pressed(), Some(false));
    }

    #[test]
    fn a_new_attempt_at_a_version_copies_the_records_afresh() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let backed = || std::fs::read(backup_dir(root, "0.2.0").join("settings.json")).unwrap();
        std::fs::write(root.join("settings.json"), b"then").unwrap();
        back_up(root, "0.2.0").unwrap();
        std::fs::write(root.join("settings.json"), b"now").unwrap();
        back_up(root, "0.2.0").unwrap();
        assert_eq!(backed(), b"then", "a copy of this attempt stays");
        back_up_afresh(root, "0.2.0").unwrap();
        assert_eq!(
            backed(),
            b"now",
            "a later attempt never restores the earlier one"
        );
    }

    #[test]
    fn only_the_same_folder_is_the_installed_one() {
        let dir = tempfile::tempdir().unwrap();
        let here = dir.path().join("Launcher");
        let other = dir.path().join("Copy");
        std::fs::create_dir_all(&here).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        assert!(same_folder(&here, &here.join(".")));
        assert!(!same_folder(&here, &other));
        assert!(!same_folder(&here, &dir.path().join("gone")));
    }

    #[test]
    fn the_note_about_going_back_keeps_the_failed_version_away() {
        let dir = tempfile::tempdir().unwrap();
        let root = crate::storage::paths::DataRoot::new(dir.path().to_path_buf()).unwrap();
        let state = AppState::initialize(
            Ok(root),
            "0.2.0",
            crate::validation::MemoryPolicy::from_physical_bytes(16 * 1024 * 1024 * 1024),
            Box::new(crate::state::NoopSink),
        );
        assert_eq!(skipped_version(&state, &state.settings()), None);
        rollback::record_going_back(&dir.path().join(WHATS_NEW_DIR), "0.3.0", "0.2.0").unwrap();
        // The settings could not keep it: the note still does.
        assert_eq!(
            skipped_version(&state, &state.settings()).as_deref(),
            Some("0.3.0")
        );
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
        const U: crate::app_menu::PackageTools = crate::app_menu::PackageTools::Unknown;
        assert!(externally_managed(false, true, true, None, false, U));
        assert!(externally_managed(
            false,
            true,
            true,
            Some(BundleType::Deb),
            false,
            U
        ));
        // AUR / manual Linux binary without a Tauri bundle or AppImage.
        assert!(externally_managed(false, false, true, None, false, U));
        // AppImage, .deb, .rpm, and non-Linux installs keep update checks on.
        assert!(!externally_managed(false, false, true, None, true, U));
        assert!(!externally_managed(
            false,
            false,
            true,
            Some(BundleType::AppImage),
            true,
            U
        ));
        assert!(!externally_managed(
            false,
            false,
            true,
            Some(BundleType::Deb),
            false,
            U
        ));
        assert!(!externally_managed(
            false,
            false,
            true,
            Some(BundleType::Rpm),
            false,
            U
        ));
        assert!(!externally_managed(
            false,
            false,
            false,
            Some(BundleType::Nsis),
            false,
            U
        ));
        assert!(!externally_managed(false, false, false, None, false, U));
        // A phone's store brings its updates.
        assert!(externally_managed(true, false, false, None, false, U));
    }

    #[test]
    fn install_kind_distinguishes_packages() {
        use crate::app_menu::PackageTools;
        use tauri::utils::config::BundleType;
        const U: PackageTools = PackageTools::Unknown;
        assert_eq!(
            detect_install_kind(true, false, false, None, false, U),
            InstallKind::Store
        );
        assert_eq!(
            detect_install_kind(false, true, true, None, false, U),
            InstallKind::Flatpak
        );
        assert_eq!(
            detect_install_kind(false, true, true, Some(BundleType::Deb), false, U),
            InstallKind::Flatpak
        );
        assert_eq!(
            detect_install_kind(false, false, true, Some(BundleType::Deb), false, U),
            InstallKind::Deb
        );
        assert_eq!(
            detect_install_kind(false, false, true, Some(BundleType::Rpm), false, U),
            InstallKind::Rpm
        );
        // openSUSE updates the .rpm with zypper; the AUR's copy of the .deb's program
        // with pacman.
        assert_eq!(
            detect_install_kind(
                false,
                false,
                true,
                Some(BundleType::Rpm),
                false,
                PackageTools::Zypper
            ),
            InstallKind::Zypper
        );
        assert_eq!(
            detect_install_kind(
                false,
                false,
                true,
                Some(BundleType::Deb),
                false,
                PackageTools::Pacman
            ),
            InstallKind::External
        );
        assert_eq!(
            detect_install_kind(false, false, true, None, false, U),
            InstallKind::External
        );
        assert_eq!(
            detect_install_kind(false, false, true, None, true, U),
            InstallKind::SelfUpdate
        );
        assert_eq!(
            detect_install_kind(false, false, true, Some(BundleType::AppImage), true, U),
            InstallKind::SelfUpdate
        );
        assert_eq!(
            detect_install_kind(false, false, false, Some(BundleType::Nsis), false, U),
            InstallKind::SelfUpdate
        );
        assert_eq!(
            detect_install_kind(false, false, false, Some(BundleType::App), false, U),
            InstallKind::SelfUpdate
        );
    }
}
