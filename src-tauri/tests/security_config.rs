//! Guards the trust boundaries against
//! accidental loosening of the checked-in Tauri configuration.

use serde_json::Value;

const TAURI_CONF: &str = include_str!("../tauri.conf.json");
const DEFAULT_CAPABILITY: &str = include_str!("../capabilities/default.json");
const CONSOLE_CAPABILITY: &str = include_str!("../capabilities/console.json");
const PLAYER_CAPABILITY: &str = include_str!("../capabilities/player.json");
const PACKAGE_JSON: &str = include_str!("../../package.json");

fn json(source: &str) -> Value {
    serde_json::from_str(source).expect("valid JSON")
}

fn directives(csp: &str) -> Vec<(String, Vec<String>)> {
    csp.split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|d| {
            let mut parts = d.split_whitespace().map(str::to_owned);
            let name = parts.next().expect("directive name");
            (name, parts.collect())
        })
        .collect()
}

fn source_list<'a>(csp: &'a [(String, Vec<String>)], name: &str) -> &'a [String] {
    &csp.iter()
        .find(|(n, _)| n == name)
        .unwrap_or_else(|| panic!("CSP lacks {name}"))
        .1
}

#[test]
fn production_csp_allows_only_packaged_assets_and_ipc() {
    let conf = json(TAURI_CONF);
    let csp = conf["app"]["security"]["csp"]
        .as_str()
        .expect("production CSP must be set");
    let csp = directives(csp);

    for name in [
        "default-src",
        "script-src",
        "style-src",
        "connect-src",
        "object-src",
        "base-uri",
    ] {
        source_list(&csp, name);
    }
    assert_eq!(source_list(&csp, "script-src"), ["'self'"]);
    assert_eq!(source_list(&csp, "object-src"), ["'none'"]);
    assert_eq!(source_list(&csp, "base-uri"), ["'none'"]);
    // Screenshots and the feed's pictures come only from the protocols that
    // Rust serves; pictures of the mods catalog only from its
    // file host.
    assert_eq!(
        source_list(&csp, "img-src"),
        [
            "'self'",
            "data:",
            "gallery:",
            "http://gallery.localhost",
            "feed:",
            "http://feed.localhost",
            "https://files-mods.lapi.sh"
        ]
    );

    for (name, sources) in &csp {
        for source in sources {
            assert!(
                !matches!(
                    source.as_str(),
                    "'unsafe-eval'" | "'unsafe-inline'" | "*" | "http:" | "https:" | "data:"
                ) || (name == "img-src" && source == "data:"),
                "{name} must not allow {source}"
            );
            if source.starts_with("http://") || source.starts_with("https://") {
                // Windows serves Tauri IPC and the app's own protocols from these
                // origins; nothing remote is allowed.
                assert!(
                    source == "http://ipc.localhost"
                        || (name == "img-src"
                            && (source == "http://gallery.localhost"
                                || source == "http://feed.localhost"
                                || source == "https://files-mods.lapi.sh")),
                    "{name} allows remote {source}"
                );
            }
        }
    }
}

#[test]
fn development_csp_is_separate_and_local_only() {
    let conf = json(TAURI_CONF);
    let dev = conf["app"]["security"]["devCsp"]
        .as_str()
        .expect("dev CSP must be explicit");
    assert_ne!(Some(dev), conf["app"]["security"]["csp"].as_str());
    for (name, sources) in directives(dev) {
        for source in sources {
            assert_ne!(source, "'unsafe-eval'", "{name}");
            if source.contains("://") {
                assert!(
                    source == "http://ipc.localhost"
                        || source == "ws://localhost:1420"
                        || source == "http://gallery.localhost"
                        || source == "http://feed.localhost"
                        || (name == "img-src" && source == "https://files-mods.lapi.sh"),
                    "{name} allows non-local {source}"
                );
            }
        }
    }
}

#[test]
fn frontend_is_packaged_locally() {
    let conf = json(TAURI_CONF);
    assert_eq!(conf["build"]["frontendDist"], "../dist");
    assert_eq!(conf["build"]["devUrl"], "http://localhost:1420");
    let windows = conf["app"]["windows"].as_array().expect("windows");
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0]["label"], "main");
    // Files dropped on the window go to the native handler: the core keeps
    // their paths and tells the page only where and how many.
    assert!(windows[0].get("dragDropEnabled").is_none());
    let lib = include_str!("../src/lib.rs");
    assert!(
        lib.contains("tauri::WindowEvent::DragDrop(drop) => dropped::on_drag_drop(window, drop)")
    );
    let dropped = include_str!("../src/dropped.rs");
    let signal = &dropped[dropped.find("pub struct Signal").expect("signal")..];
    let signal = &signal[..signal.find('}').expect("end")];
    assert!(
        !signal.contains("PathBuf") && !signal.contains("String"),
        "the signal carries no path"
    );
    assert!(
        windows[0].get("url").is_none(),
        "window must load packaged UI"
    );
    // The core opens it once the settings give its first look (lifecycle::look),
    // through the queue like every window.
    assert_eq!(windows[0]["create"], false);
    let setup = &lib[lib.find("fn setup(").expect("setup")..];
    assert!(setup[..setup.find("\n}").expect("end")].contains(".show_main_window(app.handle())"));
}

#[test]
fn main_window_capability_grants_only_app_commands() {
    let capability = json(DEFAULT_CAPABILITY);
    assert_eq!(capability["windows"], serde_json::json!(["main"]));
    assert!(
        capability.get("remote").is_none(),
        "no remote origin may receive capabilities"
    );
    let permissions: Vec<&str> = capability["permissions"]
        .as_array()
        .expect("permissions")
        .iter()
        .map(|p| p.as_str().expect("plain permission identifier"))
        .collect();
    assert_eq!(
        permissions,
        [
            "core:event:allow-listen",
            "core:event:allow-unlisten",
            "allow-get-app-info",
            "allow-game-licenses",
            "allow-site-link-take",
            "allow-game-shot-take",
            "allow-get-app-snapshot",
            "allow-create-instance",
            "allow-update-instance-settings",
            "allow-make-instances-shared",
            "allow-set-instance-notes",
            "allow-set-instance-icon",
            "allow-set-instance-shelf",
            "allow-set-instance-labels",
            "allow-set-group-collapsed",
            "allow-world-targets",
            "allow-world-advancements",
            "allow-world-advancements-move",
            "allow-world-quests",
            "allow-worlds-room-quests",
            "allow-worlds-room-quests-kept",
            "allow-worlds-share-quests",
            "allow-world-copy",
            "allow-instance-saves",
            "allow-save-details",
            "allow-save-duplicate",
            "allow-save-rename",
            "allow-save-set-icon",
            "allow-save-export",
            "allow-save-import-zip",
            "allow-save-delete",
            "allow-save-undelete",
            "allow-save-datapacks",
            "allow-save-set-datapack",
            "allow-save-set-rules",
            "allow-instance-icon-extras",
            "allow-rename-instance",
            "allow-set-app-settings",
            "allow-show-main-window",
            "allow-open-console",
            "allow-get-data-location",
            "allow-move-data-location",
            "allow-pick-data-folder",
            "allow-check-java",
            "allow-set-instance-java",
            "allow-use-launcher-java",
            "allow-phone-javas",
            "allow-phone-java-choice",
            "allow-remove-phone-java",
            "allow-advanced-launch",
            "allow-set-advanced-launch",
            "allow-confirm-advanced-launch",
            "allow-smooth-on",
            "allow-rtx-check",
            "allow-rtx-set-up",
            "allow-rtx-reports",
            "allow-rtx-switch",
            "allow-smooth-off",
            "allow-smooth-need",
            "allow-driver-offer",
            "allow-open-driver-page",
            "allow-gamepad-on",
            "allow-gamepad-off",
            "allow-touch-layout",
            "allow-game-servers",
            "allow-game-server-status",
            "allow-edit-game-servers",
            "allow-instance-servers",
            "allow-edit-instance-servers",
            "allow-key-conflicts",
            "allow-key-set",
            "allow-key-fine",
            "allow-key-conflicts-shown",
            "allow-set-touch-layout",
            "allow-open-touch-help",
            "allow-set-instance-loader",
            "allow-pick-java-file",
            "allow-list-backups",
            "allow-create-backup",
            "allow-restore-backup",
            "allow-delete-backup",
            "allow-inspect-instance",
            "allow-instance-duplicate-preview",
            "allow-instance-duplicate",
            "allow-transfer-give-start",
            "allow-transfer-give-answer",
            "allow-transfer-give-stop",
            "allow-transfer-take-open",
            "allow-transfer-take",
            "allow-transfer-take-stop",
            "allow-transfer-back-answer",
            "allow-transfer-phones",
            "allow-transfer-forget",
            "allow-transfer-home-state",
            "allow-transfer-stop-waiting",
            "allow-transfer-update-open",
            "allow-transfer-update",
            "allow-transfer-back-worlds",
            "allow-transfer-give-back",
            "allow-delete-instance",
            "allow-reset-preview",
            "allow-reset-launcher",
            "allow-recommend-memory",
            "allow-list-screenshots",
            "allow-delete-screenshot",
            "allow-copy-screenshot",
            "allow-open-screenshot",
            "allow-request-quit",
            "allow-begin-login",
            "allow-begin-phone-login",
            "allow-cancel-login",
            "allow-sign-out",
            "allow-verify-account",
            "allow-add-notoken-profile",
            "allow-remove-notoken-profile",
            "allow-set-default-profile",
            "allow-set-instance-profile",
            "allow-open-external",
            "allow-open-crash-help",
            "allow-open-error-help",
            "allow-help-error-codes",
            "allow-site-languages",
            "allow-game-languages",
            "allow-list-supported-versions",
            "allow-preview-install-plan",
            "allow-list-loader-game-versions",
            "allow-list-loader-versions",
            "allow-install-instance",
            "allow-repair-instance",
            "allow-cancel-operation",
            "allow-answer-download",
            "allow-check-network",
            "allow-get-traffic",
            "allow-reset-traffic",
            "allow-launch-game",
            "allow-phone-game-cover",
            "allow-stop-game",
            "allow-open-instance-folder",
            "allow-export-diagnostics",
            "allow-report-frontend-error",
            "allow-window-alive",
            "allow-note-shown-error",
            "allow-list-launcher-failures",
            "allow-dismiss-launcher-failure",
            "allow-preview-crash-report",
            "allow-send-crash-report",
            "allow-preview-log-share",
            "allow-create-log-share",
            "allow-list-log-shares",
            "allow-delete-log-share",
            "allow-open-log-share",
            "allow-send-explanation-feedback",
            "allow-crash-solution",
            "allow-crash-ask",
            "allow-stats-sent",
            "allow-stats-tab",
            "allow-stats-crash-changes",
            "allow-stats-pad-mode",
            "allow-stats-pad-part",
            "allow-instance-shortcut",
            "allow-steam-state",
            "allow-leave-preview",
            "allow-leave-computer",
            "allow-leave-quit",
            "allow-steam-add",
            "allow-steam-remove",
            "allow-steam-fix",
            "allow-steam-offer",
            "allow-stats-links",
            "allow-set-instance-guard",
            "allow-check-for-update",
            "allow-download-update",
            "allow-restart-to-update",
            "allow-dismiss-whats-new",
            "allow-faster-downloads",
            "allow-open-update-page",
            "allow-interface-ready",
            "allow-app-place",
            "allow-move-to-applications",
            "allow-app-menu",
            "allow-add-to-app-menu",
            "allow-decline-app-menu",
            "allow-launcher-account-open",
            "allow-launcher-account-phone-begin",
            "allow-launcher-account-phone-cancel",
            "allow-launcher-account-computer-look",
            "allow-launcher-account-computer-decide",
            "allow-phone-link-code",
            "allow-phone-take-link",
            "allow-launcher-account-sign-out",
            "allow-launcher-account-set-nick",
            "allow-launcher-account-resend-confirmation",
            "allow-launcher-account-recheck",
            "allow-account-safety",
            "allow-account-safety-adult-email",
            "allow-account-safety-remove-adult",
            "allow-account-safety-new-code",
            "allow-account-safety-save-code",
            "allow-account-safety-forget-device",
            "allow-account-safety-stop-recovery",
            "allow-friends-state",
            "allow-sync-state",
            "allow-sync-turn-on",
            "allow-sync-turn-off",
            "allow-sync-now",
            "allow-sync-set-parts",
            "allow-sync-forget-device",
            "allow-sync-erase",
            "allow-sync-cloud-connect",
            "allow-sync-cloud-reopen",
            "allow-sync-cloud-cancel",
            "allow-sync-cloud-disconnect",
            "allow-mc-friends-state",
            "allow-mc-friends-open",
            "allow-mc-friends-choose",
            "allow-mc-friends-act",
            "allow-mc-friends-set-prefs",
            "allow-mc-friends-play-together",
            "allow-mc-skin-state",
            "allow-mc-skin-wear",
            "allow-mc-skin-restore",
            "allow-mc-skin-cape",
            "allow-mc-skin-seen",
            "allow-nick-view",
            "allow-nick-check",
            "allow-nick-suggest",
            "allow-nick-create",
            "allow-nick-change",
            "allow-nick-recheck",
            "allow-friends-request",
            "allow-friends-act",
            "allow-friends-open-direct",
            "allow-friends-send-pack",
            "allow-friends-create-group",
            "allow-friends-change-room",
            "allow-friends-messages",
            "allow-friends-send",
            "allow-friends-read",
            "allow-friends-report",
            "allow-voice-devices",
            "allow-voice-state",
            "allow-voice-calls",
            "allow-voice-join",
            "allow-voice-leave",
            "allow-voice-set",
            "allow-voice-hold",
            "allow-voice-peer-volume",
            "allow-voice-test",
            "allow-shot-send",
            "allow-shot-fetch",
            "allow-shot-picture",
            "allow-shot-save",
            "allow-shot-copy",
            "allow-shot-report",
            "allow-friends-set-visible",
            "allow-friends-decline-all",
            "allow-friends-report-request",
            "allow-launcher-account-export",
            "allow-mods-search",
            "allow-mods-categories",
            "allow-mods-similar",
            "allow-mods-review",
            "allow-mods-collections",
            "allow-mods-versions-page",
            "allow-mods-project",
            "allow-mods-versions",
            "allow-mods-version",
            "allow-mods-fetch-version",
            "allow-mods-imports",
            "allow-mods-import",
            "allow-mods-import-state",
            "allow-mods-choose",
            "allow-mods-plan",
            "allow-mods-check",
            "allow-mods-folder-check",
            "allow-mods-install",
            "allow-mods-world-plan",
            "allow-mods-install-world",
            "allow-mods-import-pick",
            "allow-mods-import-dropped",
            "allow-mods-import-places",
            "allow-mods-import-place",
            "allow-mods-import-phone",
            "allow-dropped-files",
            "allow-mods-import-create",
            "allow-mods-import-apply",
            "allow-mods-import-check",
            "allow-mods-import-report",
            "allow-mods-import-close",
            "allow-mods-pack",
            "allow-mods-create-pack-instance",
            "allow-mods-moods",
            "allow-mods-mood-plan",
            "allow-mods-create-mood-instance",
            "allow-mods-apply-mood",
            "allow-mods-mood-news",
            "allow-mods-mood-add",
            "allow-mods-mood-decline",
            "allow-mods-mood-update",
            "allow-mods-apply-pack",
            "allow-mods-update-pack",
            "allow-mods-export-pack",
            "allow-mods-publish-check",
            "allow-mods-share-check",
            "allow-mods-share",
            "allow-mods-shared",
            "allow-mods-pack-newest",
            "allow-mods-pack-items",
            "allow-mods-pin",
            "allow-mods-pack-code",
            "allow-mods-pack-due",
            "allow-mods-pack-changes",
            "allow-mods-pack-answer",
            "allow-mods-share-changes",
            "allow-mods-share-members",
            "allow-mods-share-member-remove",
            "allow-mods-shares",
            "allow-mods-unshare",
            "allow-mods-favs",
            "allow-mods-favs-change",
            "allow-mods-fav-cards",
            "allow-mods-fav-plan",
            "allow-mods-fav-install",
            "allow-mods-fav-undo",
            "allow-mods-fav-share",
            "allow-mods-fav-unshare",
            "allow-mods-fav-shared",
            "allow-mods-fav-waits",
            "allow-mods-fav-waits-hide",
            "allow-mods-fav-collection",
            "allow-mods-fav-pairs",
            "allow-mods-create-fav-instance",
            "allow-mods-publish-icon",
            "allow-mods-publish",
            "allow-mods-pack-hidden",
            "allow-mods-report",
            "allow-mods-cancel",
            "allow-mods-content",
            "allow-mods-find-installed",
            "allow-mods-fix",
            "allow-mods-harmful",
            "allow-mods-identify",
            "allow-mods-needed-by",
            "allow-mods-links",
            "allow-mods-updates",
            "allow-mods-set-enabled",
            "allow-bisect-status",
            "allow-bisect-offer",
            "allow-bisect-start",
            "allow-bisect-resume",
            "allow-bisect-put-back",
            "allow-bisect-stop",
            "allow-bisect-answer",
            "allow-bisect-dismiss",
            "allow-mods-remove",
            "allow-mods-open-link",
            "allow-skins-mine",
            "allow-skins-texture",
            "allow-skins-heads",
            "allow-skins-by-nick",
            "allow-skins-microsoft-heads",
            "allow-skins-wardrobe",
            "allow-skins-keep",
            "allow-skins-wardrobe-change",
            "allow-skins-catalog",
            "allow-skins-catalog-mine",
            "allow-skins-catalog-report",
            "allow-skins-pick",
            "allow-skins-take",
            "allow-skins-create-random",
            "allow-skins-create-similar",
            "allow-skins-create-draw",
            "allow-skins-create-finish",
            "allow-skins-create-choices",
            "allow-skins-create-take",
            "allow-skins-create-state",
            "allow-skins-create-ask",
            "allow-skins-create-result",
            "allow-skins-upload",
            "allow-skins-remove",
            "allow-skins-report",
            "allow-skins-save-picture",
            "allow-skins-save-texture",
            "allow-feed-get",
            "allow-feed-server-ads",
            "allow-feed-server-ad-event",
            "allow-monitor-page",
            "allow-monitor-categories",
            "allow-monitor-server",
            "allow-monitor-build-instance",
            "allow-monitor-build-step",
            "allow-monitor-build-shortcut",
            "allow-monitor-build-facts",
            "allow-monitor-server-shown",
            "allow-monitor-check",
            "allow-monitor-claim",
            "allow-monitor-verify",
            "allow-monitor-submit",
            "allow-monitor-mine",
            "allow-monitor-edit",
            "allow-monitor-banner-pick",
            "allow-monitor-banner-remove",
            "allow-monitor-builds-save",
            "allow-monitor-build-picture-pick",
            "allow-monitor-build-picture-remove",
            "allow-monitor-remove",
            "allow-monitor-vote",
            "allow-reviews-logs",
            "allow-reviews-text-file",
            "allow-reviews-screenshot",
            "allow-reviews-send",
            "allow-reviews-mine",
            "allow-reviews-seen",
            "allow-reviews-delete",
            "allow-earn-view",
            "allow-earn-join",
            "allow-earn-add-video",
            "allow-earn-recheck",
            "allow-earn-link-channel",
            "allow-earn-open-video",
            "allow-earn-payout",
            "allow-earn-cancel-payout",
            "allow-earn-open-tx",
            "allow-feed-page",
            "allow-feed-note",
            "allow-feed-play",
            "allow-feed-open-link",
            "allow-feed-open-our-link",
            "allow-feed-channels",
            "allow-feed-add-channel",
            "allow-feed-remove-channel",
            "allow-feed-own-videos",
            "allow-feed-streamers",
            "allow-feed-add-streamer",
            "allow-feed-remove-streamer",
            "allow-feed-own-streams",
            "allow-feed-marks",
            "allow-feed-mod-updates",
            "allow-feed-hide-mod-updates",
            "allow-feed-world-backups",
            "allow-feed-week",
            "allow-feed-outages",
            "allow-feed-reminders",
            "allow-feed-remind",
            "allow-mods-keep-old",
            "allow-mods-restore-old",
            "allow-mods-kept-at",
            "allow-mods-restore-point",
            "allow-feed-mark",
            "allow-feed-favorites",
            "allow-feed-watched",
            "allow-worlds-state",
            "allow-worlds-connection",
            "allow-worlds-versions",
            "allow-worlds-local",
            "allow-worlds-rooms",
            "allow-worlds-room",
            "allow-worlds-activity",
            "allow-worlds-create",
            "allow-worlds-accept-eula",
            "allow-worlds-moderate",
            "allow-worlds-leave-room",
            "allow-worlds-update-room",
            "allow-worlds-delete-room",
            "allow-worlds-change-settings",
            "allow-worlds-set-commands",
            "allow-worlds-console",
            "allow-worlds-console-send",
            "allow-worlds-open-folder",
            "allow-worlds-open-deleted",
            "allow-worlds-invite",
            "allow-worlds-preview",
            "allow-worlds-redeem",
            "allow-worlds-host",
            "allow-worlds-stop-hosting",
            "allow-worlds-solo-open",
            "allow-worlds-solo-close",
            "allow-phone-wanted-screen",
            "allow-worlds-join",
            "allow-worlds-wake-join",
            "allow-worlds-wake-cancel",
            "allow-worlds-disconnect",
            "allow-worlds-cancel",
            "allow-worlds-instance",
            "allow-worlds-prepared",
            "allow-worlds-set-icon",
            "allow-notification-clicked",
            "allow-window-to-background",
            "allow-set-unsaved-settings",
            "allow-close-main-window",
            "allow-settings-defaults",
            "allow-worlds-play",
            "allow-worlds-devices",
            "allow-worlds-revoke-device",
            "allow-worlds-importable",
            "allow-worlds-map",
            "allow-worlds-mod-sources",
            "allow-worlds-watched",
            "allow-worlds-watch",
            "allow-worlds-import",
            "allow-worlds-world-mods",
            "allow-worlds-backups",
            "allow-worlds-back-up",
            "allow-worlds-restore",
            "allow-worlds-server-mod",
            "allow-worlds-update-preview",
            "allow-worlds-update",
            "allow-worlds-export",
            "allow-server-pack-preview",
            "allow-server-pack-export",
            "allow-server-pack-cancel",
            "allow-start-lifecycle-test",
            "allow-stop-lifecycle-test",
            "allow-lab-launcher-sign-in",
        ]
    );
}

/// The console window reads the journal and retitles itself, keeps
/// itself on top and stops the player's own game with the argless choice of
/// nothing else: no events, no command that names a run, a process or a path.
#[test]
fn console_window_capability_only_reads_the_journal() {
    let capability = json(CONSOLE_CAPABILITY);
    assert_eq!(capability["windows"], serde_json::json!(["console"]));
    assert!(capability.get("remote").is_none());
    assert_eq!(
        capability["permissions"],
        serde_json::json!([
            "allow-read-console",
            "allow-console-stop-game",
            // "Link": the core reads the game's lines from its own console
            // copy; the window names nothing but the preview, the file and the link.
            "allow-preview-log-share",
            "allow-create-log-share",
            "allow-delete-log-share",
            "allow-open-log-share",
            "core:window:allow-set-title",
            "core:window:allow-set-always-on-top"
        ])
    );
    // The stop command takes only the choice: the core finds the game itself.
    let commands = include_str!("../src/commands/mod.rs");
    let start = commands
        .find("pub fn console_stop_game(")
        .expect("console_stop_game");
    let signature = &commands[start..start + commands[start..].find(')').expect("end")];
    let arguments: Vec<&str> = signature
        .lines()
        .skip(1)
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    assert_eq!(
        arguments,
        [
            "launcher: State<'_, Launcher>,",
            "state: State<'_, AppState>,",
            "how: crate::launch::stop::StopHow,",
        ]
    );
    let capabilities: Vec<_> =
        std::fs::read_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities"))
            .expect("capabilities")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
    let mut sorted = capabilities.clone();
    sorted.sort();
    assert_eq!(sorted, ["console.json", "default.json", "player.json"]);
}

/// The feed's player window shows a remote page: it gets no
/// permission at all, and no remote origin is named anywhere.
#[test]
fn player_window_capability_grants_nothing() {
    let capability = json(PLAYER_CAPABILITY);
    assert_eq!(capability["windows"], serde_json::json!(["player"]));
    assert!(capability.get("remote").is_none());
    assert_eq!(capability["permissions"], serde_json::json!([]));
    for other in [DEFAULT_CAPABILITY, CONSOLE_CAPABILITY] {
        let other = json(other);
        assert!(other.get("remote").is_none());
        assert!(
            !other["windows"]
                .as_array()
                .expect("windows")
                .contains(&serde_json::json!("player"))
        );
    }
    let player = include_str!("../src/feed/player.rs");
    assert!(player.contains("pub const WINDOW: &str = \"player\";"));
}

#[test]
fn versions_are_consistent() {
    let conf = json(TAURI_CONF);
    assert!(
        conf.get("version").is_none(),
        "tauri.conf.json inherits the Cargo version"
    );
    assert_eq!(json(PACKAGE_JSON)["version"], env!("CARGO_PKG_VERSION"));
}

/// Each question macOS asks the player (microphone, local network) has its words in
/// Info.plist and in every language the app bundle carries, and every language file
/// reaches the bundle.
#[test]
fn macos_questions_have_words_in_every_language() {
    const KEYS: [&str; 2] = [
        "NSMicrophoneUsageDescription",
        "NSLocalNetworkUsageDescription",
    ];
    let plist = include_str!("../Info.plist");
    for key in KEYS {
        assert!(
            plist.contains(&format!("<key>{key}</key>")),
            "Info.plist: {key}"
        );
    }
    let files = &json(TAURI_CONF)["bundle"]["macOS"]["files"];
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let messages_dir = manifest_dir.join("../src/locales/messages");
    let mut langs: Vec<String> = std::fs::read_dir(&messages_dir)
        .expect("src/locales/messages")
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            e.file_name()
                .to_str()
                .and_then(|n| n.strip_suffix(".json"))
                .map(str::to_owned)
        })
        .collect();
    langs.sort();
    assert!(langs.len() >= 3, "expected language catalogs");
    for lang in &langs {
        let strings_path = manifest_dir.join(format!("macos/{lang}.lproj/InfoPlist.strings"));
        let strings = std::fs::read_to_string(&strings_path)
            .unwrap_or_else(|e| panic!("missing {}: {e}", strings_path.display()));
        assert!(
            plist.contains(&format!("<string>{lang}</string>")),
            "{lang} listed"
        );
        assert_eq!(
            files[format!("Resources/{lang}.lproj/InfoPlist.strings")],
            format!("macos/{lang}.lproj/InfoPlist.strings"),
            "{lang} reaches the bundle"
        );
        let lines: Vec<&str> = strings.lines().filter(|l| l.starts_with('"')).collect();
        assert_eq!(lines.len(), KEYS.len(), "{lang}: one line a question");
        for key in KEYS {
            let prefix = format!("\"{key}\" = \"");
            let line = lines
                .iter()
                .find(|l| l.starts_with(&prefix))
                .unwrap_or_else(|| panic!("{lang}: {key}"));
            // One quoted value and nothing after it: no unescaped quote cuts the words.
            let body = line
                .strip_prefix(&prefix)
                .and_then(|s| s.strip_suffix("\";"))
                .unwrap_or_else(|| panic!("{lang}: {key} bad termination"));
            assert!(!body.is_empty(), "{lang}: {key} empty");
            let mut escaped = false;
            for ch in body.chars() {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else {
                    assert_ne!(ch, '"', "{lang}: {key} unescaped quote");
                }
            }
            assert!(!escaped, "{lang}: {key} trailing backslash");
        }
    }
}

/// A code's link as text goes only to the phone lab's debug build on Android
/// (stage 4, take.mjs): a release build's window gets the QR code alone.
#[test]
fn a_codes_link_as_text_is_for_the_lab_build_only() {
    let app = include_str!("../src/transfer/app.rs");
    let gate = "#[cfg(all(debug_assertions, target_os = \"android\"))]";
    for needle in ["pub lab_link: String,", "lab_link: link.text(),"] {
        let at = app.find(needle).expect(needle);
        assert_eq!(app.matches(needle).count(), 1, "{needle} once");
        assert_eq!(
            app[..at]
                .lines()
                .rev()
                .find(|l| !l.trim().is_empty())
                .map(str::trim),
            Some(gate),
            "{needle} is not behind the lab's gate"
        );
    }
    assert_eq!(
        app.matches("lab_link").count(),
        2,
        "lab_link used elsewhere"
    );
}

/// The lifecycle test harness must not exist in release builds (P03 "test controls
/// cannot launch arbitrary processes from the release UI").
#[test]
fn harness_commands_are_registered_only_in_debug_builds() {
    let lib = include_str!("../src/lib.rs");
    let start = lib.find("tauri::generate_handler![").expect("handler list");
    let list = &lib[start..start + lib[start..].find("\n    ]").expect("end of handler list")];
    let lines: Vec<&str> = list.lines().map(str::trim).collect();
    // The lab's sign-in (a refresh token handed) is debug only too.
    let harness: Vec<usize> = (0..lines.len())
        .filter(|&i| {
            lines[i].contains("lifecycle_test") || lines[i].contains("lab_launcher_sign_in")
        })
        .collect();
    assert_eq!(
        harness.len(),
        3,
        "the harness commands and the lab's sign-in are listed"
    );
    for i in harness {
        assert_eq!(
            lines[i - 1],
            "#[cfg(debug_assertions)]",
            "{} is registered in release builds",
            lines[i]
        );
    }
    let main = include_str!("../src/main.rs");
    assert!(main.contains("#[cfg(debug_assertions)]"));
    let commands = include_str!("../src/commands/mod.rs");
    let at = commands
        .find("pub async fn lab_launcher_sign_in")
        .expect("the lab's command");
    let before: Vec<&str> = commands[..at].lines().rev().take(2).collect();
    assert_eq!(
        before,
        ["#[tauri::command]", "#[cfg(debug_assertions)]"],
        "the lab's command is debug only"
    );
    let account = include_str!("../src/launcher_account.rs");
    let at = account
        .find("pub async fn lab_sign_in")
        .expect("the lab's sign-in");
    assert_eq!(
        account[..at]
            .lines()
            .rev()
            .find(|l| !l.trim().is_empty())
            .map(str::trim),
        Some("#[cfg(debug_assertions)]")
    );
}

/// `Object.prototype` is frozen in the launcher's own pages only: Tauri's
/// `freezePrototype` froze it in the player window's embedded players too, and
/// on Windows they stayed black.
#[test]
fn prototype_is_frozen_in_own_pages_only() {
    let conf = json(TAURI_CONF);
    assert_eq!(conf["app"]["security"]["freezePrototype"], false);
    let lib = include_str!("../src/lib.rs");
    assert!(lib.contains(".js_init_script_on_all_frames(FREEZE_PROTOTYPE_SCRIPT)"));
    let script = launcher_lib::FREEZE_PROTOTYPE_SCRIPT;
    assert!(script.contains("Object.freeze(Object.prototype)"));
    assert!(script.contains("l.protocol === 'tauri:' || l.hostname === 'tauri.localhost'"));
}

/// Every window is made through `lifecycle::queue_on_main_thread`. A synchronous
/// command, a window event or a plugin callback runs on the main thread, where
/// `run_on_main_thread` runs the task inline; a window made there waits on WebView2
/// inside its own callback, stays empty and hangs on Windows (Linux and macOS do not show it).
#[test]
fn windows_are_made_through_the_queue() {
    fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("src") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("source");
                out.push((path.display().to_string(), text));
            }
        }
    }
    let mut all = Vec::new();
    sources(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut all,
    );
    let queue = std::path::Path::new("src").join("lifecycle").join("mod.rs");
    for (name, text) in &all {
        // The queue itself, and destroying windows there, may call it.
        if !name.ends_with(&queue.display().to_string()) {
            assert!(
                !text.contains("run_on_main_thread("),
                "{name} calls run_on_main_thread; use lifecycle::queue_on_main_thread"
            );
        }
        // Who builds a window: the console (lifecycle), the account window,
        // which only launcher_account_open asks for, through the queue, and
        // the feed's player window, which queues itself.
        let player = std::path::Path::new("feed").join("player.rs");
        if text.contains("WebviewWindowBuilder::new(") {
            assert!(
                name.ends_with(&queue.display().to_string())
                    || name.ends_with("launcher_account.rs")
                    || name.ends_with(&player.display().to_string()),
                "{name} builds a window: make it through lifecycle::queue_on_main_thread \
                 and add it to this test"
            );
        }
    }
    let player = include_str!("../src/feed/player.rs");
    let show = &player[player
        .find("pub fn show_player_window")
        .expect("player window")..];
    let show = &show[..show.find("\n}").expect("end")];
    let queued = show.find("queue_on_main_thread(").expect("queued");
    assert!(
        queued < show.find("WebviewWindowBuilder::new(").expect("builder"),
        "the player window is built inside the queued task"
    );
    assert_eq!(
        player.matches("WebviewWindowBuilder::new(").count(),
        1,
        "the player window is built in show_player_window alone"
    );
    let lifecycle = include_str!("../src/lifecycle/mod.rs");
    let console = &lifecycle[lifecycle.find("fn show_console_window").expect("console")..];
    assert!(console[..console.find("\n    }").expect("end")].contains("queue_on_main_thread("));
    let commands = include_str!("../src/commands/mod.rs");
    let open = &commands[commands.find("fn launcher_account_open").expect("command")..];
    assert!(open[..open.find("\n}").expect("end")].contains("queue_on_main_thread("));
    assert_eq!(
        commands.matches(".open(&handle").count(),
        1,
        "the account window opens from launcher_account_open alone"
    );
}

/// Our CI runners keep their disks between jobs, so a deploy key must never be
/// written to one: it lives only in the ssh-agent the lapi-ssh step
/// starts for its job and ends after it.
#[cfg(dev_tree)]
#[test]
fn only_our_apis_client_takes_gzip() {
    // reqwest unpacks gzip for every client it builds unless told not to. Only
    // `launcher_account::our_client` and the public client's documents
    // (`net::documents_builder`) take it: what it reads goes through
    // `body_within`, which bounds the unpacked bytes. A download, a mirror or
    // another site's client unpacking would change sizes and ranges and let a
    // small answer grow without a bound.
    fn sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("src") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).expect("source");
                out.push((path.display().to_string(), text));
            }
        }
    }
    let mut all = Vec::new();
    sources(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut all,
    );
    let ours = std::path::Path::new("src").join("launcher_account.rs");
    let net = std::path::Path::new("src").join("net.rs");
    let mut builders = 0;
    let mut documents_builders = 0;
    for (name, text) in &all {
        for (at, _) in text.match_indices("Client::builder()") {
            builders += 1;
            let rest = &text[at..];
            let chain = &rest[..rest.find(".build()").unwrap_or(rest.len())];
            // The public client's documents (version lists and indexes), whose
            // unpacked bytes `read_bounded` bounds.
            let documents = name.ends_with(&net.display().to_string())
                && text[..at]
                    .rfind("fn ")
                    .is_some_and(|f| text[f..].starts_with("fn documents_builder("));
            if documents {
                documents_builders += 1;
                assert!(chain.contains(".gzip(true)"), "{name}: documents take gzip");
            } else if name.ends_with(&ours.display().to_string()) {
                assert!(
                    chain.contains(".gzip(true)"),
                    "{name}: our_client takes gzip"
                );
            } else {
                assert!(
                    chain.contains(".no_gzip()"),
                    "{name}: a reqwest client other than our_client must say .no_gzip()"
                );
            }
        }
    }
    assert!(builders >= 10, "found {builders} clients");
    assert_eq!(documents_builders, 1, "one documents client");
}

#[test]
fn deploy_keys_never_reach_a_runner_disk() {
    fn files(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                files(&path, out);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((path.display().to_string().replace('\\', "/"), text));
            }
        }
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut all = Vec::new();
    files(&root.join(".github"), &mut all);
    files(&root.join("scripts").join("runner"), &mut all);
    let step = "/.github/actions/lapi-ssh/";
    for (name, text) in &all {
        for line in text.lines() {
            // A key secret goes only to the lapi-ssh step's input.
            if line.contains("SSH_KEY }}") {
                assert!(
                    line.trim_start().starts_with("ssh-key: ${{ secrets."),
                    "{name}: a key secret used outside the lapi-ssh step: {}",
                    line.trim()
                );
            }
        }
        // Only the step itself and the runner hooks that clean up after it name the
        // files of its older version; nothing else writes keys or ssh settings.
        if !name.contains(step) && !name.contains("/scripts/runner/") {
            for word in ["id_deploy", "~/.ssh", "$HOME/.ssh", "ssh-add"] {
                assert!(!text.contains(word), "{name} uses {word}");
            }
        }
    }
    let read = |file: &str| {
        all.iter()
            .find(|(name, _)| name.ends_with(&format!("{step}{file}")))
            .map(|(_, text)| text.as_str())
            .expect(file)
    };
    let action = read("action.yml");
    assert!(action.contains("post: post.cjs") && action.contains("post-if: always()"));
    let main = read("main.cjs");
    // The key is used once: piped to ssh-add on its standard input.
    assert_eq!(main.matches("${key}").count(), 1);
    assert!(main.contains("spawnSync('ssh-add', ['-q', '-'], {\n  input: `${key}\\n`,"));
    // A server's address from `hosts` is masked by itself: the public logs
    // mask a secret's whole lines only, and ssh's errors name the address.
    assert!(main.contains("process.stdout.write(`::add-mask::${address}\\n`)"));
    let setup = all
        .iter()
        .find(|(name, _)| name.ends_with("/scripts/runner/linux-setup.sh"))
        .map(|(_, text)| text.as_str())
        .expect("linux-setup.sh");
    assert!(setup.contains("ACTIONS_RUNNER_HOOK_JOB_COMPLETED=/usr/local/bin/ci-job-completed.sh"));
}

/// The API load test's key for its test accounts
/// ("Security", 2026-11-18): made in the step that uses it, masked, and kept in that
/// step's shell and the control's memory. No workflow or runner script writes it, or the
/// account service's key file, to GITHUB_ENV, GITHUB_OUTPUT or any file; the server
/// gets only its digest.
#[cfg(dev_tree)]
#[test]
fn the_load_key_never_reaches_a_runner_disk() {
    fn files(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                files(&path, out);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((path.display().to_string().replace('\\', "/"), text));
            }
        }
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut all = Vec::new();
    files(&root.join(".github"), &mut all);
    files(&root.join("scripts"), &mut all);
    let mut load = None;
    for (name, text) in &all {
        // The account service's key file is the server's alone.
        assert!(
            !text.contains("oauth.key"),
            "{name} names the load key file"
        );
        // The run's shell variables are the API load workflow's; the variable
        // the control reads is checked everywhere.
        let ours = name.ends_with("/.github/workflows/api-load.yml");
        for line in text.lines() {
            let t = line.trim();
            // Nothing that writes to the runner's files or the job's
            // environment touches the key.
            let writes = t.contains('>')
                || t.contains("GITHUB_ENV")
                || t.contains("GITHUB_OUTPUT")
                || t.contains("GITHUB_STEP_SUMMARY")
                || t.contains("GITHUB_PATH")
                || t.contains("tee ")
                || t.contains("export ");
            let key = t.contains("API_LOAD_KEY")
                || (ours && (t.contains("$key") || t.contains("${key") || t.contains("$digest")));
            assert!(!(writes && key), "{name}: the load key near a write: {t}");
            // Never a step's or job's environment: only the shell that made it.
            assert!(
                !t.starts_with("API_LOAD_KEY:"),
                "{name}: the load key in an env block"
            );
        }
        if ours {
            load = Some(text.as_str());
        }
    }
    let load = load.expect("api-load.yml");
    // Made once, masked at once, handed only to the control.
    assert_eq!(load.matches("key=$(head -c 32 /dev/urandom").count(), 1);
    assert_eq!(load.matches("echo \"::add-mask::$key\"").count(), 1);
    assert_eq!(load.matches("API_LOAD_KEY=").count(), 1);
    assert!(load.contains("API_LOAD_KEY=\"$key\" dist/api-load control"));
    // Every use of it after it is made: the mask, the digest, the checks,
    // the control and its accounts option, and nothing else.
    let uses = load
        .lines()
        .filter(|l| l.contains("$key") || l.contains("${key") || l.contains("${#key"))
        .count();
    assert_eq!(
        uses, 5,
        "a new use of the load key needs the security review"
    );
}

/// What keeps the workflows safe to run on our own runners (GitHub audit, 2026-11-13):
/// every outside action pinned by its commit, no trigger that runs a stranger's code with
/// our token, a permissions block in every workflow, no event text or dispatch input
/// pasted into a shell, and no GitHub token left in `.git/config` for later steps,
/// except in the jobs that push.
#[cfg(dev_tree)]
#[test]
fn workflows_keep_their_guards() {
    fn files(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                files(&path, out);
            } else if path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
                let text = std::fs::read_to_string(&path).expect("workflow");
                out.push((path.display().to_string().replace('\\', "/"), text));
            }
        }
    }
    fn indent(line: &str) -> usize {
        line.len() - line.trim_start().len()
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut all = Vec::new();
    files(&root.join(".github"), &mut all);
    let mut workflows = 0;
    let mut checkouts = 0;
    for (name, text) in &all {
        let lines: Vec<&str> = text.lines().collect();
        for line in &lines {
            let line = line.trim_start().trim_start_matches("- ");
            if let Some(used) = line.strip_prefix("uses: ") {
                let used = used.split('#').next().unwrap_or_default().trim();
                if used.starts_with("./") || used.starts_with("docker://") {
                    continue;
                }
                let pin = used
                    .rsplit_once('@')
                    .map(|(_, pin)| pin)
                    .unwrap_or_default();
                assert!(
                    pin.len() == 40 && pin.bytes().all(|b| b.is_ascii_hexdigit()),
                    "{name}: {used} is not pinned to a commit"
                );
            }
        }
        if !name.contains("/.github/workflows/") {
            continue;
        }
        workflows += 1;
        for trigger in ["pull_request_target", "issue_comment"] {
            assert!(!text.contains(trigger), "{name} is started by {trigger}");
        }
        assert!(
            lines.iter().any(|line| line.starts_with("permissions:")),
            "{name} has no top-level permissions"
        );
        // A `run:` script and its block: no event text or input is pasted in; it
        // goes through `env:` instead.
        for (at, line) in lines.iter().enumerate() {
            let key = line.trim_start().trim_start_matches("- ");
            let Some(script) = key.strip_prefix("run:") else {
                continue;
            };
            let column = indent(line) + (line.trim_start().len() - key.len());
            let mut body = vec![script];
            body.extend(
                lines[at + 1..]
                    .iter()
                    .take_while(|l| l.trim().is_empty() || indent(l) > column),
            );
            for part in body {
                for (start, _) in part.match_indices("${{") {
                    let expr = part[start + 3..].split("}}").next().unwrap_or_default();
                    for word in ["github.event.", "inputs.", "github.head_ref"] {
                        assert!(
                            !expr.contains(word),
                            "{name}:{}: ${{{{{expr}}}}} in a run script",
                            at + 1
                        );
                    }
                }
            }
        }
        // Jobs, as in every_job_has_a_time_limit: the two-space keys under `jobs:`.
        let Some((_, jobs)) = text.split_once("\njobs:\n") else {
            continue;
        };
        let jobs: Vec<&str> = jobs.lines().collect();
        let mut starts: Vec<usize> = (0..jobs.len())
            .filter(|&i| {
                let line = jobs[i];
                line.starts_with("  ") && !line.starts_with("   ") && !line.starts_with("  #")
            })
            .collect();
        starts.push(jobs.len());
        for pair in starts.windows(2) {
            let job = &jobs[pair[0]..pair[1]];
            let pushes = job.iter().any(|l| l.contains("git push"));
            for (at, line) in job.iter().enumerate() {
                if !line.contains("uses: actions/checkout@") {
                    continue;
                }
                checkouts += 1;
                let key = line.trim_start().trim_start_matches("- ");
                let column = indent(line) + (line.trim_start().len() - key.len());
                let step = job[at + 1..].iter().take_while(|l| {
                    l.trim().is_empty() || indent(l) > column || {
                        indent(l) == column && !l.trim_start().starts_with("- ")
                    }
                });
                let kept_out = step
                    .clone()
                    .any(|l| l.trim() == "persist-credentials: false");
                assert!(
                    kept_out || pushes,
                    "{name}: job {} checks out without persist-credentials: false",
                    job[0].trim()
                );
            }
        }
    }
    assert!(workflows > 40 && checkouts > 100, "the workflows");
}

/// The full test's join (stage 6) holds the server's key and is started by hand
/// (from the phones' and the game's last job): it must run main's own scripts only. It
/// runs only on main, its checkout takes no `ref`, and nothing names a finished run's
/// head (`github.event.workflow_run.head_…`), so an edit that checks out other code beside
/// the key fails here.
#[test]
fn the_full_test_join_runs_mains_code_only() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let text = std::fs::read_to_string(root.join(".github/workflows/full-test-join.yml"))
        .expect("full-test-join.yml");
    assert!(
        text.contains("SSH_KEY"),
        "the join sends with the server's key"
    );
    assert!(
        text.contains("actions/checkout@"),
        "the join checks out main"
    );
    assert!(
        text.contains("    if: github.ref == 'refs/heads/main'\n"),
        "the join runs on main only"
    );
    for line in text.lines() {
        let line = line.trim();
        assert!(
            !line.starts_with("ref:") && !line.starts_with("repository:"),
            "full-test-join.yml: the checkout takes main's code only: {line}"
        );
        assert!(
            !line.contains("github.event.workflow_run.head_"),
            "full-test-join.yml: nothing from the finished run's head: {line}"
        );
    }
}

#[cfg(dev_tree)]
/// The `fulltest` feature opens the main window's WebView2 debugging port, or the test's
/// bridge on macOS and Linux (src/lifecycle/fulltest.rs): only the Full test
/// workflow builds with it, on its Windows, Mac and Linux machines, and nothing it builds
/// goes into a package or a release.
#[test]
fn only_the_full_test_builds_with_the_fulltest_feature() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut uses = 0;
    for entry in std::fs::read_dir(root.join(".github/workflows")).expect("workflows") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("workflow");
        for line in text
            .lines()
            .filter(|line| line.contains("--features fulltest"))
        {
            let ours = path.ends_with("full-test.yml")
                && line.contains("npx tauri build --ci --no-bundle --features fulltest");
            assert!(
                ours,
                "{}: the fulltest feature outside the full test's build:\n{line}",
                path.display()
            );
            uses += 1;
        }
        if !path.ends_with("full-test.yml") {
            assert!(
                !text.contains("-F fulltest") && !text.contains("features=fulltest"),
                "{}: the fulltest feature outside the full test",
                path.display()
            );
        }
    }
    assert_eq!(
        uses, 3,
        "the Full test workflow builds the launcher with fulltest once on each of Windows, \
         macOS and Linux"
    );
    let full =
        std::fs::read_to_string(root.join(".github/workflows/full-test.yml")).expect("full test");
    let jobs_text = full.split("\njobs:\n").nth(1).expect("the jobs");
    // A job begins at a name with two spaces of indent; each one that builds with fulltest
    // sends nothing out: no release, no artifact, no key, nothing to the server.
    let mut jobs: Vec<String> = Vec::new();
    for line in jobs_text.lines() {
        let head = line.strip_prefix("  ").filter(|rest| {
            rest.ends_with(':')
                && rest[..rest.len() - 1]
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        });
        match head {
            Some(name) => jobs.push(format!("{name}\n")),
            None => {
                if let Some(job) = jobs.last_mut() {
                    job.push_str(line);
                    job.push('\n');
                }
            }
        }
    }
    let mut builders = 0;
    for job in &jobs {
        if !job.contains("--features fulltest") {
            continue;
        }
        builders += 1;
        for word in [
            "main-build.mjs",
            "releases",
            "upload-artifact",
            "run-files",
            "ssh",
            "secrets.",
        ] {
            assert!(
                !job.contains(word),
                "the full test's job {}, which builds with fulltest, sends nothing out ({word})",
                job.split(':').next().unwrap_or_default()
            );
        }
    }
    assert_eq!(builders, 3, "three jobs build with fulltest");
    // And what ships is checked itself: each launcher the Package workflow builds (Linux,
    // Windows, macOS) is refused if it holds the debugging switch.
    let package = std::fs::read_to_string(root.join(".github/workflows/package.yml"))
        .expect("package")
        + &std::fs::read_to_string(root.join(".github/actions/windows-package/action.yml"))
            .expect("the Windows package's steps");
    assert_eq!(
        package
            .matches("run: .github/no-test-build.sh \"$CARGO_TARGET_DIR/")
            .count(),
        3,
        "the Package workflow checks its three launchers for the full test's code"
    );
    let manifest = std::fs::read_to_string(root.join("src-tauri/Cargo.toml")).expect("manifest");
    assert!(
        !manifest.contains("default = [") || !manifest.contains("\"fulltest\""),
        "fulltest is never a default feature"
    );
}

#[cfg(dev_tree)]
/// The `live-test` feature lets the game test's own LabyMod jars past LabyMod's guard
/// only the Game test workflow builds with it, and only its harness, so no
/// launcher a player gets has it.
#[test]
fn only_the_game_test_harness_is_built_with_the_live_test_feature() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut uses = 0;
    for entry in std::fs::read_dir(root.join(".github/workflows")).expect("workflows") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("workflow");
        assert!(
            !text.contains("all-features"),
            "{}: all features would build with live-test",
            path.display()
        );
        // Every spelling (`--features=live-test`, `-F live-test`, a list, a tauri build)
        // names it: each line that does is the harness's build in the Game test workflow,
        // or Rust core's job of the same name.
        for line in text.lines().filter(|line| line.contains("live-test")) {
            let job = line == "  live-test:"
                || line.trim_start().starts_with("needs: [") && !line.contains("cargo");
            let harness = path.ends_with("gametest.yml")
                && line.contains("cargo test --locked --features live-test --test live_gametest");
            assert!(
                job || harness,
                "{}: the live-test feature outside the game test's harness:\n{line}",
                path.display()
            );
            uses += usize::from(harness);
        }
    }
    assert!(
        uses >= 2,
        "the Game test workflow builds its harness with live-test"
    );
    let manifest = std::fs::read_to_string(root.join("src-tauri/Cargo.toml")).expect("manifest");
    assert!(
        !manifest.contains("default = [") || !manifest.contains("\"live-test\""),
        "live-test is never a default feature"
    );
}

#[cfg(dev_tree)]
/// Our runners keep their work folder between jobs. A sparse checkout there makes
/// actions/checkout fetch without blobs and leaves the folder a partial clone, so later
/// jobs in it miss old files once the credentials are gone (the repository's language
/// check read a diff it could not fetch). A sparse checkout goes into a folder of its own.
#[test]
fn sparse_checkouts_keep_out_of_the_work_folder() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut checkouts = 0;
    for entry in std::fs::read_dir(root.join(".github/workflows")).expect("workflows") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("workflow");
        for step in text.split("\n      - ").skip(1) {
            let step: String = step
                .lines()
                .take_while(|line| !line.starts_with("    ") || line.starts_with("        "))
                .collect::<Vec<_>>()
                .join("\n");
            if !step.starts_with("uses: actions/checkout@") {
                continue;
            }
            checkouts += 1;
            if step.contains("sparse-checkout:") {
                assert!(
                    step.lines()
                        .any(|line| line.trim_start().starts_with("path: ")),
                    "{}: a sparse checkout into the work folder:\n{step}",
                    path.display()
                );
            }
        }
    }
    assert!(checkouts > 20, "checkouts seen: {checkouts}");
}

/// Every job that runs on a runner says how long it may take: a hung job otherwise holds
/// its runner for GitHub's six hours.
#[test]
fn every_job_has_a_time_limit() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut jobs_seen = 0;
    for entry in std::fs::read_dir(root.join(".github/workflows")).expect("workflows") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("workflow");
        let Some((_, jobs)) = text.split_once("\njobs:\n") else {
            continue;
        };
        let mut starts: Vec<usize> = jobs
            .match_indices('\n')
            .map(|(at, _)| at + 1)
            .filter(|&at| {
                let line = &jobs[at..];
                line.starts_with("  ") && !line.starts_with("   ") && !line.starts_with("  #")
            })
            .collect();
        starts.insert(0, 0);
        starts.push(jobs.len());
        for pair in starts.windows(2) {
            let job = &jobs[pair[0]..pair[1]];
            if !job.lines().any(|line| line.starts_with("    runs-on:")) {
                continue;
            }
            jobs_seen += 1;
            let name = job
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("?");
            let limit = job
                .lines()
                .find_map(|line| line.strip_prefix("    timeout-minutes: "))
                .and_then(|minutes| minutes.trim().parse::<u32>().ok());
            assert!(
                limit.is_some_and(|minutes| minutes > 0),
                "{}: job {} has no timeout-minutes",
                path.display(),
                name.trim()
            );
        }
    }
    assert!(jobs_seen > 100, "the workflows' jobs");
}

/// A Dependabot pull request runs nothing on our runners before a security review of
/// the update: in a workflow a pull request starts, every job skips
/// it, through the guard, through an `if:` that never holds on a pull request, or by
/// needing such a job. Only "Security review of a dependency update" takes it, and it keeps the pull request red without checking out
/// any of its files. Pushes start workflows on main only, so Dependabot's own branches
/// start none.
#[cfg(dev_tree)]
#[test]
fn dependabot_runs_nothing_before_review() {
    const GUARD: &str = "github.event.pull_request.user.login != 'dependabot[bot]'";
    const ONLY_DEPENDABOT: &str = "github.event.pull_request.user.login == 'dependabot[bot]'";
    // Conditions that never hold on a pull request.
    const NOT_A_PULL_REQUEST: [&str; 6] = [
        GUARD,
        "github.event_name == 'workflow_dispatch'",
        "github.event_name == 'schedule'",
        "github.event_name == 'push'",
        "github.event_name != 'pull_request'",
        "github.ref == 'refs/heads/main'",
    ];
    // The parts of `expr` joined by `op` outside parentheses.
    fn split<'a>(expr: &'a str, op: &str) -> Vec<&'a str> {
        let (mut depth, mut from, mut parts) = (0i32, 0, Vec::new());
        let bytes = expr.as_bytes();
        let mut at = 0;
        while at < bytes.len() {
            match bytes[at] {
                b'(' => depth += 1,
                b')' => depth -= 1,
                _ if depth == 0 && expr[at..].starts_with(op) => {
                    parts.push(expr[from..at].trim());
                    at += op.len();
                    from = at;
                    continue;
                }
                _ => {}
            }
            at += 1;
        }
        parts.push(expr[from..].trim());
        parts
    }
    // `(a)` without its parentheses, when they hold all of it.
    fn bare(expr: &str) -> &str {
        let mut expr = expr.trim();
        while expr.starts_with('(') && expr.ends_with(')') {
            let inner = &expr[1..expr.len() - 1];
            let mut depth = 0i32;
            let whole = inner.bytes().all(|b| {
                depth += match b {
                    b'(' => 1,
                    b')' => -1,
                    _ => 0,
                };
                depth >= 0
            });
            if !whole {
                break;
            }
            expr = inner.trim();
        }
        expr
    }
    fn never_on_a_pull_request(expr: &str) -> bool {
        let expr = bare(expr);
        let either = split(expr, "||");
        if either.len() > 1 {
            return either.into_iter().all(never_on_a_pull_request);
        }
        let all = split(expr, "&&");
        all.iter().any(|part| {
            let part = bare(part);
            NOT_A_PULL_REQUEST.contains(&part) || (all.len() > 1 && never_on_a_pull_request(part))
        })
    }
    assert!(never_on_a_pull_request(&format!("{GUARD} && (a || b)")));
    assert!(never_on_a_pull_request(
        "(github.event_name == 'schedule' && x) || (github.event_name == 'workflow_dispatch' && (y || z))"
    ));
    assert!(!never_on_a_pull_request(&format!("{GUARD} || a")));
    assert!(!never_on_a_pull_request(
        "github.event_name != 'workflow_dispatch' || inputs.task == 'deploy'"
    ));
    assert!(!never_on_a_pull_request(
        "github.event_name == 'workflow_dispatch' || a"
    ));
    struct Job {
        name: String,
        condition: Option<String>,
        needs: Vec<String>,
        text: String,
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let (mut guarded, mut reviews) = (0, 0);
    for entry in std::fs::read_dir(root.join(".github/workflows")).expect("workflows") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("workflow");
        let name = path.display().to_string();
        let lines: Vec<&str> = text.lines().collect();
        // The `on:` block's own keys.
        let triggers: Vec<(usize, &str)> = lines
            .iter()
            .enumerate()
            .skip_while(|(_, line)| *line != &"on:")
            .skip(1)
            .take_while(|(_, line)| line.is_empty() || line.starts_with(' '))
            .filter(|(_, line)| line.starts_with("  ") && !line.starts_with("   "))
            .filter(|(_, line)| !line.trim_start().starts_with('#'))
            .map(|(at, line)| (at, line.trim()))
            .collect();
        for &(at, trigger) in &triggers {
            if trigger == "push:" {
                let only_main = lines[at + 1..]
                    .iter()
                    .take_while(|line| line.is_empty() || line.starts_with("    "))
                    .any(|line| *line == "    branches: [main]");
                assert!(only_main, "{name}: a push to any branch but main starts it");
            }
        }
        if !triggers.iter().any(|(_, t)| t.starts_with("pull_request")) {
            continue;
        }
        let Some((_, body)) = text.split_once("\njobs:\n") else {
            continue;
        };
        let body: Vec<&str> = body.lines().collect();
        let mut starts: Vec<usize> = (0..body.len())
            .filter(|&i| {
                let line = body[i];
                line.starts_with("  ") && !line.starts_with("   ") && !line.starts_with("  #")
            })
            .collect();
        starts.push(body.len());
        let mut jobs = Vec::new();
        for pair in starts.windows(2) {
            let job = &body[pair[0]..pair[1]];
            let mut condition = None;
            let mut needs = Vec::new();
            for (at, line) in job.iter().enumerate() {
                let more = || {
                    job[at + 1..]
                        .iter()
                        .take_while(|l| l.starts_with("      ") || l.trim().is_empty())
                        .map(|l| l.trim())
                        .filter(|l| !l.is_empty())
                };
                if let Some(value) = line.strip_prefix("    if:") {
                    let value = value.trim();
                    condition = Some(match value {
                        ">-" | ">" => more().collect::<Vec<_>>().join(" "),
                        _ => value.to_owned(),
                    });
                } else if let Some(value) = line.strip_prefix("    needs:") {
                    let value = value.trim().trim_start_matches('[').trim_end_matches(']');
                    needs = if value.is_empty() {
                        more()
                            .map(|l| l.trim_start_matches("- ").to_owned())
                            .collect()
                    } else {
                        value.split(',').map(|n| n.trim().to_owned()).collect()
                    };
                }
            }
            jobs.push(Job {
                name: job[0].trim().trim_end_matches(':').to_owned(),
                condition: condition.map(|c| {
                    let c = c.trim();
                    c.strip_prefix("${{")
                        .and_then(|c| c.strip_suffix("}}"))
                        .unwrap_or(c)
                        .trim()
                        .to_owned()
                }),
                needs,
                text: job.join("\n"),
            });
        }
        fn skips(jobs: &[Job], name: &str, depth: usize) -> bool {
            let Some(job) = jobs.iter().find(|j| j.name == name) else {
                return false;
            };
            let condition = job.condition.as_deref().unwrap_or_default();
            if job.condition.is_some() && never_on_a_pull_request(condition) {
                return true;
            }
            // A job that needs a skipped one is skipped too, unless its `if:` runs it
            // whatever the jobs before it did.
            let goes_on = ["always()", "cancelled()", "failure()"]
                .iter()
                .any(|f| condition.contains(f));
            depth < 16 && !goes_on && job.needs.iter().any(|n| skips(jobs, n, depth + 1))
        }
        for job in &jobs {
            if job.condition.as_deref() == Some(ONLY_DEPENDABOT) {
                assert!(
                    !job.text.contains("uses:") && job.text.contains("exit 1"),
                    "{name}: job {} takes Dependabot's pull requests",
                    job.name
                );
                reviews += 1;
                continue;
            }
            assert!(
                skips(&jobs, &job.name, 0),
                "{name}: job {} runs on Dependabot's pull requests; give it `if: {GUARD}`",
                job.name
            );
            guarded += 1;
        }
    }
    assert!(guarded > 100 && reviews == 1, "the pull request jobs");
}

/// No workflow or action keeps files as GitHub Actions artifacts: the storage quota is
/// full, and a failed upload lost a run's files.
/// Results go into the log or the job summary, hand-offs through the Actions cache,
/// packages into draft releases (scripts/main-build.mjs).
#[test]
fn no_workflow_uses_github_artifacts() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut files = Vec::new();
    for entry in std::fs::read_dir(root.join(".github/workflows")).expect("workflows") {
        files.push(entry.expect("entry").path());
    }
    for entry in std::fs::read_dir(root.join(".github/actions")).expect("actions") {
        let dir = entry.expect("entry").path();
        for name in ["action.yml", "action.yaml"] {
            if dir.join(name).is_file() {
                files.push(dir.join(name));
            }
        }
    }
    assert!(files.len() > 20, "the workflows and actions");
    for path in files {
        let text = std::fs::read_to_string(&path).expect("workflow");
        for word in ["actions/upload-artifact", "actions/download-artifact"] {
            assert!(
                !text.contains(word),
                "{} uses {word}: print results into the log or the job summary instead",
                path.display()
            );
        }
    }
}

/// The owner's Developer ID: its secrets are read by
/// one job, Package's `macos-sign`, only in a manual `developer-id` run of main, only from
/// the environment `macos-signing`, on the signing runner that takes nothing else; that
/// job builds nothing, and nothing writes an Apple secret to GITHUB_ENV or GITHUB_OUTPUT.
#[cfg(dev_tree)]
#[test]
fn macos_signing_stays_in_its_job() {
    fn files(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).expect("folder") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                files(&path, out);
            } else if let Ok(text) = std::fs::read_to_string(&path) {
                out.push((path.display().to_string().replace('\\', "/"), text));
            }
        }
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let jobs = jobs_on(root, "ci-macos-sign");
    assert_eq!(jobs.len(), 1, "one job on the signing runner");
    let (path, _, job) = &jobs[0];
    assert!(path.ends_with(".github/workflows/package.yml"));
    assert!(
        job.starts_with("  macos-sign:\n"),
        "the signing runner's job is macos-sign"
    );
    for condition in [
        "github.event_name == 'workflow_dispatch'",
        "(inputs.sign_macos == 'developer-id' && github.ref == 'refs/heads/main')",
        "runs-on: ${{ inputs.sign_macos == 'developer-id' && 'ci-macos-sign' || 'ci-macos' }}",
        "environment: ${{ inputs.sign_macos == 'developer-id' && 'macos-signing' || '' }}",
        "run: .github/macos-sign.sh sign \"$MODE\"",
    ] {
        assert!(job.contains(condition), "macos-sign lacks {condition}");
    }
    // Nothing from npm or Cargo runs beside the key, and the keychain always goes.
    for word in ["npm ", "npx ", "cargo ", "node ", "setup-node", "rustup"] {
        assert!(!job.contains(word), "macos-sign runs {word}");
    }
    assert!(job.contains("if: always()\n        run: .github/macos-sign.sh clean"));

    let mut all = Vec::new();
    files(&root.join(".github"), &mut all);
    files(&root.join("scripts"), &mut all);
    let mut read = 0;
    for (name, text) in &all {
        for line in text.lines() {
            let t = line.trim();
            if t.contains("secrets.APPLE_") {
                read += 1;
                let secret = t.split("secrets.").nth(1).unwrap_or_default();
                let secret = secret.split(' ').next().unwrap_or_default();
                assert!(
                    name.ends_with(".github/workflows/package.yml")
                        && job.contains(t)
                        && t.ends_with(&format!(
                            "${{{{ inputs.sign_macos == 'developer-id' && secrets.{secret} || '' }}}}"
                        )),
                    "{name}: an Apple secret read outside a developer-id macos-sign: {t}"
                );
            }
            if t.contains("APPLE_") {
                for sink in ["GITHUB_ENV", "GITHUB_OUTPUT", "GITHUB_STEP_SUMMARY"] {
                    assert!(
                        !t.contains(sink),
                        "{name}: an Apple secret near {sink}: {t}"
                    );
                }
            }
            if t.contains("macos-signing") && name.ends_with(".yml") && !t.starts_with('#') {
                assert!(
                    job.contains(t),
                    "{name}: macos-signing outside macos-sign: {t}"
                );
            }
        }
    }
    assert_eq!(read, 7, "a new Apple secret needs the security review");

    // The runner takes only its own label: no job asking for self-hosted or macOS.
    let runner = all
        .iter()
        .find(|(name, _)| name.ends_with("/scripts/runner/macos-sign.sh"))
        .map(|(_, text)| text.as_str())
        .expect("macos-sign.sh");
    assert!(runner.contains("--labels \"$5\" --no-default-labels"));
    assert!(runner.contains("label=ci-macos-sign"));
    // The entitlements: the microphone and nothing else.
    let entitlements =
        std::fs::read_to_string(root.join("src-tauri/macos/entitlements.plist")).expect("plist");
    let keys: Vec<&str> = entitlements
        .lines()
        .filter_map(|l| l.trim().strip_prefix("<key>"))
        .collect();
    assert_eq!(keys, ["com.apple.security.device.audio-input</key>"]);
}

/// The update key (it signs every launcher update), the APT repository's key and
/// the Android release key are read only on a fresh GitHub-hosted machine: our runners keep their disks and run every job, a pull
/// request's among them, as one user, so a job beside a signing one could read the key
/// from its environment. Each such job is in the environment `release` (main only),
/// holds no other secret than the release's other signing keys, never reaches a
/// server, and never puts the key where another step or job reads it.
#[cfg(dev_tree)]
#[test]
fn the_update_key_signs_only_on_fresh_github_machines() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut signing = Vec::new();
    for (path, _, job) in jobs_on(root, "") {
        // The update key, the APT repository's key and the Android release key alike.
        if ![
            "TAURI_SIGNING_PRIVATE_KEY",
            "APT_SIGNING_KEY",
            "ANDROID_RELEASE_KEYSTORE",
        ]
        .iter()
        .any(|key| job.contains(&format!("secrets.{key}")))
        {
            continue;
        }
        let name = format!(
            "{} {}",
            path.file_name().unwrap().to_string_lossy(),
            job.lines().next().unwrap_or_default().trim()
        );
        assert!(
            job.contains("\n    runs-on: ubuntu-24.04\n"),
            "{name}: the update key on one of our own runners"
        );
        assert!(
            job.contains("\n    environment: release\n"),
            "{name}: the update key outside the environment release"
        );
        assert!(
            job.lines().any(|line| line.trim_start().starts_with("if:")
                && line.contains("github.ref == 'refs/heads/main'")),
            "{name}: signs on a branch other than main"
        );
        for line in job.lines() {
            let line = line.trim();
            if let Some((_, secret)) = line.split_once("secrets.") {
                let secret = secret.split([' ', '}']).next().unwrap_or_default();
                assert!(
                    [
                        "TAURI_SIGNING_PRIVATE_KEY",
                        "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
                        "APT_SIGNING_KEY",
                        // The keys check opens the Android release key of the same
                        // environment.
                        "ANDROID_RELEASE_KEYSTORE",
                        "ANDROID_RELEASE_KEYSTORE_PASSWORD",
                    ]
                    .contains(&secret),
                    "{name}: another secret beside the update key: {secret}"
                );
            }
            if line.contains("TAURI_SIGNING") {
                for sink in [
                    "GITHUB_ENV",
                    "GITHUB_OUTPUT",
                    "GITHUB_STEP_SUMMARY",
                    "cache/save",
                ] {
                    assert!(!line.contains(sink), "{name}: the update key near {sink}");
                }
            }
        }
        for word in ["lapi-ssh", "ssh ", "scp ", "npm ", "npx "] {
            assert!(
                !job.contains(word),
                "{name}: runs {word}beside the update key"
            );
        }
        signing.push(name);
    }
    signing.sort();
    // A new signing job is reviewed by the security review first.
    assert_eq!(signing.len(), 11, "{signing:#?}");
}

/// A cache entry is written once, by whichever job saves its key first, and a job on
/// one of our runners could save a hand-off's key before the real job does. So
/// Package's signing jobs check everything they restore from the cache against the
/// digest the job that saved it gave, before they sign (outside audit 2026-11-28, lead
/// 67): their files come from fresh GitHub machines (the public build) or the Mac that
/// signs them. The signed data workflows (versions, routes, ...) are not held to it:
/// their data is made on our runners, where the same foothold could change it before
/// any digest, so it is lapi-upd's checks of each kind that bound what gets signed.
#[cfg(dev_tree)]
#[test]
fn signing_jobs_check_every_hand_off_they_restore() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut restores = 0;
    for (path, _, job) in jobs_on(root, "") {
        if !path.ends_with("package.yml")
            || ![
                "TAURI_SIGNING_PRIVATE_KEY",
                "APT_SIGNING_KEY",
                "ANDROID_RELEASE_KEYSTORE",
            ]
            .iter()
            .any(|key| job.contains(&format!("secrets.{key}")))
        {
            continue;
        }
        let name = format!(
            "{} {}",
            path.file_name().unwrap().to_string_lossy(),
            job.lines().next().unwrap_or_default().trim()
        );
        assert!(
            !job.contains("actions/cache/restore@") && !job.contains("actions/download-artifact"),
            "{name}: a restore outside .github/actions/handoff-restore"
        );
        let steps: Vec<&str> = job.split("\n      - ").collect();
        for (at, step) in steps.iter().enumerate() {
            if !step.contains("uses: ./.github/actions/handoff-restore") {
                continue;
            }
            restores += 1;
            let folder = step
                .lines()
                .find_map(|line| line.trim().strip_prefix("path: "))
                .unwrap_or_else(|| panic!("{name}: a hand-off without its path"));
            let check = steps.get(at + 1).copied().unwrap_or_default();
            assert!(
                check.contains(&format!(
                    "run: .github/handoff-digest.sh check {folder} \"$DIGEST\""
                )) && check.contains("DIGEST: ${{ needs.")
                    && check.contains(".outputs.digest-"),
                "{name}: {folder} from the cache is used before its digest is checked"
            );
        }
    }
    // Package's release job: the public build's files and the signed Mac packages.
    assert_eq!(restores, 2);
}

/// A repository secret reaches every job on every branch: anyone who pushes a branch can
/// write a job that reads it. So the keys to the servers, their storage and their backups
/// live in the environment `production` and the signing keys in `release`, both with
/// deployment branches `main` only, and every job that reads one names its environment
/// (outside audit 2026-11-28, leads 65 and 66). A build that also runs on a branch takes
/// `production` on main only and reads its key in a step that runs on main only. The
/// lab's test accounts key (LAB_ACCOUNTS_KEY) stays a repository secret: the phone lab
/// runs branches, and it signs in only the lab's two accounts.
#[cfg(dev_tree)]
#[test]
fn server_and_signing_keys_are_read_only_in_main_only_environments() {
    fn reads(job: &str, secret: &str) -> bool {
        job.match_indices("secrets.").any(|(at, _)| {
            let name = &job[at + "secrets.".len()..];
            let name = &name[..name
                .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
                .unwrap_or(name.len())];
            if secret.ends_with('_') {
                name.starts_with(secret)
            } else {
                name == secret
            }
        })
    }
    const SIGNING: &[&str] = &[
        "TAURI_SIGNING_PRIVATE_KEY",
        "TAURI_SIGNING_PRIVATE_KEY_PASSWORD",
        "APT_SIGNING_KEY",
        "ANDROID_RELEASE_KEYSTORE",
        "ANDROID_RELEASE_KEYSTORE_PASSWORD",
    ];
    const SERVER: &[&str] = &[
        "SSH_KEY",
        "RELAY_SSH_KEY",
        "RELAY_TOKEN",
        "HCLOUD_TOKEN",
        "DEV_BUILDS_KEY",
        // Backups, R2 buckets and the Cloudflare token: LAPI_BACKUP_*, LAPI_MODS_*, ...
        "LAPI_",
        // What the deploys give the services: mail, captcha, sign-ins, platform keys.
        "SMTP_URL",
        "TURNSTILE_SECRET_KEY",
        "ADMIN_ACCESS_",
        "EARN_",
        "TWITCH_CLIENT_SECRET",
        "YOUTUBE_API_KEY",
        "VIRUSTOTAL_API_KEY",
        "ELEVENLABS_API_KEY",
    ];
    const ON_MAIN: &str =
        "\n    environment: ${{ github.ref == 'refs/heads/main' && 'production' || '' }}\n";
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let mut checked = 0;
    for (path, _, job) in jobs_on(root, "") {
        let name = format!(
            "{} {}",
            path.file_name().unwrap().to_string_lossy(),
            job.lines().next().unwrap_or_default().trim()
        );
        let release = job.contains("\n    environment: release\n");
        let production = job.contains("\n    environment: production\n");
        if let Some(secret) = SIGNING.iter().find(|s| reads(&job, s)) {
            assert!(
                release,
                "{name}: reads {secret} outside the environment release"
            );
            checked += 1;
        } else if let Some(secret) = SERVER.iter().find(|s| reads(&job, s)) {
            if job.contains(ON_MAIN) {
                // Each step with the key runs on main only.
                for step in job.split("\n      - ").skip(1) {
                    if SERVER.iter().any(|s| reads(step, s)) {
                        assert!(
                            step.contains("\n        if: github.ref == 'refs/heads/main'\n"),
                            "{name}: reads {secret} in a step that also runs on a branch"
                        );
                    }
                }
            } else {
                assert!(
                    production || release,
                    "{name}: reads {secret} outside the environment production"
                );
            }
            checked += 1;
        }
    }
    assert!(
        checked > 100,
        "only {checked} jobs found: the selector broke"
    );
}

/// The jobs whose `runs-on` names `label`: the workflow's path and text, and the job.
#[cfg(dev_tree)]
fn jobs_on(root: &std::path::Path, label: &str) -> Vec<(std::path::PathBuf, String, String)> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root.join(".github/workflows")).expect("workflows") {
        let path = entry.expect("entry").path();
        let text = std::fs::read_to_string(&path).expect("workflow");
        let Some((_, jobs)) = text.split_once("\njobs:\n") else {
            continue;
        };
        // A job starts at a two-space key under `jobs:`.
        let mut starts: Vec<usize> = jobs
            .match_indices('\n')
            .map(|(at, _)| at + 1)
            .filter(|&at| {
                let line = &jobs[at..];
                line.starts_with("  ") && !line.starts_with("   ") && !line.starts_with("  #")
            })
            .collect();
        starts.insert(0, 0);
        starts.push(jobs.len());
        for pair in starts.windows(2) {
            let job = &jobs[pair[0]..pair[1]];
            let Some(runs_on) = job
                .lines()
                .find(|line| line.trim_start().starts_with("runs-on:"))
            else {
                continue;
            };
            if runs_on.contains(label) {
                found.push((path.clone(), text.clone(), job.to_owned()));
            }
        }
    }
    found
}

/// The jobs whose `runs-on` names `label`, each checked to run only main's code, never a
/// pull request's: those runners are people's own machines. Returns how many there are.
#[cfg(dev_tree)]
fn only_mains_code_on(root: &std::path::Path, label: &str) -> usize {
    let jobs = jobs_on(root, label);
    for (path, _, job) in &jobs {
        assert!(
            job.lines().any(|line| {
                let line = line.trim();
                line.starts_with(
                    "if: github.ref == 'refs/heads/main' && github.event_name != 'pull_request'",
                )
            }),
            "{}: a {label} job not limited to main's code",
            path.display()
        );
    }
    jobs.len()
}

/// The mod reviews' laptop runs only main's code, and its
/// virtual machine is never given a network adapter or the repository's secrets.
#[cfg(dev_tree)]
#[test]
fn review_runner_takes_only_mains_code() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    assert!(
        only_mains_code_on(root, "gametest-review") > 0,
        "no review machine job found"
    );
    // The second review machine, the desktop: the same jobs.
    assert_eq!(
        only_mains_code_on(root, "review-desktop"),
        only_mains_code_on(root, "gametest-review"),
        "a job on one review machine and not the other"
    );
    // The desktop's second machine: the same jobs, mods of content only,
    // and a measured play has the computer alone.
    assert_eq!(
        only_mains_code_on(root, "review-desktop-2"),
        only_mains_code_on(root, "gametest-review"),
        "a job on one review machine and not the desktop's second"
    );
    // The laptop's second machine: the same jobs and rules.
    assert_eq!(
        only_mains_code_on(root, "review-laptop-2"),
        only_mains_code_on(root, "gametest-review"),
        "a job on one review machine and not the laptop's second"
    );
    // The weak laptop: the same jobs, and no machine of its own: the game
    // runs there as a user with no network and no rights over the runner.
    assert_eq!(
        only_mains_code_on(root, "review-n6000"),
        only_mains_code_on(root, "gametest-review"),
        "a job on one review machine and not the weak laptop"
    );
    // The ARM laptop: the same jobs, the
    // build of its own arm64 harness and its presence (2026-11-20), from main's code too.
    assert_eq!(
        only_mains_code_on(root, "review-arm"),
        only_mains_code_on(root, "gametest-review") + 2,
        "a job on one review machine and not the ARM laptop"
    );
    // The ARM laptop's role switch finds the review runner by its service name: the
    // runner review-laptop.ps1 registers for -Name arm is `arm-review`, and a pattern
    // that missed it left the reviews role off and the review runner on beside CI
    // (2026-11-18).
    let setup = std::fs::read_to_string(root.join("scripts/runner/review-laptop.ps1"))
        .expect("review-laptop.ps1");
    assert!(
        setup.contains("$Runner = \"$Name-review\"")
            && setup.contains("[ValidateSet('laptop', 'desktop', 'arm')][string]$Name"),
        "the review runner's name changed: change the ARM laptop's pattern with it"
    );
    // The Linux review server: its keys and its games, from main's code too.
    assert_eq!(
        only_mains_code_on(root, "review-linux"),
        2,
        "a job on the Linux review server that is not its keys or its games"
    );
    // The Linux review server's runners carry review-linux alone, without GitHub's
    // default labels (self-hosted, Linux, X64) that CI's jobs ask for, and its jobs ask
    // for review-linux alone (a pull request's Frontend checks landed there, #1835).
    let setup = std::fs::read_to_string(root.join(".github/review/linux/setup.sh"))
        .expect("linux/setup.sh");
    assert!(
        setup.contains("--labels review-linux --no-default-labels"),
        "the Linux review server's runners carry GitHub's default labels"
    );
    for (path, _, job) in jobs_on(root, "review-linux") {
        let runs_on = job
            .lines()
            .find(|line| line.trim_start().starts_with("runs-on:"))
            .unwrap_or_default();
        assert!(
            !runs_on.contains("self-hosted") || runs_on.contains("fromJSON('[\"review-linux\"]')"),
            "{}: a review-linux job asks for more than review-linux: {runs_on}",
            path.display()
        );
    }
    let linux = std::fs::read_to_string(root.join(".github/review/linux/vm-run.sh"))
        .expect("linux/vm-run.sh");
    // Its machines: no network device, no shared folder, QEMU's seccomp sandbox, and QEMU
    // as the slot's own user, never the runner.
    for needed in [
        "-nodefaults -no-user-config -no-reboot -nic none",
        "-sandbox on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny",
        "qemu=(sudo -n -u \"$user\" -- /usr/bin/qemu-system-x86_64 -accel kvm -cpu host)",
        "python3 -I \"$here/results.py\"",
        "sudo -n -u \"$user\" -- /usr/bin/kill -KILL -1",
    ] {
        assert!(linux.contains(needed), "linux/vm-run.sh lost: {needed}");
    }
    for refused in [
        "-netdev",
        "virtio-net",
        "-virtfs",
        "hostfwd",
        "vhost",
        "-chardev socket",
    ] {
        assert!(
            !linux.contains(refused),
            "linux/vm-run.sh gives the machine {refused}"
        );
    }
    let results = std::fs::read_to_string(root.join(".github/review/linux/results.py"))
        .expect("linux/results.py");
    assert!(
        results.contains("if not member.isreg() or member.size > MAX_FILE:")
            && results.contains("os.path.realpath(parent) != parent")
            && results.contains("if members > MAX_MEMBERS:")
            && results.contains("resource.setrlimit(resource.RLIMIT_AS, (MEMORY, MEMORY))"),
        "the Linux machines' results are read without their bounds"
    );
    let roles = std::fs::read_to_string(root.join("scripts/runner/arm-laptop.ps1"))
        .expect("arm-laptop.ps1");
    assert!(
        roles.contains("$ReviewService = 'actions.runner.*arm-review*'"),
        "the ARM laptop's role switch does not find the runner named arm-review"
    );
    // And, whatever the names, CI never starts beside a review runner service: every
    // runner service there is a review one, stopped and disabled before the CI role, and
    // the CI task's start refuses while one runs or may start.
    assert!(
        roles.contains("function Get-RunnerServices { @(Get-Service -Name 'actions.runner.*'")
            && roles.contains("function Stop-Reviews {\n  $services = Get-RunnerServices")
            && roles.contains("Where-Object { $_.Name -like 'review*' -and $_.State -ne 'Off' } |\n      Stop-VM -TurnOff -Force"),
        "Stop-Reviews does not take every runner service and the machine of the ARM laptop"
    );
    assert!(
        roles.contains("throw 'a review runner service is still on: the CI runner stays off. Tell Claude.'")
            && roles.contains("throw 'a virtual machine is still on: the CI runner stays off. Tell Claude.'")
            && roles.contains("    Assert-NoReviewRunner\n    Assert-NoReviewMachine\n    Assert-NoHostPlayer\n    Write-CiStart\n    Enable-ScheduledTask -TaskName $CiTask"),
        "the ARM laptop's CI role starts without refusing a review runner service or machine that is on"
    );
    // The reviews role turns the CI runner's task off before the review runner on.
    assert!(
        roles.contains("    Stop-Ci\n    # The CI runner stays off while the reviews are on (Security, 2026-11-17).\n    Disable-ScheduledTask -TaskName $CiTask | Out-Null"),
        "the ARM laptop's reviews role leaves the CI runner's task on"
    );
    assert!(
        roles.contains("'if errorlevel 1 exit /b 1',")
            && roles
                .contains("if (Get-Process -Name vmwp -ErrorAction SilentlyContinue) { exit 1 }"),
        "the ARM laptop's CI task starts beside a review runner service"
    );
    let workflow =
        std::fs::read_to_string(root.join(".github/workflows/review.yml")).expect("review.yml");
    assert!(
        !workflow.contains("secrets."),
        "a secret near the review machine"
    );
    assert!(
        !workflow.contains("pull_request:"),
        "the review machine on a pull request"
    );
    // What the laptop measured goes into the catalog from a Linux runner, which holds the
    // deploy key; the laptop only hands it over in the Actions cache.
    let catalog = std::fs::read_to_string(root.join(".github/workflows/review-catalog.yml"))
        .expect("review-catalog.yml");
    assert!(
        !catalog.contains("gametest-review") && !catalog.contains("review-desktop"),
        "a secret on a review machine"
    );
    assert!(catalog.contains("runs-on: ci-linux"));
    assert!(catalog.contains("github.ref == 'refs/heads/main'"));
    assert!(
        !catalog.contains("workflow_run:"),
        "a run of the wishes starts no workflow_run"
    );
    // Called from the review run's last job, which runs on no machine of its own.
    assert!(workflow.contains("    uses: ./.github/workflows/review-catalog.yml\n"));
    let run = std::fs::read_to_string(root.join(".github/review/vm-run.ps1")).expect("vm-run");
    assert!(run.contains("Get-VMNetworkAdapter -VMName $Vm).Count -ne 0"));
    assert!(!run.contains("Add-VMNetworkAdapter"));
    assert!(!run.contains("Connect-VMNetworkAdapter"));
    assert!(
        run.contains("Mount-VHD -Path $Data -ReadOnly"),
        "results read only"
    );
    assert!(run.contains("/XJ"), "links in the machine's disk followed");
    assert!(
        run.contains("if ($slot.Slot -eq 2 -and -not $Beside) { throw"),
        "the second machine measures"
    );
    assert!(run.contains("Enter-ReviewTurn -Slot $slot.Slot -Alone:$alone"));
    let turn = std::fs::read_to_string(root.join(".github/review/turn.ps1")).expect("turn");
    assert!(
        turn.contains("[IO.FileShare]::None"),
        "a turn others can share"
    );
    let review_yml =
        std::fs::read_to_string(root.join(".github/workflows/review.yml")).expect("review.yml");
    assert!(review_yml.contains(
        "if (@('desktop2', 'laptop2', 'arm') -contains $env:MACHINE -and ($env:RUN -ne 'mod' -or $env:COMPARE -eq 'true'))"
    ));
    let local =
        std::fs::read_to_string(root.join(".github/review/local-run.ps1")).expect("local-run");
    for needed in [
        // Checked before every run: the firewall rules, no player an administrator, the
        // ways past a user's rule closed, the folders a player may not change.
        "Get-NetFirewallRule -Name $Rule",
        "Get-NetFirewallRule -Name $SmbRule",
        "A player is an administrator",
        "@('WebClient', 'Spooler')",
        "Get-WindowsErrorReporting",
        "AllowDevelopmentWithoutDevLicense",
        "AreAccessRulesProtected",
        // Every round a brand-new user; the last one goes with its profile.
        "New-Player $player $password",
        "Remove-Player $last",
        "Assert-Agent $player",
        // Its results as untrusted data: bounded, no links followed, its folder no link.
        "-Attributes !ReparsePoint",
        "[IO.FileAttributes]::ReparsePoint",
        "/XJ",
        "$MaxOutBytes",
        // Nothing of the player's left running when its results are read, BITS off while
        // it plays.
        "Stop-PlayerUser $player",
        "Set-Service -Name BITS -StartupType Disabled",
    ] {
        assert!(local.contains(needed), "local-run.ps1 lost: {needed}");
    }
    let players =
        std::fs::read_to_string(root.join(".github/review/local/players.ps1")).expect("players");
    // Windows PowerShell 5.1's recursive Remove-Item walks into a junction the player made.
    for script in [&local, &players] {
        assert!(
            !script.contains("Remove-Item -Recurse"),
            "a recursive delete that follows links"
        );
    }
    assert!(players.contains("[IO.Directory]::Delete($item.FullName, $false)"));
    assert!(players.contains("[IO.FileAttributes]::ReparsePoint"));
    assert!(players.contains("-RunLevel Limited"));
    let review =
        std::fs::read_to_string(root.join(".github/workflows/review.yml")).expect("review");
    assert!(
        review.contains(".github/review/n6000-check.ps1 -Project"),
        "the weak laptop plays files its list does not pin"
    );
    let setup = std::fs::read_to_string(root.join("scripts/runner/review-n6000.ps1"))
        .expect("review-n6000");
    assert!(setup.contains("-Direction Outbound -Action Block -Profile Any -LocalUser"));
    assert!(setup.contains("-Protocol TCP -RemotePort 445, 139"));
    assert!(setup.contains("Disable-WindowsErrorReporting"));
    for script in [&setup, &players] {
        assert!(
            script.contains("-Name DefaultPassword -ErrorAction SilentlyContinue"),
            "the registry's password left"
        );
        assert!(
            !script.contains("Name DefaultPassword -Value"),
            "a password in the registry"
        );
    }
}

/// The Windows CI runners take pull request code before review (its crates' build scripts
/// and proc macros), so they work as their own standard user `ci-windows`, never with an
/// administrator's token or in a person's desktop (external audit, 2026-11-28).
#[cfg(dev_tree)]
#[test]
fn windows_runners_work_as_their_own_standard_user() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let read = |path: &str| std::fs::read_to_string(root.join(path)).expect(path);
    let setup = read("scripts/runner/windows.ps1");
    for script in [&setup, &read("scripts/runner/arm-laptop.ps1")] {
        assert!(
            !script.contains("-RunLevel Highest"),
            "a CI runner starts elevated"
        );
        assert!(
            !script.contains("$env:USERNAME"),
            "a CI runner works as the person who set it up"
        );
        assert!(script.contains(". (Join-Path $PSScriptRoot 'ci-user.ps1')"));
    }
    assert!(setup.contains("$CiUser = 'ci-windows'"));
    assert!(setup.contains(
        "$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Limited"
    ));
    assert!(setup.contains("$user = \"$env:COMPUTERNAME\\$CiUser\""));
    assert!(
        setup.contains("Set-Owned $Dir @{ $sid = 'FullControl' }"),
        "the runner's folder is open to other users"
    );
    // Nothing of the old folder runs as the administrator (the CI user could change it),
    // and the new one is the administrators' alone from its start to the registration.
    assert!(
        !setup.contains("config.cmd remove"),
        "the setup runs config.cmd from the CI user's folder"
    );
    let order = [
        "Stop-UserProcesses $CiUser",
        "Remove-RunnerFolder $Dir",
        "Set-Owned $Dir\n",
        "Expand-Archive -Path $zip -DestinationPath $Dir",
        "& .\\config.cmd --unattended",
        "Set-Owned $Dir @{ $sid = 'FullControl' }",
    ];
    let at: Vec<usize> = order
        .iter()
        .map(|step| {
            setup
                .find(step)
                .unwrap_or_else(|| panic!("windows.ps1 lacks {step}"))
        })
        .collect();
    assert!(
        at.windows(2).all(|pair| pair[0] < pair[1]),
        "windows.ps1 opens the runner's folder before the runner is in place"
    );
    // The other runner setups, which run their runners as their own account or as
    // services, follow the same order: no old file runs, the folder is closed first.
    for name in ["gametest.ps1", "android-lab.ps1", "review-laptop.ps1"] {
        let text = read(&format!("scripts/runner/{name}"));
        assert!(
            text.contains(". (Join-Path $PSScriptRoot 'ci-user.ps1')"),
            "{name} does not use the shared helpers"
        );
        assert!(
            !text.contains("config.cmd remove"),
            "{name} runs config.cmd from an old runner folder"
        );
        let owned = text.find("Set-Owned $").expect("no Set-Owned");
        let unpacked = text.find("Expand-Archive").expect("no Expand-Archive");
        assert!(owned < unpacked, "{name} unpacks into an open folder");
    }
    for name in [
        "windows.ps1",
        "arm-laptop.ps1",
        "gametest.ps1",
        "android-lab.ps1",
        "review-laptop.ps1",
        "start.bat",
        "stop.bat",
        "status.bat",
    ] {
        let text = read(&format!("scripts/runner/{name}"));
        assert!(
            !text.contains("Remove-Item -Recurse"),
            "{name}: a recursive delete that follows links"
        );
        assert!(!text.contains("'%~f0'"), "{name}: its own path in quotes");
    }
    let shared = read("scripts/runner/ci-user.ps1");
    assert!(
        !shared.contains("icacls"),
        "Set-Owned follows links or unprotects the folder"
    );
    assert!(
        shared.contains("if ($child.Attributes -band [IO.FileAttributes]::ReparsePoint) {"),
        "Set-Owned walks into links"
    );
    assert!(
        shared.contains(
            "throw \"$Name is an administrator: take it out of Administrators by hand.\""
        ),
        "the CI user may be an administrator"
    );
    assert!(shared.contains("[Review.Lsa]::Store('DefaultPassword', $password)"));
    assert!(
        !shared.contains("Name DefaultPassword -Value"),
        "a password in the registry"
    );
}

/// The phone lab: our phones and the machine they hang on run main's code after
/// every build and at night (the queue, stage 14), and a branch of this repository only
/// when someone with write access starts it by hand (owner, 2026-11-10): never a pull
/// request's code, never a fork's.
/// Its runners have no administrator rights, and nothing stops the adb server that
/// every phone runner of the machine shares.
#[cfg(dev_tree)]
#[test]
fn phone_runners_never_take_pull_requests() {
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let phone_jobs = jobs_on(root, "android-lab");
    assert!(!phone_jobs.is_empty(), "no phone lab job found");
    for (path, text, job) in &phone_jobs {
        // Main's code only, whatever starts the workflow.
        if job.lines().any(|line| {
            line.trim().starts_with(
                "if: github.ref == 'refs/heads/main' && github.event_name != 'pull_request'",
            )
        }) {
            continue;
        }
        // Or main's builds, main at night and hand-started runs, in a workflow nothing else
        // starts.
        let (_, on) = text.split_once("\non:\n").expect("triggers");
        let (on, _) = on.split_once("\n\n").expect("end of the triggers");
        let triggers: Vec<&str> = on
            .lines()
            .filter(|line| line.starts_with("  ") && !line.starts_with("   "))
            .map(|line| line.trim().trim_end_matches(':'))
            .collect();
        assert!(
            triggers
                .iter()
                .all(|t| matches!(*t, "workflow_run" | "workflow_dispatch" | "schedule")),
            "{}: a phone job started by {triggers:?}",
            path.display()
        );
        assert!(
            job.lines().any(|line| line.trim()
                == "if: vars.ANDROID_LAB_SLOTS != '' && (github.event_name == 'workflow_dispatch' || (github.ref == 'refs/heads/main' && github.event_name == 'schedule') || (github.ref == 'refs/heads/main' && github.event_name == 'workflow_run' && github.event.workflow_run.conclusion == 'success' && github.event.workflow_run.head_branch == 'main' && github.event.workflow_run.head_repository.full_name == github.repository && (github.event.workflow_run.event == 'push' || github.event.workflow_run.event == 'workflow_dispatch')))"),
            "{}: a phone job not limited to main's builds and hand-started runs",
            path.display()
        );
    }
    let setup =
        std::fs::read_to_string(root.join("scripts/runner/android-lab.ps1")).expect("android-lab");
    assert!(setup.contains("-TaskName 'Android lab runners'"));
    assert!(
        !setup.contains("-RunLevel Highest"),
        "phone runners as administrator"
    );
    let mut scripts = vec![setup];
    for entry in std::fs::read_dir(root.join(".github/android-lab")).expect("android-lab") {
        let path = entry.expect("entry").path();
        if matches!(
            path.extension().and_then(|e| e.to_str()),
            Some("ps1" | "mjs")
        ) {
            scripts.push(std::fs::read_to_string(&path).expect("phone lab script"));
        }
    }
    assert!(scripts.len() >= 5, "the phone lab's scripts");
    for text in &scripts {
        assert!(!text.contains("kill-server"));
        assert!(!text.contains("tcpip"), "adb over the network");
        // The adb server is shared: a test removes only its own forward.
        assert!(!text.contains("--remove-all"));
    }
}

/// A pull request builds the APK only when it changes what is the phone's own
/// (`.github/workflows/android.yml`, owner request 2026-11-07): every core file with
/// Android code is among those paths, so a change to it is built for the phone before
/// it merges.
#[cfg(dev_tree)]
#[test]
fn android_build_paths_name_every_android_file() {
    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
        for entry in std::fs::read_dir(dir).expect("src") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let workflow =
        std::fs::read_to_string(root.join(".github/workflows/android.yml")).expect("android.yml");
    let (_, rest) = workflow
        .split_once("\n  pull_request:\n")
        .expect("android.yml runs for pull requests");
    let (paths, _) = rest.split_once("\n  workflow_dispatch:").expect("paths");
    let mut files = Vec::new();
    sources(&root.join("src-tauri/src"), &mut files);
    let mut android = 0;
    for path in files {
        let text = std::fs::read_to_string(&path).expect("source");
        if !text.contains("target_os = \"android\"") {
            continue;
        }
        android += 1;
        let name = path
            .strip_prefix(root)
            .expect("inside the repository")
            .to_string_lossy()
            .replace('\\', "/");
        assert!(
            paths.contains(&format!("- '{name}'")),
            "{name} has Android code: add it to the pull request paths of android.yml"
        );
    }
    assert!(android >= 5, "the core's Android files");
    for always in [
        "'android/**'",
        "'src-tauri/gen/android/**'",
        "'src-tauri/Cargo.lock'",
    ] {
        assert!(paths.contains(always), "android.yml builds for {always}");
    }
}

/// The DMG window: its background is the picture `scripts/dmg-background.mjs`
/// makes, twice the window's size and marked 144 DPI so Finder shows it sharp on
/// Retina, and the two icons sit inside the window.
#[test]
fn dmg_background_fits_the_window() {
    const PICTURE: &[u8] = include_bytes!("../macos/dmg-background.png");
    let conf = json(TAURI_CONF);
    let dmg = &conf["bundle"]["macOS"]["dmg"];
    assert_eq!(dmg["background"], "macos/dmg-background.png");
    let size = |v: &Value| (v["width"].as_u64().unwrap(), v["height"].as_u64().unwrap());
    let (width, height) = size(&dmg["windowSize"]);

    assert_eq!(&PICTURE[..8], b"\x89PNG\r\n\x1a\n");
    let mut at = 8;
    let mut dims = None;
    let mut per_meter = None;
    while at + 8 <= PICTURE.len() {
        let len = u32::from_be_bytes(PICTURE[at..at + 4].try_into().unwrap()) as usize;
        let kind = &PICTURE[at + 4..at + 8];
        let data = &PICTURE[at + 8..at + 8 + len];
        let word = |i: usize| u32::from_be_bytes(data[i..i + 4].try_into().unwrap());
        match kind {
            b"IHDR" => dims = Some((u64::from(word(0)), u64::from(word(4)))),
            b"pHYs" if data[8] == 1 => per_meter = Some((word(0), word(4))),
            _ => {}
        }
        at += 12 + len;
    }
    assert_eq!(
        dims,
        Some((width * 2, height * 2)),
        "twice the window's size"
    );
    // 144 DPI in pixels per meter, as PNG writes it.
    assert_eq!(per_meter, Some((5669, 5669)), "marked 144 DPI");

    for key in ["appPosition", "applicationFolderPosition"] {
        let (x, y) = (
            dmg[key]["x"].as_u64().unwrap(),
            dmg[key]["y"].as_u64().unwrap(),
        );
        // Finder's 128-point icon around the point, its label under it.
        assert!(x >= 64 && x + 64 <= width, "{key} inside the window");
        assert!(y >= 64 && y + 64 + 40 <= height, "{key} inside the window");
    }
}

/// The `.deb` trusts the APT repository's key for that repository only: the
/// key in `/usr/share/keyrings`, named by `Signed-By` in a deb822 source, never in
/// `/etc/apt/trusted.gpg.d`, where apt would trust it for every repository.
#[test]
fn deb_trusts_its_key_for_its_repository_only() {
    const KEYRING: &str = "/usr/share/keyrings/launcher-archive-keyring.asc";
    const SOURCES: &str = include_str!("../linux/launcher.sources");
    const KEY: &str = include_str!("../linux/launcher-archive-keyring.asc");
    let conf = json(TAURI_CONF);
    let files = conf["bundle"]["linux"]["deb"]["files"].as_object().unwrap();
    let places: Vec<&str> = files.keys().map(String::as_str).collect();
    assert_eq!(
        places,
        ["/etc/apt/sources.list.d/launcher.sources", KEYRING]
    );
    assert!(
        places
            .iter()
            .all(|p| !p.starts_with("/etc/apt/trusted.gpg"))
    );
    assert_eq!(files[KEYRING], "linux/launcher-archive-keyring.asc");
    let fields: Vec<&str> = SOURCES
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .collect();
    assert_eq!(
        fields,
        [
            "Types: deb",
            "URIs: https://upd.lapi.sh",
            "Suites: stable",
            "Components: main",
            "Architectures: amd64",
            &format!("Signed-By: {KEYRING}"),
        ]
    );
    // Exactly what `lapi-upd apt-key` prints, which Package compares byte for byte.
    assert!(KEY.starts_with("-----BEGIN PGP PUBLIC KEY BLOCK-----\n\n"));
    assert!(KEY.ends_with("\n-----END PGP PUBLIC KEY BLOCK-----\n"));
    assert!(!KEY.contains("PRIVATE"));
}

/// The game process (stage 3c): GameActivity runs in its own
/// `:game` process and is not exported, so no other app starts the game. Only the debug
/// APK exports it, for the phone lab, and then it reads nothing from its intent.
#[test]
fn the_game_activity_is_the_apps_own() {
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    const DEBUG: &str = include_str!("../gen/android/app/src/debug/AndroidManifest.xml");
    const ACTIVITY: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GameActivity.kt");
    let start = MANIFEST
        .find("android:name=\".game.GameActivity\"")
        .expect("GameActivity in the manifest");
    let element = &MANIFEST[start..start + MANIFEST[start..].find("/>").expect("its end")];
    assert!(element.contains("android:process=\":game\""));
    assert!(element.contains("android:exported=\"false\""));
    assert!(!element.contains("intent-filter"));
    // The debug overlay touches GameActivity only.
    assert_eq!(DEBUG.matches("<activity").count(), 1);
    assert!(DEBUG.contains("android:name=\".game.GameActivity\""));
    // Exported in the debug APK, but only to adb's shell.
    assert!(DEBUG.contains("android:permission=\"android.permission.DUMP\""));
    assert!(!DEBUG.contains("intent-filter"));
    for word in ["intent", "Intent", "getExtra", "extras"] {
        assert!(
            !ACTIVITY.contains(word),
            "GameActivity reads its intent ({word})"
        );
    }
}

/// The game screen's shared state (bug audit 2026-11-27): the game (`:game`) and the tools
/// (`:tool`) prepare one folder of game files under a lock, so neither deletes the other's
/// half-made copy; the run's small files go through RunFile, one part file per write; the
/// Vulkan read runs once at a time into an answer of its own; and an EGL load that fails
/// half way leaves nothing loaded, so a second call does not take it for a loaded one.
#[test]
fn the_game_screens_shared_state_has_one_writer() {
    const FILES: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GameFiles.kt");
    const ACTIVITY: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GameActivity.kt");
    const PACE: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GamePace.kt");
    const RUN_FILE: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/RunFile.kt");
    const VULKAN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/VulkanCheck.kt");
    const VKCHECK: &str = include_str!("../../android/game/vkcheck/vkcheck.c");
    const GLFW: &str = include_str!("../../android/game/glfw/glfw.c");
    const SDL: &str = include_str!("../../android/game/sdl/sdl.c");

    let prepare = &FILES[FILES.find("fun prepare(").expect("prepare")..];
    let locked = prepare
        .find(".channel.lock()")
        .expect("prepare takes the lock");
    let cleared = prepare.find("deleteRecursively").expect("old copies go");
    assert!(
        locked < cleared,
        "the folder is cleared only under the lock"
    );

    for (name, source) in [("GameActivity", ACTIVITY), ("GamePace", PACE)] {
        assert!(
            !source.contains(".part"),
            "{name} writes a part file of its own"
        );
        assert!(
            !source.contains("renameTo"),
            "{name} moves a file of its own"
        );
        assert!(source.contains("RunFile."), "{name} writes through RunFile");
    }
    assert!(RUN_FILE.contains("@Synchronized"));
    assert!(RUN_FILE.contains("incrementAndGet()"));
    assert!(RUN_FILE.contains("newSingleThreadExecutor"));

    assert!(
        VULKAN.contains("reading\n          ?: Thread("),
        "one read of the driver at a time"
    );
    assert!(
        !VKCHECK.contains("static out o;"),
        "every read has an answer of its own"
    );
    assert!(
        !VKCHECK.contains("\n  destroy_instance(instance"),
        "vkDestroyInstance is checked"
    );

    for (name, source) in [("glfw.c", GLFW), ("sdl.c", SDL)] {
        let load = &source[source.find("static int load_egl(void)").expect("load_egl")..];
        let load = &load[..load.find("\n}\n").expect("its end")];
        assert!(
            !load.contains("return 0;"),
            "{name}: load_egl fails without clearing"
        );
        assert!(load.contains("return egl_failed()"), "{name}");
        assert!(source.contains("memset(&egl, 0, sizeof egl)"), "{name}");
    }
}

/// Files on a phone: the files plugin is the core's alone; the screen that takes
/// «Open with» and «Share to» takes only VIEW and SEND of content addresses, never a link
/// or a file path; the FileProvider stays unexported and hands out the cache only; and
/// nothing of a file is logged.
#[test]
fn phone_files_come_only_through_the_cores_own_doors() {
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    const PLUGIN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/files/FilesPlugin.kt");
    const OPEN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/files/OpenActivity.kt");
    const PATHS: &str = include_str!("../gen/android/app/src/main/res/xml/file_paths.xml");
    for capability in [
        include_str!("../capabilities/default.json"),
        include_str!("../capabilities/console.json"),
        include_str!("../capabilities/player.json"),
    ] {
        assert!(
            !capability.contains("phone-files"),
            "a capability names the files plugin"
        );
    }
    let start = MANIFEST
        .find("android:name=\".files.OpenActivity\"")
        .expect("the open screen in the manifest");
    let element = &MANIFEST[MANIFEST[..start].rfind("<activity").expect("its element")..];
    let element = &element[..element.find("</activity>").expect("its end")];
    for action in element.split("<action android:name=\"").skip(1) {
        let action = &action[..action.find('"').expect("the action's end")];
        assert!(
            action == "android.intent.action.VIEW" || action == "android.intent.action.SEND",
            "the open screen takes {action}"
        );
    }
    assert!(
        !element.contains("BROWSABLE"),
        "a web page could open files in the launcher"
    );
    for scheme in element.split("android:scheme=\"").skip(1) {
        assert!(
            scheme.starts_with("content\""),
            "the open screen takes another scheme"
        );
    }
    assert!(!element.contains("android:host"));
    assert!(OPEN.contains("uri.scheme != \"content\""));
    let provider = &MANIFEST[MANIFEST
        .find("androidx.core.content.FileProvider")
        .expect("provider")..];
    let provider = &provider[..provider.find("</provider>").expect("its end")];
    assert!(provider.contains("android:exported=\"false\""));
    assert!(PATHS.contains("<cache-path") && !PATHS.contains("<files-path"));
    assert!(!PATHS.contains("<external") && !PATHS.contains("<root-path"));
    for word in ["Log.", "println(", "printStackTrace"] {
        assert!(!PLUGIN.contains(word), "FilesPlugin logs ({word})");
        assert!(!OPEN.contains(word), "OpenActivity logs ({word})");
    }
    // The core writes into a document only by the plugin's own number for it.
    assert!(PLUGIN.contains("documents.remove(args.document)"));
}

/// Moving from another launcher on a phone copies each file with a bound, never by the
/// size the other app's provider reports, which may be missing or wrong.
#[test]
fn a_phone_move_copies_within_its_bounds() {
    const MOVE: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/files/MovePlugin.kt");
    const FILES: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/files/FilesPlugin.kt");
    assert!(
        !MOVE.contains(".copyTo("),
        "MovePlugin copies without a bound"
    );
    assert!(MOVE.contains("FilesPlugin.copyBounded(it, target, limit)"));
    assert!(MOVE.contains("val limit = minOf(known, cap, room)"));
    assert!(MOVE.contains("budget.bytes -= copyFile("));
    assert!(FILES.contains("if (total > limit) throw TooLarge()"));
}

/// The launcher account on a phone (stage 6): the account plugin is the core's alone,
/// its screen is not exported and loads only our server and Turnstile, and the secrets
/// are sealed under a Keystore key and kept where no backup takes them.
#[test]
fn the_phone_account_is_the_cores_own() {
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    const PLUGIN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/account/AccountPlugin.kt");
    const SCREEN: &str = include_str!(
        "../gen/android/app/src/main/java/to/fenek/launcher/account/AccountActivity.kt"
    );
    const RULES: &str =
        include_str!("../gen/android/app/src/main/res/xml/data_extraction_rules.xml");
    for capability in [
        include_str!("../capabilities/default.json"),
        include_str!("../capabilities/console.json"),
        include_str!("../capabilities/player.json"),
    ] {
        assert!(
            !capability.contains("account:"),
            "a capability names the account plugin"
        );
    }
    let start = MANIFEST
        .find("android:name=\".account.AccountActivity\"")
        .expect("the account screen in the manifest");
    let element = &MANIFEST[MANIFEST[..start].rfind("<activity").expect("its element")..];
    let element = &element[..element.find("/>").expect("its end")];
    assert!(element.contains("android:exported=\"false\""));
    assert!(!element.contains("intent-filter"));
    // The pages: no file or content access, no other windows, no bridge into the page.
    for setting in [
        "allowFileAccess = false",
        "allowContentAccess = false",
        "setSupportMultipleWindows(false)",
        "MIXED_CONTENT_NEVER_ALLOW",
    ] {
        assert!(SCREEN.contains(setting), "AccountActivity lacks {setting}");
    }
    assert!(!SCREEN.contains("addJavascriptInterface"));
    assert!(SCREEN.contains("\"challenges.cloudflare.com\""));
    assert!(SCREEN.contains("deleteOrigin") && SCREEN.contains("Max-Age=0"));
    // The server's cookies are __Host- ones, which a delete reaches only with Secure and
    // Path=/; one set for a domain only with that domain.
    assert!(SCREEN.contains("cookies.setCookie(site, \"$gone; Path=/$secure\")"));
    assert!(SCREEN.contains("\"$gone; Domain=$domain; Path=/$secure\""));
    assert!(SCREEN.contains("if (url.scheme == \"https\") \"; Secure\""));
    // The secrets: AES-GCM under an Android Keystore key, private preferences, written
    // before the core goes on, and never in a log.
    for word in [
        "\"AndroidKeyStore\"",
        "\"AES/GCM/NoPadding\"",
        "updateAAD",
        "Context.MODE_PRIVATE",
        ".commit()",
    ] {
        assert!(PLUGIN.contains(word), "AccountPlugin lacks {word}");
    }
    for word in ["Log.", "println", "printStackTrace"] {
        assert!(!PLUGIN.contains(word), "AccountPlugin logs ({word})");
        assert!(!SCREEN.contains(word), "AccountActivity logs ({word})");
    }
    for section in ["cloud-backup", "device-transfer"] {
        let rest = &RULES[RULES.find(&format!("<{section}>")).expect(section)..];
        let rest = &rest[..rest.find(&format!("</{section}>")).expect("its end")];
        assert!(
            rest.contains("<exclude domain=\"sharedpref\" />"),
            "{section}"
        );
    }
}

/// A phone allows plain HTTP only to the certificate authorities' revocation list hosts
/// (upstream rustls-platform-verifier's list, unchanged), never as the app's default.
#[test]
fn the_phone_allows_plain_http_only_for_revocation_lists() {
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    const CONFIG: &str =
        include_str!("../gen/android/app/src/main/res/xml/network_security_config.xml");
    const GRADLE: &str = include_str!("../gen/android/app/build.gradle.kts");
    assert!(MANIFEST.contains("android:networkSecurityConfig=\"@xml/network_security_config\""));
    assert!(!GRADLE.contains("manifestPlaceholders[\"usesCleartextTraffic\"] = \"true\""));
    assert!(CONFIG.contains("<base-config cleartextTrafficPermitted=\"false\" />"));
    assert_eq!(
        CONFIG.matches("cleartextTrafficPermitted=\"true\"").count(),
        1
    );
    assert!(!CONFIG.contains("trust-anchors") && !CONFIG.contains("debug-overrides"));
    let allowed = &CONFIG[CONFIG.find("<domain-config").expect("the domain list")..];
    let mut domains = 0;
    for line in allowed
        .lines()
        .map(str::trim)
        .filter(|l| l.starts_with("<domain "))
    {
        let host = line
            .strip_prefix("<domain includeSubdomains=\"true\">")
            .and_then(|l| l.strip_suffix("</domain>"))
            .expect("a plain domain line");
        assert!(
            host.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-'),
            "not a host name: {host}"
        );
        assert!(
            !host.ends_with("lapi.sh") && !host.ends_with("fenek.to"),
            "our own hosts never go in plain HTTP"
        );
        domains += 1;
    }
    assert!(domains > 300, "upstream's whole list");
}

/// Launcher updates on a phone (stage 8): the plugin is the core's alone, the
/// installer's answer reaches only a receiver that is not exported, and only a checked APK
/// of this app goes in.
#[test]
fn the_phone_updates_only_the_launcher_and_only_for_the_core() {
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    const PLUGIN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/update/UpdatePlugin.kt");
    const RECEIVER: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/update/UpdateReceiver.kt");
    for capability in [
        include_str!("../capabilities/default.json"),
        include_str!("../capabilities/console.json"),
        include_str!("../capabilities/player.json"),
    ] {
        assert!(
            !capability.contains("phone-update:"),
            "a capability names the phone's update plugin"
        );
    }
    // Android's installer's answer comes only from the session's own PendingIntent.
    let start = MANIFEST
        .find("android:name=\".update.UpdateReceiver\"")
        .expect("the receiver in the manifest");
    let element = &MANIFEST[MANIFEST[..start].rfind("<receiver").expect("its element")..];
    let element = &element[..element.find("/>").expect("its end")];
    assert!(element.contains("android:exported=\"false\""));
    assert!(!element.contains("intent-filter"));
    // An update of this app only, from its own updates folder, checked in Rust first.
    assert!(PLUGIN.contains("params.setAppPackageName(context.packageName)"));
    assert!(PLUGIN.contains("Intent(context, UpdateReceiver::class.java)"));
    assert!(PLUGIN.contains("applicationInfo.dataDir"));
    assert!(PLUGIN.contains("apk.parentFile?.name == \"updates\""));
    let core = include_str!("../src/update.rs");
    let download = &core[core.find("pub async fn download").expect("download")..];
    let download = &download[..download.find("phone::keep").expect("the APK kept")];
    assert!(
        download.contains(".download("),
        "the APK is kept only after the updater checked its signature"
    );
    for word in ["Log.", "println", "printStackTrace"] {
        assert!(!PLUGIN.contains(word), "UpdatePlugin logs ({word})");
        assert!(!RECEIVER.contains(word), "UpdateReceiver logs ({word})");
    }
}

/// The service that keeps the launcher on a phone (stage 6): the core's alone (no
/// capability names its plugin), not exported, and started again only by the core.
#[test]
fn the_phone_stays_only_for_the_core() {
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    const PLUGIN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/stay/StayPlugin.kt");
    const SERVICE: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/stay/StayService.kt");
    for capability in [
        include_str!("../capabilities/default.json"),
        include_str!("../capabilities/console.json"),
        include_str!("../capabilities/player.json"),
    ] {
        assert!(
            !capability.contains("stay:"),
            "a capability names the stay plugin"
        );
    }
    let start = MANIFEST
        .find("android:name=\".stay.StayService\"")
        .expect("the service in the manifest");
    let element = &MANIFEST[MANIFEST[..start].rfind("<service").expect("its element")..];
    let element = &element[..element.find("</service>").expect("its end")];
    assert!(element.contains("android:exported=\"false\""));
    assert!(!element.contains("intent-filter"));
    assert!(element.contains("android:foregroundServiceType=\"specialUse\""));
    assert!(SERVICE.contains("START_NOT_STICKY") && !SERVICE.contains("START_STICKY\n"));
    assert!(SERVICE.contains("PendingIntent.FLAG_IMMUTABLE"));
    for word in ["Log.", "println", "printStackTrace"] {
        assert!(!PLUGIN.contains(word), "StayPlugin logs ({word})");
        assert!(!SERVICE.contains(word), "StayService logs ({word})");
    }
}

/// The microphone on a phone: the voice plugin is the core's alone (no
/// capability names it), asked right before the microphone opens, and logs nothing.
#[test]
fn the_phone_microphone_is_asked_only_by_the_core() {
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    const PLUGIN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/voice/VoicePlugin.kt");
    const DEVICE: &str = include_str!("../src/voice/device.rs");
    for capability in [
        include_str!("../capabilities/default.json"),
        include_str!("../capabilities/console.json"),
        include_str!("../capabilities/player.json"),
    ] {
        assert!(
            !capability.contains("voice:"),
            "a capability names the voice plugin"
        );
    }
    assert!(MANIFEST.contains("android.permission.RECORD_AUDIO"));
    let open = &DEVICE[DEVICE.find("pub fn open(").expect("open")..];
    let asked = open
        .find("microphone_allowed()")
        .expect("open asks for the microphone");
    let opened = open.find("thread::Builder").expect("the devices' thread");
    assert!(
        asked < opened,
        "the microphone is asked for before it opens"
    );
    for word in ["Log.", "println", "printStackTrace"] {
        assert!(!PLUGIN.contains(word), "VoicePlugin logs ({word})");
    }
}

/// The game the core starts on a phone: the game plugin is the core's alone (no
/// capability names it), and the game process refuses the same JVM options as the core.
#[test]
fn the_game_launch_is_the_cores_own() {
    const PHONE: &str = include_str!("../src/launch/phone.rs");
    const LAUNCH: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GameLaunch.kt");
    const PLUGIN: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GamePlugin.kt");
    const TOOL: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/ToolLaunch.kt");
    const TOOL_SERVICE: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/ToolService.kt");
    const EXIT: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GameExit.kt");
    const MANIFEST: &str = include_str!("../gen/android/app/src/main/AndroidManifest.xml");
    for capability in [
        include_str!("../capabilities/default.json"),
        include_str!("../capabilities/console.json"),
        include_str!("../capabilities/player.json"),
    ] {
        assert!(
            !capability.contains("game:"),
            "a capability names the game plugin"
        );
    }
    // The same allowlist on both sides.
    let mut options = Vec::new();
    for list in [
        "const ALLOWED_X",
        "const REFUSED_XX",
        "const REFUSED_D",
        "const MODULE_OPTIONS",
    ] {
        let rest = &PHONE[PHONE.find(list).expect(list)..];
        let rest = &rest[..rest.find("];").expect("its end")];
        options.extend(rest.split('"').skip(1).step_by(2));
    }
    assert!(options.len() >= 23, "{options:?}");
    for option in options {
        // The module options as the game process takes them, `--name=value`.
        let kotlin = if option.starts_with("--") {
            format!("\"{option}=\"")
        } else {
            format!("\"{option}\"")
        };
        assert!(
            LAUNCH.contains(&kotlin),
            "GameLaunch.kt does not have {option}"
        );
    }
    // The one -Djava. option let through, lwjgl3ify's system class loader, is the same
    // exact string on both sides and is compared whole.
    const LWJGL3IFY: &str = include_str!("../src/loader/lwjgl3ify.rs");
    let loader = "\"-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoader\"";
    assert!(LWJGL3IFY.contains(&format!(
        "pub const SYSTEM_CLASS_LOADER: &str =\n    {loader};"
    )));
    assert!(LAUNCH.contains(&format!(
        "private const val LWJGL3IFY_LOADER =\n      {loader}"
    )));
    assert!(LAUNCH.contains("option == LWJGL3IFY_LOADER -> true"));
    assert!(PHONE.contains("if option == crate::loader::lwjgl3ify::SYSTEM_CLASS_LOADER {"));
    // Their values: module and package names only, on both sides (no path, no option).
    assert!(LAUNCH.contains(r#"Regex("^[A-Za-z0-9._/=,-]{1,512}$")"#));
    assert!(PHONE.contains("(1..=512).contains(&value.len())"));
    assert!(LAUNCH.contains(r#"json.getJSONArray("module_path")).map { own(context, it).path }"#));
    // The one agent the game process lets in is a Fenek Skins agent jar from the
    // launcher's shared folder for it, once, with no options (phone.rs, prepare_with).
    const SKINS: &str = include_str!("../src/skins_mod.rs");
    assert!(SKINS.contains("pub const MANAGED_DIR: &str = \"shared/fenekskins\";"));
    assert!(LAUNCH.contains("folder.name == \"fenekskins\""));
    assert!(LAUNCH.contains("folder.parentFile?.name == \"shared\""));
    assert!(LAUNCH.contains("^fenekskins-agent-"));
    assert!(LAUNCH.contains("check(skins <= 1 && servers <= 1)"));
    assert!(LAUNCH.contains("path.contains('=')"));
    // The other one is the compat agent with the game's closed servers, as
    // service.rs and compat.rs make it: the jar in shared/launcher, its one option the
    // run's own list.
    const SERVICE: &str = include_str!("../src/launch/service.rs");
    const COMPAT: &str = include_str!("../src/compat.rs");
    const PATHS: &str = include_str!("../src/storage/paths.rs");
    assert!(SERVICE.contains("const CLOSED_SERVERS_FILE: &str = \"closed-servers\";"));
    assert!(LAUNCH.contains("private const val CLOSED_SERVERS = \"closed-servers\""));
    assert!(COMPAT.contains("format!(\"-javaagent:{jar}=servers={file}\")"));
    assert!(LAUNCH.contains("private const val SERVERS = \"=servers=\""));
    assert!(PATHS.contains(
        ".join(\"launcher\")\n            .join(format!(\"compat-agent-{digest}.jar\"))"
    ));
    assert!(COMPAT.contains("root.compat_agent(&digest[..16])"));
    assert!(LAUNCH.contains(r#"Regex("^compat-agent-[0-9a-f]{16}\\.jar$")"#));
    assert!(LAUNCH.contains("list.name == CLOSED_SERVERS && list.parentFile == run"));
    // Every path of a launch is the app's own. The plugin has six commands: the launch,
    // an installer's step (stage 13), the licences the APK carries, which takes no
    // arguments and only reads assets, whether a screen reader is on, which
    // takes no arguments and answers a yes or no only, why Android ended a game process
    // (stage 10), only the app's own, the graphics chip's name, which takes no
    // arguments, and why Android ended the launcher's own process, only the
    // app's main process, by names only. The tenth hands over the "Send to phone" link
    // once: only an https fenek.to/take link whose fragment is at most 256
    // characters of the link's own alphabet, which the core parses again. The eleventh
    // and twelfth take no arguments: the phone's Vulkan check, whose answer the
    // core checks again key by key, and the system build it was read on.
    assert!(LAUNCH.contains("applicationInfo.dataDir"));
    assert_eq!(PLUGIN.matches("@Command").count(), 12);
    assert!(
        PLUGIN.contains(r#"uri.scheme != "https" || uri.host != TAKE_HOST || uri.path != "/take""#)
    );
    assert!(PLUGIN.contains("f.length <= 256"));
    const LAUNCHER_EXIT: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/LauncherExit.kt");
    assert!(LAUNCHER_EXIT.contains("it.processName == context.packageName"));
    assert!(LAUNCHER_EXIT.contains("it.realUid == Process.myUid()"));
    assert!(
        !LAUNCHER_EXIT.contains(".message"),
        "an exception's message never leaves"
    );
    // The game screen's "Invite friends" (stage 15): only a tab's name comes back,
    // and the core lets only `worlds` through.
    let wanted = &PLUGIN[PLUGIN.find("fun wantedScreen(").expect("wantedScreen")..];
    let wanted = &wanted[..wanted.find("\n  }\n").expect("its end")];
    assert!(
        !wanted.contains("parseArgs"),
        "wantedScreen takes no arguments"
    );
    // A computer's sign-in code from our /link page (stage 6): no arguments, only
    // a VIEW of https://oauth.lapi.sh/link, and the core takes only a code of the
    // server's alphabet; the player then confirms on a screen naming the computer.
    let link = &PLUGIN[PLUGIN.find("fun wantedLink(").expect("wantedLink")..];
    let link = &link[..link.find("\n  }\n").expect("its end")];
    assert!(!link.contains("parseArgs"), "wantedLink takes no arguments");
    assert!(
        PLUGIN
            .contains("uri.scheme != \"https\" || uri.host != LINK_HOST || uri.path != \"/link\"")
    );
    assert!(PLUGIN.contains("LINK_HOST = \"oauth.lapi.sh\""));
    assert!(
        include_str!("../src/launch/android.rs")
            .contains("crate::launcher_account::link_code(answer.get(\"code\")?.as_str()?)")
    );
    assert!(EXIT.contains("it.realUid == Process.myUid()"));
    assert!(EXIT.contains("endsWith(\":game\") || it.processName.endsWith(\":tool\")"));
    assert!(EXIT.contains("FILE.matches(name)"));
    let device = &PLUGIN[PLUGIN.find("fun device(").expect("device")..];
    let device = &device[..device.find("\n  }\n").expect("its end")];
    assert!(
        !device.contains("parseArgs"),
        "the device command takes no arguments"
    );
    // An installer's step: its jars and folders are the app's own, its main a class name,
    // and its process the app's alone, never started again by the system.
    for own in [
        r#"GameLaunch.own(context, json.getString("run"))"#,
        r#"GameLaunch.own(context, json.getString("dir"))"#,
        "map { GameLaunch.own(context, it).path }",
        "GameLaunch.MAIN.matches(main)",
    ] {
        assert!(TOOL.contains(own), "ToolLaunch.kt: {own}");
    }
    let start = MANIFEST
        .find("android:name=\".game.ToolService\"")
        .expect("the tool service in the manifest");
    let element = &MANIFEST[MANIFEST[..start].rfind("<service").expect("its element")..];
    let element = &element[..element.find("/>").expect("its end")];
    assert!(element.contains("android:exported=\"false\""));
    assert!(element.contains("android:process=\":tool\""));
    assert!(TOOL_SERVICE.contains("START_NOT_STICKY"));
    // The game's keeper: the app's own, in the game's process, never started again.
    let start = MANIFEST
        .find("android:name=\".game.GameKeep\"")
        .expect("the game's keeper in the manifest");
    let element = &MANIFEST[MANIFEST[..start].rfind("<service").expect("its element")..];
    let element = &element[..element.find("/>").expect("its end")];
    assert!(element.contains("android:exported=\"false\""));
    assert!(element.contains("android:process=\":game\""));
    assert!(!element.contains("foregroundServiceType"));
    const KEEP: &str =
        include_str!("../gen/android/app/src/main/java/to/fenek/launcher/game/GameKeep.kt");
    assert!(KEEP.contains("START_NOT_STICKY"));
    assert!(KEEP.contains("onBind(intent: Intent?): IBinder? = null"));
    let reader = &PLUGIN[PLUGIN.find("fun screenReader(").expect("screenReader")..];
    let reader = &reader[..reader.find("\n  }\n").expect("its end")];
    assert!(
        !reader.contains("parseArgs"),
        "the screen reader check takes no arguments"
    );
    assert_eq!(
        reader.matches(".put(").count(),
        1,
        "the screen reader check answers one yes or no"
    );
    let licenses = &PLUGIN[PLUGIN.find("fun licenses(").expect("licenses")..];
    let licenses = &licenses[..licenses.find("\n  }\n").expect("its end")];
    assert!(
        !licenses.contains("parseArgs"),
        "the licences take no arguments"
    );
    assert!(
        !licenses.contains("File("),
        "the licences read the APK's assets only"
    );
}

/// The Android release key goes to Google Play encrypted only to Google's key: the
/// committed `play-encryption-key.pem`, pinned by its SHA-256 in the workflow. A key from
/// an input would let anyone who can dispatch the run take our release key encrypted to
/// their own key (security review, 2026-11-24).
#[cfg(dev_tree)]
#[test]
fn play_signing_key_goes_only_to_google() {
    use sha2::Digest;
    let root = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/.."));
    let workflow = std::fs::read_to_string(root.join(".github/workflows/play-signing-key.yml"))
        .expect("play-signing-key.yml");
    for word in [
        "inputs",
        "github.event.",
        "workflow_call",
        "pull_request",
        "push:",
    ] {
        assert!(
            !workflow.contains(word),
            "play-signing-key.yml takes something from outside: {word}"
        );
    }
    assert!(workflow.contains("          google=.github/workflows/play-encryption-key.pem\n"));
    assert!(workflow.contains("\n    environment: release\n"));
    assert!(workflow.contains("\n    runs-on: ubuntu-24.04\n"));
    assert!(workflow.contains("if: github.ref == 'refs/heads/main'"));
    let pin = workflow
        .lines()
        .find_map(|line| line.trim().strip_prefix("GOOGLE_KEY_SHA256: "))
        .expect("GOOGLE_KEY_SHA256 pin")
        .split('#')
        .next()
        .unwrap_or_default()
        .trim()
        .trim_matches('\'')
        .to_string();
    match std::fs::read(root.join(".github/workflows/play-encryption-key.pem")) {
        Ok(key) => assert_eq!(
            pin,
            hex::encode(sha2::Sha256::digest(&key)),
            "GOOGLE_KEY_SHA256 is not the committed key's"
        ),
        Err(_) => assert!(pin.is_empty(), "a pin without play-encryption-key.pem"),
    }
}

fn strip_test_mod(raw: &str) -> &str {
    let mut offset = 0;
    let lines: Vec<&str> = raw.split_inclusive('\n').collect();
    for (i, line) in lines.iter().enumerate() {
        if line.trim() == "#[cfg(test)]" {
            let next = lines[i + 1..]
                .iter()
                .map(|l| l.trim())
                .find(|l| !l.is_empty() && !l.starts_with("#["));
            if next.is_some_and(|l| {
                l.starts_with("mod ")
                    || l.starts_with("pub mod ")
                    || l.starts_with("pub(crate) mod ")
            }) {
                return &raw[..offset];
            }
        }
        offset += line.len();
    }
    raw
}

fn non_test_rust_sources(dir: &std::path::Path, out: &mut Vec<(String, String)>) {
    for entry in std::fs::read_dir(dir).expect("read rust src") {
        let path = entry.expect("entry").path();
        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if path.is_dir() {
            if name != "tests" {
                non_test_rust_sources(&path, out);
            }
        } else if name.ends_with(".rs") && name != "tests.rs" && !name.ends_with("_tests.rs") {
            let raw = std::fs::read_to_string(&path).expect("read source");
            let prod = strip_test_mod(&raw);
            out.push((path.display().to_string().replace('\\', "/"), prod.into()));
        }
    }
}

/// Native UI strings in `src-tauri/src` come from `src/locales/messages/` through
/// `crate::i18n`, never from inline branches on a language tag in Rust.
/// The narrow allowlist below holds only non-UI protocol, server-content, calendar
/// and game-asset locale tags.
#[test]
fn native_ui_uses_catalog_not_language_matches() {
    const ALLOW: &[&str] = &[
        "src-tauri/src/advancements/text.rs",
        "src-tauri/src/commands/mod.rs",
        "src-tauri/src/feed/model.rs",
        "src-tauri/src/log_share.rs",
        "src-tauri/src/mods/mod.rs",
        "src-tauri/src/mods/review.rs",
        "src-tauri/src/reports/help.rs",
        "src-tauri/src/reports/solutions.rs",
    ];
    let mut files = Vec::new();
    non_test_rust_sources(
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")),
        &mut files,
    );
    let mut hits = Vec::new();
    for (path, prod) in &files {
        if ALLOW.iter().any(|allowed| path.ends_with(allowed)) {
            continue;
        }
        for (idx, line) in prod.lines().enumerate() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("//") {
                continue;
            }
            if line.contains("\"ru\"") || line.contains("\"ar\"") {
                hits.push(format!("{path}:{}: {}", idx + 1, trimmed));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "inline language branch in non-test Rust code (put native UI text under ui.native in \
         src/locales/messages/en.json and read it via crate::i18n):\n{}",
        hits.join("\n")
    );
}

/// Every message box in the Windows installer reads its caption and body from the
/// installer's language catalogs (`lang.words()`), never from raw string literals.
#[test]
fn setup_dialog_messages_come_from_catalog() {
    let setup_src =
        std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../crates/setup/src"));
    let mut files = Vec::new();
    non_test_rust_sources(setup_src, &mut files);
    let mut hits = Vec::new();
    for (path, prod) in &files {
        for (idx, _) in prod.match_indices("sys::message(") {
            let rest = &prod[idx..];
            let call = &rest[..rest.find(';').unwrap_or(rest.len())];
            if call.contains('"') {
                hits.push(format!("{path}: {}", call.replace('\n', " ")));
            }
        }
    }
    assert!(
        hits.is_empty(),
        "hardcoded string literal in crates/setup sys::message(...) call; use lang.words():\n{}",
        hits.join("\n")
    );
}

/// A synchronous command runs on the main thread, and opening a folder may wait on
/// the file manager for seconds (a D-Bus call on Linux): every command that opens one
/// runs off it.
#[test]
fn commands_that_open_a_folder_leave_the_main_thread() {
    let commands = include_str!("../src/commands/mod.rs");
    let mut found = 0;
    for (at, _) in commands.match_indices("#[tauri::command") {
        let rest = &commands[at..];
        let end = rest.find("\n}\n").unwrap_or(rest.len());
        let command = &rest[..end];
        if !command.contains("show_folder(") {
            continue;
        }
        found += 1;
        let head = command.lines().next().unwrap_or_default();
        assert!(
            head.contains("(async)") || command.contains("pub async fn"),
            "a command that opens a folder runs on the main thread: {}",
            command.lines().find(|l| l.contains("fn ")).unwrap_or(head)
        );
    }
    assert!(found >= 2, "the commands that open a folder were not found");
}
