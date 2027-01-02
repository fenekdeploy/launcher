use std::sync::{Arc, Mutex};

use super::*;
use crate::storage::models::{DuringGameMode, OperationKind, Resolution, StartView, Theme};

const GIB: u64 = 1024 * 1024 * 1024;

#[derive(Clone, Default)]
struct RecordingSink(Arc<Mutex<Vec<(String, u64, serde_json::Value)>>>);

impl EventSink for RecordingSink {
    fn emit(&self, event: &BackendEvent) {
        self.0
            .lock()
            .unwrap()
            .push((event.name().to_owned(), event.revision(), event.payload()));
    }
}

impl RecordingSink {
    fn events(&self) -> Vec<(String, u64, serde_json::Value)> {
        self.0.lock().unwrap().clone()
    }
}

fn state_at(root: &std::path::Path, sink: RecordingSink) -> AppState {
    AppState::initialize(
        DataRoot::new(root.to_path_buf()),
        "0.1.0",
        MemoryPolicy::from_physical_bytes(16 * GIB),
        Box::new(sink),
    )
}

fn request<T>(payload: T) -> MutationRequest<T> {
    MutationRequest {
        request_id: Uuid::new_v4().to_string(),
        payload,
    }
}

fn create(state: &AppState, name: &str, version: &str) -> LauncherResult<InstanceSummary> {
    state.create_instance(request(CreateInstancePayload {
        liteloader: false,
        display_name: name.into(),
        version_id: version.into(),
        loader: None,
    }))
}

#[test]
fn created_instance_and_selection_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let state = state_at(dir.path(), RecordingSink::default());
        let created = create(&state, "  Survival  ", "1.21.1").unwrap();
        assert_eq!(created.display_name, "Survival");
        assert_eq!(created.health, InstallationHealth::NotInstalled);
        assert!(created.manifest_sha1.is_none());
        // Recommended for vanilla 1.21.1 on 16 GiB.
        assert_eq!(created.max_heap_mib, 3072);
        state
            .update_instance_settings(request(UpdateInstanceSettingsPayload {
                liteloader: None,
                instance_id: created.id,
                max_heap_mib: 6144,
                memory_auto: None,
                resolution: Resolution {
                    width: 1920,
                    height: 1080,
                },
                fullscreen: None,
                game_arguments: None,
                launcher_skins: None,
                own_game_settings: None,
                graphics: None,
                open_console: None,
                compat: None,
                sandbox: None,
                offline: None,
                zink: None,
                phone_renderer: None,
                retina: None,
                phone_resolution: None,
            }))
            .unwrap();
        created.id
    };
    let state = state_at(dir.path(), RecordingSink::default());
    let snapshot = state.snapshot();
    assert_eq!(snapshot.settings.selected_instance_id, Some(id));
    assert_eq!(snapshot.instances.len(), 1);
    let restored = &snapshot.instances[0];
    assert_eq!(restored.max_heap_mib, 6144);
    assert_eq!(restored.resolution.width, 1920);
    assert_eq!(restored.version_id, "1.21.1");
}

#[test]
fn each_revision_emits_exactly_one_event() {
    let dir = tempfile::tempdir().unwrap();
    let sink = RecordingSink::default();
    let state = state_at(dir.path(), sink.clone());
    assert_eq!(state.snapshot().revision, 0);
    let first = create(&state, "A", "1.21.1").unwrap();
    // First instance is auto-selected: instance + settings events.
    create(&state, "B", "26.3").unwrap();
    let events = sink.events();
    let names: Vec<_> = events.iter().map(|(n, r, _)| (n.as_str(), *r)).collect();
    assert_eq!(
        names,
        [
            ("instance_changed", 1),
            ("settings_changed", 2),
            ("instance_changed", 3)
        ]
    );
    assert_eq!(state.snapshot().revision, 3);
    assert_eq!(events[0].2["instance"]["id"], first.id.to_string());
    assert_eq!(events[0].2["sessionEpoch"], state.session_epoch());
    assert_eq!(
        state.snapshot().settings.selected_instance_id,
        Some(first.id)
    );
}

#[test]
fn repeated_request_id_is_idempotent_and_conflicts_are_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let req = request(CreateInstancePayload {
        liteloader: false,
        display_name: "Once".into(),
        version_id: "1.21.1".into(),
        loader: None,
    });
    let first = state.create_instance(req.clone()).unwrap();
    let second = state.create_instance(req.clone()).unwrap();
    assert_eq!(first, second);
    assert_eq!(state.snapshot().instances.len(), 1);

    let conflicting = MutationRequest {
        request_id: req.request_id.clone(),
        payload: CreateInstancePayload {
            liteloader: false,
            display_name: "Other".into(),
            version_id: "1.21.1".into(),
            loader: None,
        },
    };
    assert_eq!(
        state.create_instance(conflicting).unwrap_err().code,
        ErrorCode::RequestIdConflict
    );
    let bad_id = MutationRequest {
        request_id: "../x".into(),
        payload: req.payload,
    };
    assert_eq!(
        state.create_instance(bad_id).unwrap_err().code,
        ErrorCode::InvalidInput
    );
}

#[test]
fn invalid_inputs_are_rejected_without_changes() {
    let dir = tempfile::tempdir().unwrap();
    let sink = RecordingSink::default();
    let state = state_at(dir.path(), sink.clone());
    for (name, version) in [("", "1.21.1"), ("ok", "../1.21"), ("ok", "a/b"), ("ok", "")] {
        assert_eq!(
            create(&state, name, version).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }
    let created = create(&state, "Valid", "26.3").unwrap();
    let events_before = sink.events().len();
    for (heap, width, height) in [(512, 1280, 720), (4096, 100, 720), (999_999, 1280, 720)] {
        let error = state
            .update_instance_settings(request(UpdateInstanceSettingsPayload {
                liteloader: None,
                instance_id: created.id,
                max_heap_mib: heap,
                memory_auto: None,
                resolution: Resolution { width, height },
                fullscreen: None,
                game_arguments: None,
                launcher_skins: None,
                own_game_settings: None,
                graphics: None,
                open_console: None,
                compat: None,
                sandbox: None,
                offline: None,
                zink: None,
                phone_renderer: None,
                retina: None,
                phone_resolution: None,
            }))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    let missing = state
        .update_instance_settings(request(UpdateInstanceSettingsPayload {
            liteloader: None,
            instance_id: InstanceId::generate(),
            max_heap_mib: 4096,
            memory_auto: None,
            resolution: Resolution::default(),
            fullscreen: None,
            game_arguments: None,
            launcher_skins: None,
            own_game_settings: None,
            graphics: None,
            open_console: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: None,
        }))
        .unwrap_err();
    assert_eq!(missing.code, ErrorCode::InstanceNotFound);
    assert_eq!(sink.events().len(), events_before);
    assert_eq!(state.snapshot().instances[0].max_heap_mib, 3072);
}

#[test]
fn settings_patch_validates_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let view = state
        .set_app_settings(request(SettingsPatch {
            theme: Some(Theme::Dark),
            during_game_mode: Some(DuringGameMode::KeepOpen),
            default_max_heap_mib: Some(3072),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert_eq!(view.theme, Theme::Dark);
    let error = state
        .set_app_settings(request(SettingsPatch {
            selected_instance_id: Some(InstanceId::generate()),
            ..SettingsPatch::default()
        }))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InstanceNotFound);
    drop(state);

    let state = state_at(dir.path(), RecordingSink::default());
    let settings = state.snapshot().settings;
    assert_eq!(settings.theme, Theme::Dark);
    assert_eq!(settings.during_game_mode, DuringGameMode::KeepOpen);
    assert_eq!(settings.default_max_heap_mib, Some(3072));
    assert_eq!(
        create(&state, "Uses default", "1.21.1")
            .unwrap()
            .max_heap_mib,
        3072
    );
}

#[test]
fn the_way_to_our_servers_is_validated_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(state.snapshot().settings.server_route, "automatic");
    // An edge the built-in list lacks: the global way stays on Cloudflare
    // for the other tests.
    let view = state
        .set_app_settings(request(SettingsPatch {
            server_route: Some("eu".into()),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert_eq!(view.server_route, "eu");
    for junk in [
        "",
        "Cloudflare",
        "upd",
        "cache",
        "eu.evil.com",
        "../eu",
        "eu\u{0}",
        "x".repeat(10_000).as_str(),
    ] {
        let error = state
            .set_app_settings(request(SettingsPatch {
                server_route: Some(junk.into()),
                ..SettingsPatch::default()
            }))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{junk}");
    }
    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(state.snapshot().settings.server_route, "eu");
    state
        .set_app_settings(request(SettingsPatch {
            server_route: Some("automatic".into()),
            ..SettingsPatch::default()
        }))
        .unwrap();
}

#[test]
fn start_view_is_validated_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(state.snapshot().settings.start_view, StartView::Feed);
    let view = state
        .set_app_settings(request(SettingsPatch {
            start_view: Some("last".into()),
            last_view: Some("account".into()),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert_eq!(view.start_view, StartView::Last);
    assert_eq!(view.last_view, StartView::Account);
    for junk in [
        "",
        "Home",
        "settings",
        "about",
        "feed\u{0}",
        "../home",
        "x".repeat(10_000).as_str(),
    ] {
        let error = state
            .set_app_settings(request(SettingsPatch {
                start_view: Some(junk.into()),
                ..SettingsPatch::default()
            }))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{junk}");
    }
    for junk in ["last", "diagnostics", "backups", ""] {
        let error = state
            .set_app_settings(request(SettingsPatch {
                last_view: Some(junk.into()),
                ..SettingsPatch::default()
            }))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput, "{junk}");
    }
    drop(state);

    let state = state_at(dir.path(), RecordingSink::default());
    let settings = state.snapshot().settings;
    assert_eq!(settings.start_view, StartView::Last);
    assert_eq!(settings.last_view, StartView::Account);
    drop(state);

    // A damaged value on disk reads as the feed; the other settings stay.
    let path = dir.path().join("settings.json");
    let mut stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["startView"] = serde_json::json!("<script>");
    stored["lastView"] = serde_json::json!(7);
    std::fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let snapshot = state.snapshot();
    assert_eq!(snapshot.settings.start_view, StartView::Feed);
    assert_eq!(snapshot.settings.last_view, StartView::Feed);
    assert!(snapshot.settings.writable);
    assert!(snapshot.storage_issues.is_empty());
}

#[test]
fn the_relay_only_mode_is_off_until_turned_on_and_persists() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    assert!(!state.snapshot().settings.worlds_relay_only);
    let view = state
        .set_app_settings(request(SettingsPatch {
            worlds_relay_only: Some(true),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert!(view.worlds_relay_only);
    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    assert!(state.settings().worlds_relay_only);
    // Junk is refused whole.
    let junk: Result<SettingsPatch, _> =
        serde_json::from_value(serde_json::json!({ "worldsRelayOnly": "yes" }));
    assert!(junk.is_err());
}

#[test]
fn voice_settings_are_checked_kept_and_survive_damage() {
    use crate::storage::models::VoiceSettings;
    use crate::voice::capture::Activation;
    use dto::VoiceSettingsPatch;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(state.snapshot().settings.voice, VoiceSettings::default());
    let patch = |voice: VoiceSettingsPatch| {
        state.set_app_settings(request(SettingsPatch {
            voice: Some(voice),
            ..SettingsPatch::default()
        }))
    };
    let view = patch(VoiceSettingsPatch {
        input: Some("wasapi:{0.0.1.00000000}".into()),
        activation: Some(Activation::Push),
        threshold_db: Some(-30),
        auto_gain: Some(false),
        input_volume: Some(150),
        relay_only: Some(true),
        push_key: Some("LControl".into()),
        mute_key: Some("M".into()),
        deafen_key: Some("F9".into()),
        ..VoiceSettingsPatch::default()
    })
    .unwrap();
    assert_eq!(view.voice.input.as_deref(), Some("wasapi:{0.0.1.00000000}"));
    assert_eq!(view.voice.push_key.as_deref(), Some("LControl"));
    assert_eq!(view.voice.mute_key.as_deref(), Some("M"));
    assert_eq!(view.voice.deafen_key.as_deref(), Some("F9"));
    assert_eq!(view.voice.activation, Activation::Push);
    assert!(view.voice.noise_suppression, "left as it was");
    assert!(!view.voice.auto_gain);
    // Out of range, too long or with control characters: nothing changes.
    for junk in [
        VoiceSettingsPatch {
            threshold_db: Some(1),
            ..VoiceSettingsPatch::default()
        },
        VoiceSettingsPatch {
            output_volume: Some(201),
            ..VoiceSettingsPatch::default()
        },
        VoiceSettingsPatch {
            output: Some("x".repeat(513)),
            ..VoiceSettingsPatch::default()
        },
        VoiceSettingsPatch {
            output: Some("a\nb".into()),
            ..VoiceSettingsPatch::default()
        },
        VoiceSettingsPatch {
            push_key: Some("Escape".into()),
            ..VoiceSettingsPatch::default()
        },
        VoiceSettingsPatch {
            push_key: Some("<b>V</b>".into()),
            ..VoiceSettingsPatch::default()
        },
        VoiceSettingsPatch {
            mute_key: Some("Escape".into()),
            ..VoiceSettingsPatch::default()
        },
        VoiceSettingsPatch {
            deafen_key: Some("Mouse9".into()),
            ..VoiceSettingsPatch::default()
        },
    ] {
        assert!(patch(junk).is_err());
    }
    let view = patch(VoiceSettingsPatch {
        input: Some(String::new()),
        mute_key: Some(String::new()),
        ..VoiceSettingsPatch::default()
    })
    .unwrap();
    assert_eq!(view.voice.input, None, "back to the system's default");
    assert_eq!(view.voice.mute_key, None, "cleared");
    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    assert!(state.settings().voice.relay_only);
    assert!(!state.settings().voice.auto_gain);
    assert_eq!(state.settings().voice.push_key.as_deref(), Some("LControl"));
    assert_eq!(state.settings().voice.mute_key, None);
    assert_eq!(state.settings().voice.deafen_key.as_deref(), Some("F9"));
    // A damaged stored value reads field by field, else as the default.
    let read = |value: serde_json::Value| serde_json::from_value::<VoiceSettings>(value).unwrap();
    assert_eq!(read(serde_json::json!("junk")), VoiceSettings::default());
    let mixed = read(serde_json::json!({
        "thresholdDb": -500, "inputVolume": 120, "activation": "shout", "input": 7,
        "pushKey": "Mouse9", "muteKey": "M", "deafenKey": "Escape", "autoGain": "yes"
    }));
    assert_eq!(mixed.push_key, None);
    assert_eq!(mixed.mute_key.as_deref(), Some("M"));
    assert_eq!(mixed.deafen_key, None);
    assert!(mixed.auto_gain, "damaged bool falls back to default true");
    assert_eq!(mixed.threshold_db, -50);
    assert_eq!(mixed.input_volume, 120);
    assert_eq!(mixed.activation, Activation::Voice);
    assert_eq!(mixed.input, None);
    let junk: Result<SettingsPatch, _> =
        serde_json::from_value(serde_json::json!({ "voice": { "loud": true } }));
    assert!(junk.is_err());
}

#[test]
fn onboarding_steps_only_add_up_and_persist() {
    use crate::storage::models::{HintScreen, OnboardingTask};
    use dto::OnboardingPatch;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let first = state.snapshot().settings.onboarding;
    assert!(!first.welcome_done && !first.checklist);
    assert!(first.done.is_empty() && first.hints_seen.is_empty());
    let patch = |onboarding: OnboardingPatch| {
        state
            .set_app_settings(request(SettingsPatch {
                onboarding: Some(onboarding),
                ..SettingsPatch::default()
            }))
            .unwrap()
            .onboarding
    };
    patch(OnboardingPatch {
        welcome_done: Some(true),
        checklist: Some(true),
        ..OnboardingPatch::default()
    });
    for task in [
        OnboardingTask::Theme,
        OnboardingTask::Mod,
        OnboardingTask::Theme,
    ] {
        patch(OnboardingPatch {
            done: Some(task),
            ..OnboardingPatch::default()
        });
    }
    patch(OnboardingPatch {
        hint_seen: Some(HintScreen::Skins),
        ..OnboardingPatch::default()
    });
    let view = patch(OnboardingPatch {
        checklist: Some(false),
        ..OnboardingPatch::default()
    });
    assert!(view.welcome_done && !view.checklist);
    assert_eq!(view.done, [OnboardingTask::Mod, OnboardingTask::Theme]);
    assert_eq!(view.hints_seen, [HintScreen::Skins]);
    // What the launcher noted for itself is no setting: a reset keeps it.
    state
        .edit_settings(|s| {
            s.update_seed = Some(42);
            s.creator_code = Some("abc".into());
            s.link_code = Some("yt".into());
            s.last_version = Some("1.2.8".into());
        })
        .unwrap();
    // A reset of the settings does not bring the welcome or the hints back.
    state.reset_settings().unwrap();
    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    let kept = state.snapshot().settings.onboarding;
    assert!(kept.welcome_done);
    assert_eq!(kept.done, [OnboardingTask::Mod, OnboardingTask::Theme]);
    assert_eq!(kept.hints_seen, [HintScreen::Skins]);
    let noted = state.settings();
    assert_eq!(noted.update_seed, Some(42));
    assert_eq!(noted.creator_code.as_deref(), Some("abc"));
    assert_eq!(noted.link_code.as_deref(), Some("yt"));
    assert_eq!(noted.last_version.as_deref(), Some("1.2.8"));
    // Unknown fields and values are refused when the patch is read.
    for junk in [
        r#"{"onboarding":{"welcomeDone":"yes"}}"#,
        r#"{"onboarding":{"done":"party"}}"#,
        r#"{"onboarding":{"done":["mod"]}}"#,
        r#"{"onboarding":{"hintSeen":"<img>"}}"#,
        r#"{"onboarding":{"evil":1}}"#,
    ] {
        assert!(
            serde_json::from_str::<SettingsPatch>(junk).is_err(),
            "{junk}"
        );
    }
}

#[test]
fn feed_settings_are_validated_and_persist() {
    use crate::storage::models::{FeedBlock, FeedStartTab, FeedTab, PlayerMode};
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    assert!(state.snapshot().settings.feed.enabled);
    let view = state
        .set_app_settings(request(SettingsPatch {
            feed: Some(FeedSettingsPatch {
                start_tab: Some(FeedStartTab::Last),
                last_tab: Some(FeedTab::Mine),
                snapshots: Some(false),
                video_languages: Some(vec!["ru".to_owned(), "de".to_owned(), "pt-BR".to_owned()]),
                shorts: Some(true),
                player: Some(PlayerMode::Browser),
                hidden: Some(vec![FeedBlock::Streams, FeedBlock::News]),
                live_notifications: Some(true),
                for_you_tip: Some(false),
                ..FeedSettingsPatch::default()
            }),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert!(!view.feed.snapshots && view.feed.shorts && view.feed.machine_translation);
    assert!(view.feed.live_notifications);
    assert_eq!(view.feed.start_tab, FeedStartTab::Last);
    assert_eq!(view.feed.last_tab, FeedTab::Mine);
    assert_eq!(view.feed.video_languages, vec!["ru", "de", "pt-BR"]);
    assert!(!view.feed.for_you_tip && view.feed.for_you_resume);
    assert_eq!(view.feed.player, PlayerMode::Browser);
    assert_eq!(view.feed.hidden, [FeedBlock::News, FeedBlock::Streams]);
    // A block twice, or more than there are, is refused and changes nothing.
    for hidden in [
        vec![FeedBlock::News, FeedBlock::News],
        vec![FeedBlock::Videos; 50],
    ] {
        let error = state
            .set_app_settings(request(SettingsPatch {
                feed: Some(FeedSettingsPatch {
                    enabled: Some(false),
                    hidden: Some(hidden),
                    ..FeedSettingsPatch::default()
                }),
                ..SettingsPatch::default()
            }))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    // Duplicate, unknown, or >8 video languages are refused and change nothing.
    for bad_langs in [
        vec!["ru".to_owned(), "ru".to_owned()],
        vec!["not-a-lang".to_owned()],
        vec!["en", "ru", "ar", "de", "es", "fr", "pl", "uk", "ja"]
            .into_iter()
            .map(str::to_owned)
            .collect(),
    ] {
        let error = state
            .set_app_settings(request(SettingsPatch {
                feed: Some(FeedSettingsPatch {
                    enabled: Some(false),
                    video_languages: Some(bad_langs),
                    ..FeedSettingsPatch::default()
                }),
                ..SettingsPatch::default()
            }))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
    }
    assert!(state.snapshot().settings.feed.enabled);
    // Unknown fields and values are refused when the patch is read.
    for junk in [
        r#"{"feed":{"enabled":true,"evil":1}}"#,
        r#"{"feed":{"player":"popup"}}"#,
        r#"{"feed":{"hidden":["videos","<img>"]}}"#,
        r#"{"feed":{"videoLanguage":"de"}}"#,
        r#"{"feed":{"startTab":"bogus"}}"#,
        r#"{"feed":{"liveNotifications":"yes"}}"#,
    ] {
        assert!(
            serde_json::from_str::<SettingsPatch>(junk).is_err(),
            "{junk}"
        );
    }
    state
        .set_app_settings(request(SettingsPatch {
            feed: Some(FeedSettingsPatch {
                enabled: Some(false),
                hidden: Some(Vec::new()),
                ..FeedSettingsPatch::default()
            }),
            ..SettingsPatch::default()
        }))
        .unwrap();
    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    let feed = state.snapshot().settings.feed;
    assert!(!feed.enabled && !feed.snapshots && feed.shorts && feed.live_notifications);
    assert!(feed.hidden.is_empty());
    assert_eq!(feed.start_tab, FeedStartTab::Last);
    assert_eq!(feed.last_tab, FeedTab::Mine);
    assert_eq!(feed.video_languages, vec!["ru", "de", "pt-BR"]);
    assert!(!feed.for_you_tip);
}

#[test]
fn unsupported_settings_schema_blocks_mutation_without_data_loss() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("settings.json"), br#"{"schemaVersion":9}"#).unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let snapshot = state.snapshot();
    assert!(!snapshot.settings.writable);
    assert_eq!(
        snapshot.storage_issues[0].code,
        ErrorCode::UnsupportedSchema
    );
    let error = state
        .set_app_settings(request(SettingsPatch {
            theme: Some(Theme::Light),
            ..SettingsPatch::default()
        }))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::UnsupportedSchema);
    // Instances can still be created, but selection is not persisted.
    create(&state, "Still works", "1.21.1").unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("settings.json")).unwrap(),
        br#"{"schemaVersion":9}"#
    );
}

#[test]
fn locked_data_root_makes_state_unavailable() {
    let dir = tempfile::tempdir().unwrap();
    let _owner = state_at(dir.path(), RecordingSink::default());
    let second = state_at(dir.path(), RecordingSink::default());
    let snapshot = second.snapshot();
    assert_eq!(snapshot.data_root.status, DataRootStatus::Unavailable);
    assert_eq!(
        snapshot.data_root.error.unwrap().code,
        ErrorCode::DataRootLocked
    );
    assert_eq!(
        create(&second, "x", "1.21.1").unwrap_err().code,
        ErrorCode::DataRootLocked
    );
}

#[test]
fn notes_are_saved_while_busy_and_survive_restart() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let state = state_at(dir.path(), RecordingSink::default());
        let created = create(&state, "Noted", "1.21.1").unwrap();
        assert_eq!(created.notes, "");
        let _permit = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(created.id), "run-1")
            .unwrap();
        let saved = state
            .set_instance_notes(request(SetInstanceNotesPayload {
                instance_id: created.id,
                notes: "Modpack: test\r\nseed 42 ".into(),
            }))
            .unwrap();
        assert_eq!(saved.notes, "Modpack: test\nseed 42");
        assert!(saved.busy);
        let error = state
            .set_instance_notes(request(SetInstanceNotesPayload {
                instance_id: created.id,
                notes: "bad\u{0000}".into(),
            }))
            .unwrap_err();
        assert_eq!(error.code, ErrorCode::InvalidInput);
        created.id
    };
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(state.instance(id).unwrap().notes, "Modpack: test\nseed 42");
}

#[test]
fn the_guard_is_turned_on_and_what_it_stopped_put_away() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Guarded", "1.21.1").unwrap();
    assert!(!created.guard && created.guarded.is_none());
    let set = |on, seen| {
        state
            .set_instance_guard(request(SetInstanceGuardPayload {
                instance_id: created.id,
                on,
                seen,
            }))
            .unwrap()
    };
    assert!(set(Some(true), false).guard);
    let stopped = crate::guard::parse(
        br#"{"kind":"entity","id":"minecraft:pig","x":1,"y":2,"z":3,"count":4}"#,
        chrono::Utc::now(),
    );
    state
        .update_instance(created.id, |i| i.guarded = stopped.clone())
        .unwrap();
    let seen = set(None, false);
    assert!(seen.guard);
    assert_eq!(seen.guarded.unwrap().items[0].id, "minecraft:pig");
    // Seen: put away, the guard stays on.
    let seen = set(None, true);
    assert!(seen.guard && seen.guarded.is_none());
    // Off puts it away too.
    state
        .update_instance(created.id, |i| i.guarded = stopped.clone())
        .unwrap();
    let off = set(Some(false), false);
    assert!(!off.guard && off.guarded.is_none());
    assert!(!state.instance(created.id).unwrap().guard);
}

#[test]
fn groups_and_labels_are_kept_cleaned_and_taken_off_with_the_label() {
    use crate::shelf::{LabelColor, LabelDraft};
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = {
        let state = state_at(dir.path(), RecordingSink::default());
        let first = create(&state, "First", "1.21.1").unwrap();
        let second = create(&state, "Second", "1.21.1").unwrap();
        assert_eq!(first.group, "");
        assert!(first.labels.is_empty());
        let draft = |name: &str, color| LabelDraft {
            id: None,
            name: name.into(),
            color,
        };
        let view = state
            .set_instance_labels(request(SetInstanceLabelsPayload {
                labels: vec![
                    draft("PvP", LabelColor::Red),
                    draft(" Запись ", LabelColor::Violet),
                ],
            }))
            .unwrap();
        let pvp = view.instance_labels[0].id.clone();
        let rec = view.instance_labels[1].id.clone();
        assert_eq!(view.instance_labels[1].name, "Запись");
        // Labels made by hand, a duplicate and junk are refused.
        for bad in [
            vec![draft("A", LabelColor::Red), draft("a", LabelColor::Red)],
            vec![draft("\u{202E}", LabelColor::Red)],
            vec![LabelDraft {
                id: Some("made-up".into()),
                name: "X".into(),
                color: LabelColor::Grey,
            }],
        ] {
            let error = state
                .set_instance_labels(request(SetInstanceLabelsPayload { labels: bad }))
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidInput);
        }

        // Allowed while it plays; the direction marks go, the spelling joins.
        let _permit = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(first.id), "run-1")
            .unwrap();
        let placed = state
            .set_instance_shelf(request(SetInstanceShelfPayload {
                instance_id: first.id,
                group: "  Сбо\u{202E}рки ".into(),
                labels: vec![pvp.clone(), rec.clone(), pvp.clone()],
            }))
            .unwrap();
        assert_eq!(placed.group, "Сборки");
        assert_eq!(placed.labels, [pvp.clone(), rec.clone()]);
        assert!(placed.busy);
        let joined = state
            .set_instance_shelf(request(SetInstanceShelfPayload {
                instance_id: second.id,
                group: "сборки".into(),
                labels: vec![rec.clone()],
            }))
            .unwrap();
        assert_eq!(joined.group, "Сборки");
        for (group, labels) in [
            ("x".repeat(41), vec![]),
            (String::new(), vec!["unknown".to_owned()]),
            (
                String::new(),
                vec![pvp.clone(), rec.clone(), "c".into(), "d".into()],
            ),
        ] {
            let error = state
                .set_instance_shelf(request(SetInstanceShelfPayload {
                    instance_id: second.id,
                    group,
                    labels,
                }))
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidInput);
        }

        // A folded group is remembered; one nobody is in is forgotten.
        let view = state
            .set_group_collapsed(request(SetGroupCollapsedPayload {
                group: "сборки".into(),
                collapsed: true,
            }))
            .unwrap();
        assert_eq!(view.collapsed_groups, ["сборки"]);
        let view = state
            .set_group_collapsed(request(SetGroupCollapsedPayload {
                group: "Nobody".into(),
                collapsed: true,
            }))
            .unwrap();
        assert_eq!(view.collapsed_groups, ["сборки"]);

        // Deleting a label takes it off every installation.
        let kept = state.snapshot().settings.instance_labels;
        state
            .set_instance_labels(request(SetInstanceLabelsPayload {
                labels: kept
                    .iter()
                    .filter(|l| l.id != rec)
                    .map(|l| LabelDraft {
                        id: Some(l.id.clone()),
                        name: l.name.clone(),
                        color: l.color,
                    })
                    .collect(),
            }))
            .unwrap();
        assert_eq!(
            state.instance(first.id).unwrap().labels,
            std::slice::from_ref(&pvp)
        );
        assert!(state.instance(second.id).unwrap().labels.is_empty());
        // A reset of the settings keeps the player's labels.
        state.reset_settings().unwrap();
        assert_eq!(state.snapshot().settings.instance_labels.len(), 1);
        (first.id, second.id)
    };
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(state.instance(first).unwrap().group, "Сборки");
    assert_eq!(state.instance(first).unwrap().labels.len(), 1);
    assert_eq!(state.instance(second).unwrap().group, "Сборки");
    assert_eq!(state.snapshot().settings.collapsed_groups, ["сборки"]);
}

#[test]
fn an_imported_installation_joins_its_group() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let old = create(&state, "Old", "1.21.1").unwrap();
    state
        .set_instance_shelf(request(SetInstanceShelfPayload {
            instance_id: old.id,
            group: "Modpacks".into(),
            labels: vec![],
        }))
        .unwrap();
    let made = create(&state, "Made", "1.21.1").unwrap();
    state.place_imported(made.id, "modpacks\u{2066}");
    assert_eq!(state.instance(made.id).unwrap().group, "Modpacks");
    // A group it already has stays.
    state.place_imported(made.id, "Other");
    assert_eq!(state.instance(made.id).unwrap().group, "Modpacks");
}

#[test]
fn an_installation_keeps_its_chosen_picture_and_returns_to_auto() {
    use base64::Engine as _;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Pictured", "1.21.1").unwrap();
    assert_eq!(created.icon, None);
    let set = |icon| {
        state.set_instance_icon(request(SetInstanceIconPayload {
            instance_id: created.id,
            icon,
        }))
    };
    let art = set(IconChoice::Art {
        key: "creeper".into(),
        ground: "#5FAE57".into(),
    })
    .unwrap();
    assert_eq!(
        art.icon,
        Some(InstanceIcon::Art {
            key: "creeper".into(),
            ground: "#5fae57".into()
        })
    );
    for bad in [
        IconChoice::Art {
            key: "../x".into(),
            ground: "#000000".into(),
        },
        IconChoice::Art {
            key: "tnt".into(),
            ground: "red;x".into(),
        },
        IconChoice::Picture {
            png: "PHN2Zz4=".into(),
        },
    ] {
        assert_eq!(set(bad).unwrap_err().code, ErrorCode::InvalidInput);
    }
    assert_eq!(state.instance(created.id).unwrap().icon, art.icon);

    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, 32, 32);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[200; 32 * 32 * 4]).unwrap();
    writer.finish().unwrap();
    let own = set(IconChoice::Picture {
        png: base64::engine::general_purpose::STANDARD.encode(&png),
    })
    .unwrap();
    assert!(matches!(own.icon, Some(InstanceIcon::Picture { .. })));
    let extras = state.instance_icon_extras();
    assert_eq!(extras.len(), 1);
    assert!(
        extras[0]
            .picture
            .as_deref()
            .unwrap()
            .starts_with("data:image/png;base64,")
    );
    assert_eq!(extras[0].pack, None);

    assert_eq!(set(IconChoice::Auto).unwrap().icon, None);
    assert!(state.instance_icon_extras().is_empty());
    let kept = DataRoot::new(dir.path().to_path_buf())
        .unwrap()
        .instance_dir(created.id)
        .join(crate::icons::PICTURE_FILE);
    assert!(!kept.exists());
}

#[test]
fn a_renamed_installation_held_beside_other_work_is_still_busy() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let first = create(&state, "First", "1.21.1").unwrap().id;
    let second = create(&state, "Second", "1.21.1").unwrap().id;
    let hold = |id| state.activity().hold_instance(OperationKind::Backup, id);
    let _both = (hold(first).unwrap(), hold(second).unwrap());
    let rename = RenameInstancePayload {
        instance_id: second,
        display_name: "Third".into(),
    };
    assert!(state.rename_instance(request(rename)).unwrap().busy);
}

#[test]
fn installations_are_renamed_also_while_busy() {
    let dir = tempfile::tempdir().unwrap();
    let id = {
        let state = state_at(dir.path(), RecordingSink::default());
        let created = create(&state, "Old name", "1.21.1").unwrap();
        let _permit = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(created.id), "run-1")
            .unwrap();
        let renamed = state
            .rename_instance(request(RenameInstancePayload {
                instance_id: created.id,
                display_name: "  Survival with friends ".into(),
            }))
            .unwrap();
        assert_eq!(renamed.display_name, "Survival with friends");
        assert!(renamed.busy);
        for bad in ["   ", "a\u{0007}b", &"x".repeat(200)] {
            let error = state
                .rename_instance(request(RenameInstancePayload {
                    instance_id: created.id,
                    display_name: bad.into(),
                }))
                .unwrap_err();
            assert_eq!(error.code, ErrorCode::InvalidInput, "{bad:?}");
        }
        created.id
    };
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(
        state.instance(id).unwrap().display_name,
        "Survival with friends"
    );
}

#[test]
fn busy_instance_cannot_be_reconfigured() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Busy", "1.21.1").unwrap();
    let _permit = state
        .activity()
        .try_acquire(OperationKind::Install, Some(created.id), "op-1")
        .unwrap();
    assert!(state.snapshot().instances[0].busy);
    let change = |fullscreen: Option<bool>, launcher_skins: Option<bool>| {
        state.update_instance_settings(request(UpdateInstanceSettingsPayload {
            liteloader: None,
            instance_id: created.id,
            max_heap_mib: created.max_heap_mib,
            memory_auto: None,
            resolution: created.resolution,
            fullscreen,
            game_arguments: None,
            launcher_skins,
            own_game_settings: None,
            graphics: None,
            open_console: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: None,
        }))
    };
    let error = change(Some(!created.fullscreen), None).unwrap_err();
    assert_eq!(error.code, ErrorCode::InstanceBusy);
    assert_eq!(
        state.snapshot().active_operation.unwrap().operation_id,
        "op-1"
    );
    // The launcher's mod alone may change: it acts from the next start.
    let changed = change(None, Some(!created.launcher_skins)).unwrap();
    assert_eq!(changed.launcher_skins, !created.launcher_skins);
    assert_eq!(
        change(Some(!created.fullscreen), Some(created.launcher_skins))
            .unwrap_err()
            .code,
        ErrorCode::InstanceBusy
    );
}

#[test]
fn snapshot_exposes_no_secret_fields() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    create(&state, "A", "1.21.1").unwrap();
    let json = serde_json::to_value(state.snapshot()).unwrap();
    fn walk(value: &serde_json::Value, path: &str) {
        match value {
            serde_json::Value::Object(map) => {
                for (key, child) in map {
                    // "notoken" names the profiles that have no token.
                    let lower = key.to_ascii_lowercase().replace("notoken", "");
                    for forbidden in [
                        "token", "secret", "password", "verifier", "refresh", "vault",
                    ] {
                        assert!(!lower.contains(forbidden), "{path}.{key}");
                    }
                    walk(child, &format!("{path}.{key}"));
                }
            }
            serde_json::Value::Array(items) => {
                for item in items {
                    walk(item, path);
                }
            }
            _ => {}
        }
    }
    walk(&json, "snapshot");
    assert_eq!(json["apiSchemaVersion"], 1);
    assert_eq!(json["account"]["loginState"], "signed_out");
    assert_eq!(json["account"]["accounts"], serde_json::json!([]));
}

#[test]
fn malformed_payloads_are_rejected_by_deserialization() {
    let unknown_field = serde_json::json!({
        "requestId": "r1",
        "payload": {"displayName": "x", "versionId": "1.21.1", "path": "/etc"}
    });
    assert!(
        serde_json::from_value::<MutationRequest<CreateInstancePayload>>(unknown_field).is_err()
    );
    let traversal_id = serde_json::json!({
        "requestId": "r2",
        "payload": {"instanceId": "../../x", "maxHeapMib": 2048,
                    "resolution": {"width": 1280, "height": 720}}
    });
    assert!(
        serde_json::from_value::<MutationRequest<UpdateInstanceSettingsPayload>>(traversal_id)
            .is_err()
    );
}

#[test]
fn notoken_profiles_defaults_and_installation_choices() {
    let dir = tempfile::tempdir().unwrap();
    let (alex, id) = {
        let state = state_at(dir.path(), RecordingSink::default());
        let instance = create(&state, "A", "1.21.1").unwrap().id;
        assert_eq!(
            state.profile_for(instance),
            None,
            "nobody: the built-in demo player"
        );
        let add = |name: &str| {
            state.add_notoken_profile(request(AddNoTokenProfilePayload { name: name.into() }))
        };
        let alex = add(" Alex ").unwrap();
        assert_eq!(alex.name, "Alex");
        for bad in ["alex", "a", "Has space", "Jürgen"] {
            assert_eq!(add(bad).unwrap_err().code, ErrorCode::InvalidInput, "{bad}");
        }
        let steve = add("Steve").unwrap();
        let account = state.account();
        assert_eq!(account.notoken_profiles.len(), 2);
        let alex_ref = ProfileRef::NoToken {
            id: alex.id.clone(),
        };
        let steve_ref = ProfileRef::NoToken {
            id: steve.id.clone(),
        };
        assert_eq!(
            account.default_profile,
            Some(alex_ref.clone()),
            "the first is the default"
        );
        assert_eq!(state.profile_for(instance), Some(alex_ref.clone()));

        // An installation can name another profile, even while it is busy.
        let _permit = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(instance), "run-1")
            .unwrap();
        let chosen = state
            .set_instance_profile(request(SetInstanceProfilePayload {
                instance_id: instance,
                profile: Some(steve_ref.clone()),
            }))
            .unwrap();
        assert_eq!(chosen.profile, Some(steve_ref.clone()));
        assert_eq!(state.profile_for(instance), Some(steve_ref.clone()));
        assert_eq!(
            state
                .set_instance_profile(request(SetInstanceProfilePayload {
                    instance_id: instance,
                    profile: Some(ProfileRef::Microsoft {
                        id: "nobody".into()
                    }),
                }))
                .unwrap_err()
                .code,
            ErrorCode::InvalidInput
        );

        // Removing its profile sends the installation back to the default.
        state
            .remove_notoken_profile(request(ProfileIdPayload {
                profile_id: steve.id.clone(),
            }))
            .unwrap();
        assert_eq!(state.profile_for(instance), Some(alex_ref.clone()));
        state
            .set_default_profile(request(SetDefaultProfilePayload { profile: None }))
            .unwrap();
        assert_eq!(state.profile_for(instance), None);
        state
            .set_default_profile(request(SetDefaultProfilePayload {
                profile: Some(alex_ref),
            }))
            .unwrap();
        (alex, instance)
    };
    // Everything survives a restart; the name is what a demo launch plays as.
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(
        state.profile_for(id),
        Some(ProfileRef::NoToken {
            id: alex.id.clone()
        })
    );
    assert_eq!(state.notoken_name(&alex.id).as_deref(), Some("Alex"));
}

#[test]
fn loader_version_changes_and_asks_for_an_install() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let fabric = state
        .create_instance(request(CreateInstancePayload {
            liteloader: false,
            display_name: "Fabric".into(),
            version_id: "1.21.1".into(),
            loader: Some(crate::loader::LoaderChoice {
                kind: crate::loader::LoaderKind::Fabric,
                version: "0.16.14".into(),
            }),
        }))
        .unwrap();
    // As after an install.
    state
        .mutate("test_ready", request(()), |data, store, (), changes| {
            let mut ready = data.instances[&fabric.id].clone();
            ready.health = InstallationHealth::Ready;
            store.save_instance(&ready)?;
            data.instances.insert(fabric.id, ready);
            changes.push(Change::Instance(fabric.id));
            Ok(())
        })
        .unwrap();
    let set = |id, version: &str| {
        state.set_instance_loader(request(SetInstanceLoaderPayload {
            instance_id: id,
            version: version.into(),
            without_copy: false,
            kind: None,
        }))
    };

    // The same version changes nothing.
    assert_eq!(
        set(fabric.id, "0.16.14").unwrap().health,
        InstallationHealth::Ready
    );
    assert_eq!(
        set(fabric.id, "../evil").unwrap_err().code,
        ErrorCode::InvalidInput
    );
    {
        let _permit = state
            .activity()
            .try_acquire(OperationKind::Launch, Some(fabric.id), "run-1")
            .unwrap();
        assert_eq!(
            set(fabric.id, "0.17.2").unwrap_err().code,
            ErrorCode::InstanceBusy
        );
    }
    let changed = set(fabric.id, "0.17.2").unwrap();
    let loader = changed.loader.unwrap();
    assert_eq!(loader.kind, crate::loader::LoaderKind::Fabric);
    assert_eq!(loader.version, "0.17.2");
    assert_eq!(changed.health, InstallationHealth::NotInstalled);

    let vanilla = create(&state, "Vanilla", "1.21.1").unwrap();
    assert_eq!(
        set(vanilla.id, "0.17.2").unwrap_err().code,
        ErrorCode::InvalidInput
    );

    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(
        state.instance(fabric.id).unwrap().loader.unwrap().version,
        "0.17.2"
    );
}

#[test]
fn fullscreen_and_game_arguments_are_saved_and_new_installations_take_the_default() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let first = create(&state, "Windowed", "1.21.1").unwrap();
    assert!(!first.fullscreen);
    assert_eq!(first.game_arguments, "");
    let update = |fullscreen, arguments: Option<&str>| {
        state.update_instance_settings(request(UpdateInstanceSettingsPayload {
            liteloader: None,
            instance_id: first.id,
            max_heap_mib: 4096,
            memory_auto: None,
            resolution: Resolution::default(),
            fullscreen,
            game_arguments: arguments.map(str::to_owned),
            launcher_skins: None,
            own_game_settings: None,
            graphics: None,
            open_console: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: None,
        }))
    };
    let saved = update(Some(true), Some("  --quickPlaySingleplayer \"My World\" ")).unwrap();
    assert!(saved.fullscreen);
    assert_eq!(saved.game_arguments, "--quickPlaySingleplayer \"My World\"");
    // Omitted fields stay.
    let kept = update(None, None).unwrap();
    assert!(kept.fullscreen);
    assert_eq!(kept.game_arguments, "--quickPlaySingleplayer \"My World\"");
    assert_eq!(
        update(None, Some("--username Notch")).unwrap_err().code,
        ErrorCode::InvalidInput
    );

    state
        .set_app_settings(request(SettingsPatch {
            default_fullscreen: Some(true),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert!(state.settings().default_fullscreen);
    assert!(create(&state, "Fullscreen", "1.21.1").unwrap().fullscreen);
}

#[test]
fn launcher_skins_is_on_for_new_installations_and_saved_when_changed() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Skins", "1.21.1").unwrap();
    assert!(created.launcher_skins);
    let update = |skins| {
        state.update_instance_settings(request(UpdateInstanceSettingsPayload {
            liteloader: None,
            instance_id: created.id,
            max_heap_mib: 4096,
            memory_auto: None,
            resolution: Resolution::default(),
            fullscreen: None,
            game_arguments: None,
            launcher_skins: skins,
            own_game_settings: None,
            graphics: None,
            open_console: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: None,
        }))
    };
    assert!(!update(Some(false)).unwrap().launcher_skins);
    // Omitted, it stays as it was.
    assert!(!update(None).unwrap().launcher_skins);
    let stored =
        std::fs::read_to_string(state.data_root().unwrap().instance_file(created.id)).unwrap();
    assert!(stored.contains("\"launcherSkins\": false"), "{stored}");
    assert!(update(Some(true)).unwrap().launcher_skins);
}

#[test]
fn new_installations_get_the_memory_their_kind_needs_unless_a_default_is_fixed() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let fabric = |name: &str| {
        state
            .create_instance(request(CreateInstancePayload {
                liteloader: false,
                display_name: name.into(),
                version_id: "1.20.1".into(),
                loader: Some(crate::loader::LoaderChoice {
                    kind: crate::loader::LoaderKind::Fabric,
                    version: "0.16.14".into(),
                }),
            }))
            .unwrap()
    };
    assert_eq!(create(&state, "Old", "1.8.9").unwrap().max_heap_mib, 2048);
    let modded = fabric("Modded");
    assert_eq!(modded.max_heap_mib, 4096);

    // The installation's recommendation counts its mods.
    let mods = state.data_root().unwrap().game_dir(modded.id).join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    for i in 0..151 {
        std::fs::write(mods.join(format!("mod{i}.jar")), "").unwrap();
    }
    std::fs::write(mods.join("notes.txt"), "").unwrap();
    let recommended = state.recommend_memory_for(modded.id).unwrap();
    assert_eq!(recommended.mib, 8192);
    assert_eq!(
        recommended.workload,
        validation::Workload::Modded { mods: 151 }
    );
    assert_eq!(
        state.recommend_memory("1.21.1", false, 0).unwrap().mib,
        3072
    );

    // A fixed default wins; 0 goes back to the recommendation.
    let patch = |mib| {
        state.set_app_settings(request(SettingsPatch {
            default_max_heap_mib: Some(mib),
            ..SettingsPatch::default()
        }))
    };
    patch(5120).unwrap();
    assert_eq!(
        create(&state, "Fixed", "1.21.1").unwrap().max_heap_mib,
        5120
    );
    patch(0).unwrap();
    assert_eq!(state.settings().default_max_heap_mib, None);
    assert_eq!(fabric("Again").max_heap_mib, 4096);
}

#[test]
fn the_memory_is_chosen_before_each_launch_until_the_player_sets_it() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = state
        .create_instance(request(CreateInstancePayload {
            liteloader: false,
            display_name: "Pack".into(),
            version_id: "1.20.1".into(),
            loader: Some(crate::loader::LoaderChoice {
                kind: crate::loader::LoaderKind::Fabric,
                version: "0.16.14".into(),
            }),
        }))
        .unwrap();
    assert!(created.memory_auto, "new installations choose it");
    let instance = || state.instance(created.id).unwrap();
    assert_eq!(state.heap_for_launch(&instance()), 4096);
    // Mods added later: the next launch gets more, without a setting.
    let mods = state.data_root().unwrap().game_dir(created.id).join("mods");
    std::fs::create_dir_all(&mods).unwrap();
    for i in 0..60 {
        std::fs::write(mods.join(format!("mod{i}.jar")), "").unwrap();
    }
    assert_eq!(state.heap_for_launch(&instance()), 6144);
    let set = |mib, auto| {
        state.update_instance_settings(request(UpdateInstanceSettingsPayload {
            liteloader: None,
            instance_id: created.id,
            max_heap_mib: mib,
            resolution: Resolution::default(),
            memory_auto: auto,
            fullscreen: None,
            game_arguments: None,
            launcher_skins: None,
            own_game_settings: None,
            graphics: None,
            open_console: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: None,
        }))
    };
    // A number of its own (a crash fix, the settings) turns the choice off.
    assert!(!set(5000, Some(false)).unwrap().memory_auto);
    assert_eq!(state.heap_for_launch(&instance()), 5000);
    // Left out: unchanged.
    assert!(!set(5100, None).unwrap().memory_auto);
    assert_eq!(state.heap_for_launch(&instance()), 5100);
    assert!(set(5100, Some(true)).unwrap().memory_auto);
    assert_eq!(state.heap_for_launch(&instance()), 6144);
    // Still checked against this computer even when chosen.
    assert!(set(1, Some(true)).is_err());

    // Installations from before it keep their number.
    let mut old: serde_json::Value = serde_json::to_value(instance()).unwrap();
    old.as_object_mut().unwrap().remove("memoryAuto");
    let old: InstanceFile = serde_json::from_value(old).unwrap();
    assert!(!old.memory_auto);
    // A fixed default for new installations means a fixed number.
    state
        .set_app_settings(request(SettingsPatch {
            default_max_heap_mib: Some(3000),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert!(!create(&state, "Fixed", "1.21.1").unwrap().memory_auto);
}

#[test]
fn offline_in_the_full_game_needs_an_owner_while_the_check_is_on() {
    assert!(!super::offline_allowed(true, false));
    assert!(super::offline_allowed(true, true));
    assert!(super::offline_allowed(false, false));
}

#[test]
fn fabric_the_gamepad_put_into_a_room_without_mods_stays() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let room = "6f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b";
    let made = state
        .room_instance(room, "Our world", "1.21.1", None, 0)
        .unwrap();
    let fabric = crate::loader::LoaderChoice {
        kind: crate::loader::LoaderKind::Fabric,
        version: "0.17.2".into(),
    };
    state
        .update_instance(made.id, |i| {
            i.loader = Some(fabric.clone());
            i.health = InstallationHealth::Ready;
            i.gamepad = Some(crate::gamepad::GamepadRecord {
                since: chrono::Utc::now(),
                part: "controlify".into(),
                there: false,
                mods: Vec::new(),
                loader_added: true,
            });
        })
        .unwrap();
    let again = state
        .room_instance(room, "Our world", "1.21.1", None, 0)
        .unwrap();
    assert_eq!(again.loader.as_ref(), Some(&fabric));
    assert_eq!(again.health, InstallationHealth::Ready);
    // Another Minecraft: the installation follows the room, without the loader.
    let moved = state
        .room_instance(room, "Our world", "1.21.4", None, 0)
        .unwrap();
    assert!(moved.loader.is_none());
}

#[test]
fn a_room_gets_one_installation_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let mine = create(&state, "Mine", "1.21.1").unwrap();
    let room = "6f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b";
    let first = state
        .room_instance(room, "Our world", "1.21.1", None, 0)
        .unwrap();
    assert_ne!(first.id, mine.id, "the player's own is not used");
    assert_eq!(first.world_room.as_deref(), Some(room));
    // While its world is open here, its game keeps to its share of the memory.
    let usual = state.heap_for_launch(&first);
    let limit = state.limit_room_heap(Some(room), usual - 256);
    assert_eq!(state.heap_for_launch(&first), usual - 256);
    // Beside it a game in a friend's world: whatever installation plays there.
    let guest = state.limit_room_heap(None, usual - 512);
    assert_eq!(state.heap_for_launch(&first), usual - 512);
    assert!(state.heap_for_launch(&state.instance(mine.id).unwrap()) <= usual - 512);
    drop(guest);
    assert_eq!(state.heap_for_launch(&first), usual - 256);
    drop(limit);
    assert_eq!(state.heap_for_launch(&first), usual);
    let other = state.limit_room_heap(Some("another"), 1);
    assert_eq!(state.heap_for_launch(&first), usual);
    drop(other);
    assert_eq!(first.display_name, "Our world");
    let again = state
        .room_instance(room, "Renamed", "1.21.1", None, 0)
        .unwrap();
    assert_eq!(again.id, first.id, "joining twice reuses it");
    // The host's world moved to another Minecraft version: the installation follows.
    let moved = state.room_instance(room, "x", "1.21.4", None, 0).unwrap();
    assert_eq!(moved.id, first.id);
    assert_eq!(moved.version_id, "1.21.4");
    assert_eq!(moved.health, InstallationHealth::NotInstalled);
    assert!(state.room_instance(room, "x", "../1.21", None, 0).is_err());
    assert_eq!(state.instance(first.id).unwrap().version_id, "1.21.4");
    let other = state
        .room_instance(
            "7f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b",
            "\n",
            "1.21.1",
            None,
            0,
        )
        .unwrap();
    assert_ne!(other.id, first.id);
    assert_eq!(other.display_name, "World with friends");
    // A world with mods: the installation runs its loader, and only it.
    let fabric = crate::loader::LoaderChoice {
        kind: crate::loader::LoaderKind::Fabric,
        version: "0.17.2".into(),
    };
    let modded_room = "8f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b";
    let modded = state
        .room_instance(modded_room, "Mods", "1.21.1", Some(fabric.clone()), 12)
        .unwrap();
    assert_eq!(modded.loader.as_ref(), Some(&fabric));
    // The host updated the loader, then opened the world without mods: the guest's
    // installation follows, and needs an install.
    let newer = crate::loader::LoaderChoice {
        kind: crate::loader::LoaderKind::Fabric,
        version: "0.18.1".into(),
    };
    for loader in [Some(newer), None, Some(fabric)] {
        let followed = state
            .room_instance(modded_room, "Mods", "1.21.1", loader.clone(), 12)
            .unwrap();
        assert_eq!(followed.id, modded.id);
        assert_eq!(followed.loader, loader);
        assert_eq!(followed.health, InstallationHealth::NotInstalled);
        assert_eq!(state.instance(modded.id).unwrap().loader, loader);
    }
    for junk in ["", "../x", "6F1D3B8E-2C4A-4F7E-9B1A-0C2D3E4F5A6B"] {
        assert!(state.room_instance(junk, "x", "1.21.1", None, 0).is_err());
    }
    // It survives a restart as a room installation.
    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(
        state.instance(first.id).unwrap().world_room.as_deref(),
        Some(room)
    );
}

pub(crate) fn game_run(run_id: &str, started_at: chrono::DateTime<Utc>) -> RunSummary {
    RunSummary {
        run_id: run_id.into(),
        kind: RunKind::Game,
        instance_id: Some(InstanceId::generate()),
        state: RunState::Preflight,
        started_at,
        ended_at: None,
        exit_code: None,
        duration_ms: None,
        drain_timed_out: false,
        output_tail: vec!["[Render thread/INFO]: Connecting to play.example, 25565".into()],
        output_lines_dropped: 0,
        error: None,
        logging_degraded: false,
        signal: None,
        diagnosis: None,
        server: Some("play.example:25565".into()),
        thread_snapshot: false,
        probe: None,
        running_command: false,
        stop_overdue: false,
        untrusted: false,
        graphics_retry: false,
        graphics_restarted: false,
        window_retry: false,
        window_restarted: false,
        mac_window_ahead: false,
        drew: None,
        window_opened: false,
        startup: None,
    }
}

#[test]
fn a_game_run_counts_from_when_the_game_first_ran() {
    use std::time::{Duration, Instant};
    const MINUTE: Duration = Duration::from_secs(60);
    // Far enough from the steady clock's start that a survivor's age fits before it.
    let launch = Instant::now() + 60 * MINUTE;
    let wall = Utc::now();
    let mut run = game_run("1b2c3d4e-0000-4000-8000-000000000001", wall);
    let mark = GameMark::begin(&run, launch, wall).unwrap();
    // Starting: no time yet, and no time key in what the window gets.
    assert_eq!(
        serde_json::to_value(mark.at(launch + MINUTE)).unwrap(),
        serde_json::json!({ "state": "preflight" })
    );
    // The time counts from the spawn, not from the checks before it.
    let spawn = launch + 2 * MINUTE;
    run.state = RunState::Running;
    let mark = GameMark::update(Some(mark), &run, spawn).unwrap();
    let at = mark.at(spawn + 42 * MINUTE);
    assert_eq!(
        at,
        GameRun {
            state: RunState::Running,
            running_ms: Some(2_520_000),
            probe: false,
            stop_overdue: false,
        }
    );
    // Only the state and the time: no server, ids or output.
    assert_eq!(
        serde_json::to_value(at).unwrap(),
        serde_json::json!({ "state": "running", "runningMs": 2_520_000 })
    );
    // Later changes keep the start; stopping still counts.
    let mark = GameMark::update(Some(mark), &run, spawn + 5 * MINUTE).unwrap();
    run.state = RunState::Stopping;
    let mark = GameMark::update(Some(mark), &run, spawn + 6 * MINUTE).unwrap();
    assert_eq!(
        mark.at(spawn + 10 * MINUTE),
        GameRun {
            state: RunState::Stopping,
            running_ms: Some(600_000),
            probe: false,
            stop_overdue: false,
        }
    );
    // A steady clock: asked before its start, no time has passed.
    assert_eq!(mark.at(spawn - MINUTE).running_ms, Some(0));
    for state in [
        RunState::Exited,
        RunState::Failed,
        RunState::Cancelled,
        RunState::Stopped,
    ] {
        run.state = state;
        assert_eq!(GameMark::update(Some(mark), &run, spawn), None, "{state:?}");
        assert_eq!(GameMark::begin(&run, spawn, wall), None, "{state:?}");
    }
    // The lifecycle check's child is not a game.
    run.state = RunState::Running;
    run.kind = RunKind::LifecycleTest;
    assert_eq!(GameMark::begin(&run, spawn, wall), None);
    assert_eq!(GameMark::update(Some(mark), &run, spawn), None);
}

#[test]
fn a_game_found_after_a_restart_counts_from_its_start_on_record() {
    use std::time::{Duration, Instant};
    let now = Instant::now() + Duration::from_secs(3600);
    let wall = Utc::now();
    let mut run = game_run(
        "1b2c3d4e-0000-4000-8000-000000000004",
        wall - chrono::Duration::minutes(10),
    );
    run.state = RunState::Running;
    let mark = GameMark::begin(&run, now, wall).unwrap();
    assert_eq!(mark.at(now).running_ms, Some(600_000));
    // A start on record after the clock's now says nothing true: no time is shown,
    // and none appears later.
    run.started_at = wall + chrono::Duration::minutes(10);
    let mark = GameMark::begin(&run, now, wall).unwrap();
    assert_eq!(mark.at(now).running_ms, None);
    let mark = GameMark::update(Some(mark), &run, now).unwrap();
    assert_eq!(mark.at(now + Duration::from_secs(60)).running_ms, None);
}

#[test]
fn the_console_sees_the_current_game_until_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let page = state.read_console(0);
    assert_eq!(page.run, None);
    let json = serde_json::to_value(&page).unwrap();
    assert!(json.get("run").is_none(), "{json}");
    assert!(json.get("entries").is_some() && json.get("lastSeq").is_some());

    let id = "1b2c3d4e-0000-4000-8000-000000000002";
    state.begin_run(game_run(id, Utc::now() - chrono::Duration::minutes(5)));
    let page = state.read_console(0);
    assert_eq!(
        page.run,
        Some(GameRun {
            state: RunState::Preflight,
            running_ms: None,
            probe: false,
            stop_overdue: false,
        })
    );
    // The journal still comes with it, and nothing of the run but its state.
    assert!(
        page.page
            .entries
            .iter()
            .any(|e| e.text.starts_with("Run 1b2c3d4e"))
    );
    let json = serde_json::to_value(&page).unwrap();
    assert_eq!(json["run"], serde_json::json!({ "state": "preflight" }));
    assert!(!json.to_string().contains("play.example"), "{json}");

    // Another run's update changes nothing.
    let other = "1b2c3d4e-0000-4000-8000-00000000ffff";
    state.update_run(other, |run| run.state = RunState::Running);
    assert_eq!(
        state.read_console(0).run.map(|r| r.state),
        Some(RunState::Preflight)
    );
    // The time counts from the spawn: the five minutes of checks are not in it.
    state.update_run(id, |run| run.state = RunState::Running);
    let run = state.read_console(0).run.unwrap();
    assert_eq!(run.state, RunState::Running);
    assert!(run.running_ms.unwrap() < 60_000, "{run:?}");
    // A later read starts where the last one stopped and still carries the run.
    let after = state.read_console(0).page.last_seq;
    let page = state.read_console(after);
    assert!(page.page.entries.is_empty());
    assert_eq!(page.run.map(|r| r.state), Some(RunState::Running));

    // Another run's end leaves this game shown.
    state.finish_run(other, |run| run.state = RunState::Exited);
    assert_eq!(
        state.read_console(0).run.map(|r| r.state),
        Some(RunState::Running)
    );
    state.finish_run(id, |run| {
        run.state = RunState::Exited;
        run.ended_at = Some(Utc::now());
    });
    assert_eq!(state.read_console(0).run, None);
    assert_eq!(state.current_run(), None);
}

#[test]
fn the_console_never_waits_on_a_store_write() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    state.begin_run(game_run("1b2c3d4e-0000-4000-8000-000000000003", Utc::now()));
    std::thread::scope(|scope| {
        // What a slow store write looks like from outside: the state held.
        let held = state.lock();
        let (sent, read) = std::sync::mpsc::channel();
        let state = &state;
        scope.spawn(move || sent.send(state.read_console(0)).unwrap());
        let page = read.recv_timeout(std::time::Duration::from_secs(10));
        drop(held);
        assert_eq!(
            page.expect("the console read waited").run.map(|r| r.state),
            Some(RunState::Preflight)
        );
    });
}

#[test]
fn the_java_a_crash_fix_chooses_is_checked_and_kept() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Mods", "1.21.1").unwrap();
    let use_java = |major: Option<u16>| {
        state.use_launcher_java(request(dto::UseLauncherJavaPayload {
            instance_id: created.id,
            major,
        }))
    };
    // Not installed: there is no version's own Java to go past yet.
    assert!(use_java(Some(25)).is_err());
    let instance = state.instance(created.id).unwrap();
    let root = state.data_root().unwrap();
    crate::storage::document::save(
        &root.install_lock(created.id),
        &crate::storage::reconcile::tests::lock_for(&instance),
        None,
    )
    .unwrap();
    // The version asks for Java 21.
    assert_eq!(use_java(Some(25)).unwrap().java_major, Some(25));
    assert_eq!(state.instance(created.id).unwrap().java_major, Some(25));
    // Not newer than the version's own: the version's own.
    assert_eq!(use_java(Some(21)).unwrap().java_major, None);
    assert_eq!(use_java(Some(8)).unwrap().java_major, None);
    assert_eq!(use_java(Some(0)).unwrap().java_major, None);
    // Only a Java the launcher has.
    for junk in [22, 26, 999, u16::MAX] {
        assert!(use_java(Some(junk)).is_err(), "{junk}");
    }
    assert_eq!(use_java(Some(25)).unwrap().java_major, Some(25));
    assert_eq!(use_java(None).unwrap().java_major, None);
}

#[test]
fn compatibility_mode_is_the_players_switch() {
    use crate::compat::{Driver, Record};
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Old card", "1.21.1").unwrap();
    let set = |compat: Option<bool>| {
        state
            .update_instance_settings(request(UpdateInstanceSettingsPayload {
                instance_id: created.id,
                max_heap_mib: created.max_heap_mib,
                memory_auto: None,
                resolution: created.resolution,
                fullscreen: None,
                game_arguments: None,
                launcher_skins: None,
                liteloader: None,
                open_console: None,
                own_game_settings: None,
                graphics: None,
                compat,
                zink: None,
                phone_renderer: None,
                retina: None,
                phone_resolution: None,
                sandbox: None,
                offline: None,
            }))
            .unwrap()
    };
    let shown = |summary: &InstanceSummary| summary.compat;
    if !crate::compat::OFFERED {
        assert_eq!(shown(&set(Some(true))), None);
        return;
    }
    assert_eq!(shown(&created), Some(Record::default()));
    assert_eq!(shown(&set(Some(true))), Some(Record::turned_on()));
    // LLVMpipe after a failed Direct3D 12 stays through a save that leaves it on.
    state
        .update_instance(created.id, |i| i.compat.driver = Driver::Software)
        .unwrap();
    assert_eq!(shown(&set(None)).unwrap().driver, Driver::Software);
    assert_eq!(shown(&set(Some(true))).unwrap().driver, Driver::Software);
    // Off forgets it all but that the player chose; on again starts from the fast driver.
    assert_eq!(shown(&set(Some(false))), Some(Record::turned_off()));
    assert_eq!(shown(&set(Some(true))), Some(Record::turned_on()));
}

#[test]
fn the_phone_resolution_is_kept_per_installation_and_junk_never_reaches_it() {
    use crate::phone_resolution::PhoneResolution;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Phone", "1.21.1").unwrap();
    assert_eq!(created.phone_resolution, PhoneResolution::Auto);
    let set = |phone_resolution: Option<PhoneResolution>| {
        state
            .update_instance_settings(request(UpdateInstanceSettingsPayload {
                instance_id: created.id,
                max_heap_mib: created.max_heap_mib,
                memory_auto: None,
                resolution: created.resolution,
                fullscreen: None,
                game_arguments: None,
                launcher_skins: None,
                liteloader: None,
                open_console: None,
                own_game_settings: None,
                graphics: None,
                compat: None,
                sandbox: None,
                offline: None,
                zink: None,
                phone_renderer: None,
                retina: None,
                phone_resolution,
            }))
            .unwrap()
            .phone_resolution
    };
    assert_eq!(
        set(Some(PhoneResolution::Percent(70))),
        PhoneResolution::Percent(70)
    );
    assert_eq!(set(None), PhoneResolution::Percent(70));
    assert_eq!(
        state.instance(created.id).unwrap().phone_resolution,
        PhoneResolution::Percent(70)
    );
    assert_eq!(set(Some(PhoneResolution::Auto)), PhoneResolution::Auto);
    // The interface's request with a value the setting does not take is refused whole.
    let id = created.id.to_string();
    for junk in [
        serde_json::json!(45),
        serde_json::json!(72),
        serde_json::json!(101),
        serde_json::json!("50"),
        serde_json::json!(-50),
        serde_json::json!(0.75),
    ] {
        let payload = serde_json::json!({
            "instanceId": id,
            "maxHeapMib": created.max_heap_mib,
            "resolution": created.resolution,
            "phoneResolution": junk,
        });
        assert!(
            serde_json::from_value::<UpdateInstanceSettingsPayload>(payload).is_err(),
            "{junk}"
        );
    }
}

#[test]
fn shared_settings_reach_installations_until_they_have_their_own() {
    use crate::state::shared::SharedSetting;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let follows = create(&state, "Follows", "1.21.1").unwrap();
    let own = create(&state, "Own", "1.21.1").unwrap();
    assert_eq!(follows.shared, crate::storage::models::SharedSettings::ALL);
    let window = Resolution {
        width: 1600,
        height: 900,
    };
    let saved = state
        .update_instance_settings(request(UpdateInstanceSettingsPayload {
            liteloader: None,
            instance_id: own.id,
            max_heap_mib: 4096,
            memory_auto: Some(false),
            resolution: window,
            fullscreen: None,
            game_arguments: None,
            launcher_skins: None,
            own_game_settings: None,
            graphics: None,
            open_console: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: None,
        }))
        .unwrap();
    assert!(!saved.shared.memory && !saved.shared.resolution && saved.shared.fullscreen);

    state
        .set_app_settings(request(SettingsPatch {
            default_max_heap_mib: Some(6144),
            default_resolution: Some(Resolution {
                width: 1920,
                height: 1080,
            }),
            default_fullscreen: Some(true),
            ..SettingsPatch::default()
        }))
        .unwrap();
    let find = |state: &AppState, id| {
        state
            .snapshot()
            .instances
            .into_iter()
            .find(|i| i.id == id)
            .unwrap()
    };
    let a = find(&state, follows.id);
    assert_eq!((a.memory_auto, a.max_heap_mib), (false, 6144));
    assert_eq!(a.resolution.width, 1920);
    assert!(a.fullscreen);
    let b = find(&state, own.id);
    assert_eq!((b.memory_auto, b.max_heap_mib), (false, 4096));
    assert_eq!(b.resolution, window);
    assert!(b.fullscreen, "its fullscreen was shared");
    drop(state);

    // The same after a restart, read from the files.
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(find(&state, follows.id).max_heap_mib, 6144);
    assert_eq!(find(&state, own.id).resolution, window);

    // "Make shared" leaves a busy installation as it is.
    let permit = state
        .activity()
        .try_acquire(OperationKind::Install, Some(own.id), "op-1")
        .unwrap();
    let done = state
        .make_instances_shared(request(MakeSharedPayload {
            setting: SharedSetting::Resolution,
        }))
        .unwrap();
    assert_eq!((done.changed, done.busy), (0, 1));
    assert_eq!(find(&state, own.id).resolution, window);
    drop(permit);
    let done = state
        .make_instances_shared(request(MakeSharedPayload {
            setting: SharedSetting::Resolution,
        }))
        .unwrap();
    assert_eq!((done.changed, done.busy), (1, 0));
    let b = find(&state, own.id);
    assert_eq!(b.resolution.width, 1920);
    assert!(b.shared.resolution && !b.shared.memory);
}

#[test]
fn the_shared_phone_resolution_reaches_new_and_shared_installations_and_refuses_junk() {
    use crate::phone_resolution::PhoneResolution;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let follows = create(&state, "Follows", "1.21.1").unwrap();
    let own = create(&state, "Own", "1.21.1").unwrap();
    let saved = state
        .update_instance_settings(request(UpdateInstanceSettingsPayload {
            liteloader: None,
            instance_id: own.id,
            max_heap_mib: own.max_heap_mib,
            memory_auto: None,
            resolution: own.resolution,
            fullscreen: None,
            game_arguments: None,
            launcher_skins: None,
            own_game_settings: None,
            graphics: None,
            open_console: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: Some(PhoneResolution::Percent(80)),
        }))
        .unwrap();
    assert!(!saved.shared.phone_resolution);
    let view = state
        .set_app_settings(request(SettingsPatch {
            default_phone_resolution: Some(PhoneResolution::Percent(55)),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert_eq!(view.default_phone_resolution, PhoneResolution::Percent(55));
    let find = |state: &AppState, id| {
        state
            .snapshot()
            .instances
            .into_iter()
            .find(|i| i.id == id)
            .unwrap()
    };
    assert_eq!(
        find(&state, follows.id).phone_resolution,
        PhoneResolution::Percent(55)
    );
    assert_eq!(
        find(&state, own.id).phone_resolution,
        PhoneResolution::Percent(80)
    );
    // A new installation starts with the shared one, and so after a restart.
    let new = create(&state, "New", "1.21.1").unwrap();
    assert_eq!(new.phone_resolution, PhoneResolution::Percent(55));
    drop(state);
    let state = state_at(dir.path(), RecordingSink::default());
    assert_eq!(
        find(&state, follows.id).phone_resolution,
        PhoneResolution::Percent(55)
    );
    // The interface's junk is refused whole.
    for junk in [
        serde_json::json!(45),
        serde_json::json!(57),
        serde_json::json!("55"),
        serde_json::json!(null),
        serde_json::json!({ "percent": 55 }),
    ] {
        let patch = serde_json::json!({ "defaultPhoneResolution": junk });
        assert!(
            serde_json::from_value::<SettingsPatch>(patch.clone()).is_err()
                || serde_json::from_value::<SettingsPatch>(patch)
                    .unwrap()
                    .default_phone_resolution
                    .is_none(),
            "{junk}"
        );
    }
    // settings.json with junk reads as "auto", never losing the settings.
    let mut file = serde_json::to_value(crate::storage::models::Settings::default()).unwrap();
    file["defaultPhoneResolution"] = serde_json::json!("everything");
    let read: crate::storage::models::Settings = serde_json::from_value(file).unwrap();
    assert_eq!(read.default_phone_resolution, PhoneResolution::Auto);
}

#[test]
fn a_file_from_before_shared_settings_keeps_its_values() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let made = create(&state, "Old", "1.21.1").unwrap();
    drop(state);
    // Written by a launcher from before no `shared`, its own window.
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let path = root.instance_file(made.id);
    let mut file: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    file.as_object_mut().unwrap().remove("shared");
    file["resolution"] = serde_json::json!({"width": 1024, "height": 768});
    std::fs::write(&path, serde_json::to_vec(&file).unwrap()).unwrap();

    let state = state_at(dir.path(), RecordingSink::default());
    let read = state.snapshot().instances.remove(0);
    assert_eq!(read.resolution.width, 1024);
    assert!(read.shared.memory && !read.shared.resolution && read.shared.fullscreen);
    let written: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert_eq!(written["shared"]["resolution"], false);
    // A launcher from before still reads the values in effect.
    assert_eq!(written["resolution"]["width"], 1024);
}

#[test]
fn liteloader_goes_next_to_forge_on_its_versions_only() {
    use crate::loader::{LoaderChoice, LoaderKind};
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let make = |version: &str, kind: LoaderKind| {
        state.create_instance(request(CreateInstancePayload {
            display_name: "Old".into(),
            version_id: version.into(),
            loader: Some(LoaderChoice {
                kind,
                version: format!("{version}-14.23.5.2860"),
            }),
            liteloader: true,
        }))
    };
    let made = make("1.12.2", LoaderKind::Forge).unwrap();
    assert_eq!(made.liteloader.as_deref(), Some("1.12.2-SNAPSHOT"));
    for (version, kind) in [
        ("1.12.2", LoaderKind::LegacyFabric),
        ("1.6.4", LoaderKind::Forge),
        ("1.20.1", LoaderKind::Forge),
    ] {
        assert_eq!(
            make(version, kind).unwrap_err().code,
            ErrorCode::InvalidInput
        );
    }

    let turn = |on: bool| {
        state.update_instance_settings(request(UpdateInstanceSettingsPayload {
            instance_id: made.id,
            max_heap_mib: made.max_heap_mib,
            memory_auto: None,
            resolution: made.resolution,
            fullscreen: None,
            game_arguments: None,
            launcher_skins: None,
            liteloader: Some(on),
            open_console: None,
            own_game_settings: None,
            graphics: None,
            compat: None,
            sandbox: None,
            offline: None,
            zink: None,
            phone_renderer: None,
            retina: None,
            phone_resolution: None,
        }))
    };
    assert_eq!(turn(false).unwrap().liteloader, None);
    assert_eq!(
        turn(true).unwrap().liteloader.as_deref(),
        Some("1.12.2-SNAPSHOT")
    );
}

#[test]
fn forge_and_cleanroom_trade_places_on_1_12_2_only() {
    use crate::loader::{LoaderChoice, LoaderKind};
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let make = |version: &str, kind: LoaderKind, loader: &str| {
        state
            .create_instance(request(CreateInstancePayload {
                display_name: "Old".into(),
                version_id: version.into(),
                loader: Some(LoaderChoice {
                    kind,
                    version: loader.into(),
                }),
                liteloader: kind == LoaderKind::Forge && version == "1.12.2",
            }))
            .unwrap()
    };
    let set = |id, version: &str, kind: Option<LoaderKind>| {
        state.set_instance_loader(request(SetInstanceLoaderPayload {
            instance_id: id,
            version: version.into(),
            without_copy: false,
            kind,
        }))
    };
    let forge = make("1.12.2", LoaderKind::Forge, "1.12.2-14.23.5.2860");
    assert!(forge.liteloader.is_some());
    let moved = set(forge.id, "0.7.14-alpha", Some(LoaderKind::Cleanroom)).unwrap();
    let loader = moved.loader.unwrap();
    assert_eq!(
        (loader.kind, loader.version.as_str()),
        (LoaderKind::Cleanroom, "0.7.14-alpha")
    );
    // LiteLoader goes next to Forge only.
    assert_eq!(moved.liteloader, None);
    let back = set(forge.id, "1.12.2-14.23.5.2860", Some(LoaderKind::Forge)).unwrap();
    assert_eq!(back.loader.unwrap().kind, LoaderKind::Forge);

    // Nothing else trades places: not Fabric, not on another game version.
    let fabric = make("1.12.2", LoaderKind::LegacyFabric, "0.16.14");
    let old = make("1.7.10", LoaderKind::Forge, "1.7.10-10.13.4.1614-1.7.10");
    for (id, kind) in [
        (fabric.id, LoaderKind::Cleanroom),
        (forge.id, LoaderKind::NeoForge),
        (forge.id, LoaderKind::LegacyFabric),
        (old.id, LoaderKind::Cleanroom),
    ] {
        assert_eq!(
            set(id, "0.7.14-alpha", Some(kind)).unwrap_err().code,
            ErrorCode::InvalidInput,
            "{kind:?}"
        );
    }
    // Naming its own loader is the plain version change.
    assert!(set(forge.id, "1.12.2-14.23.5.2859", Some(LoaderKind::Forge)).is_ok());
}

#[test]
fn forge_takes_lwjgl3ify_and_gives_it_back_on_1_7_10_only() {
    use crate::loader::{LoaderChoice, LoaderKind};
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let make = |version: &str, loader: &str| {
        state
            .create_instance(request(CreateInstancePayload {
                display_name: "GTNH".into(),
                version_id: version.into(),
                loader: Some(LoaderChoice {
                    kind: LoaderKind::Forge,
                    version: loader.into(),
                }),
                liteloader: true,
            }))
            .unwrap()
    };
    let set = |id, version: &str, kind: Option<LoaderKind>| {
        state.set_instance_loader(request(SetInstanceLoaderPayload {
            instance_id: id,
            version: version.into(),
            without_copy: false,
            kind,
        }))
    };
    let forge = make("1.7.10", "1.7.10-10.13.4.1614-1.7.10");
    assert!(forge.liteloader.is_some());
    let moved = set(forge.id, "3.1.0", Some(LoaderKind::Lwjgl3ify)).unwrap();
    let loader = moved.loader.unwrap();
    assert_eq!(
        (loader.kind, loader.version.as_str()),
        (LoaderKind::Lwjgl3ify, "3.1.0")
    );
    // LiteLoader does not run with lwjgl3ify.
    assert_eq!(moved.liteloader, None);
    let back = set(
        forge.id,
        "1.7.10-10.13.4.1614-1.7.10",
        Some(LoaderKind::Forge),
    )
    .unwrap();
    assert_eq!(back.loader.unwrap().kind, LoaderKind::Forge);
    // Not on another game, and not from lwjgl3ify to another loader.
    let newer = make("1.12.2", "1.12.2-14.23.5.2860");
    assert_eq!(
        set(newer.id, "3.1.0", Some(LoaderKind::Lwjgl3ify))
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );
    set(forge.id, "3.1.0", Some(LoaderKind::Lwjgl3ify)).unwrap();
    assert_eq!(
        set(forge.id, "0.7.14-alpha", Some(LoaderKind::Cleanroom))
            .unwrap_err()
            .code,
        ErrorCode::InvalidInput
    );
}

#[test]
fn the_shared_compatibility_mode_reaches_new_and_shared_installations() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let before = create(&state, "Before", "1.21.1").unwrap();
    let view = state
        .set_app_settings(request(SettingsPatch {
            default_compat: Some(true),
            ..SettingsPatch::default()
        }))
        .unwrap();
    let after = create(&state, "After", "1.21.1").unwrap();
    let on = |id| {
        state
            .snapshot()
            .instances
            .iter()
            .find(|i| i.id == id)
            .and_then(|i| i.compat)
            .is_some_and(|c| c.on)
    };
    if !crate::compat::OFFERED {
        assert_eq!(view.default_compat, None);
        assert!(!on(before.id) && !on(after.id));
        return;
    }
    assert_eq!(view.default_compat, Some(true));
    assert!(on(before.id), "a shared installation follows");
    assert!(on(after.id), "a new installation starts with it");
    state
        .set_app_settings(request(SettingsPatch {
            default_compat: Some(false),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert!(!on(before.id) && !on(after.id));
}

#[test]
fn a_resolution_set_in_the_game_stays_the_installations_own_unless_it_is_shared() {
    use crate::phone_resolution::PhoneResolution;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let one = create(&state, "One", "1.21.1").unwrap();
    let two = create(&state, "Two", "1.21.1").unwrap();
    let find = |state: &AppState, id| {
        state
            .snapshot()
            .instances
            .into_iter()
            .find(|i| i.id == id)
            .unwrap()
    };
    // The percent the game started at changes nothing (on a computer, the whole window).
    state.keep_phone_resolution_from_game(one.id, 100);
    assert_eq!(find(&state, one.id).phone_resolution, PhoneResolution::Auto);
    assert!(find(&state, one.id).shared.phone_resolution);
    // Junk changes nothing.
    for junk in [0, 45, 57, 101, 255] {
        state.keep_phone_resolution_from_game(one.id, junk);
        assert_eq!(find(&state, one.id).phone_resolution, PhoneResolution::Auto);
    }
    state.keep_phone_resolution_from_game(one.id, 70);
    let kept = find(&state, one.id);
    assert_eq!(kept.phone_resolution, PhoneResolution::Percent(70));
    assert!(!kept.shared.phone_resolution);
    // Equal to the shared value, it stays shared and follows it later.
    state
        .set_app_settings(request(SettingsPatch {
            default_phone_resolution: Some(PhoneResolution::Percent(55)),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert_eq!(
        find(&state, two.id).phone_resolution,
        PhoneResolution::Percent(55)
    );
    state.keep_phone_resolution_from_game(two.id, 60);
    assert!(!find(&state, two.id).shared.phone_resolution);
    state.keep_phone_resolution_from_game(two.id, 55);
    assert!(find(&state, two.id).shared.phone_resolution);
    state
        .set_app_settings(request(SettingsPatch {
            default_phone_resolution: Some(PhoneResolution::Percent(65)),
            ..SettingsPatch::default()
        }))
        .unwrap();
    assert_eq!(
        find(&state, two.id).phone_resolution,
        PhoneResolution::Percent(65)
    );
    assert_eq!(
        find(&state, one.id).phone_resolution,
        PhoneResolution::Percent(70)
    );
}

/// The phone lab's graphics call (`.github/android-lab/play.mjs`): the created
/// installation's own memory and window with the choice, in the page's JSON.
#[test]
fn the_labs_graphics_call_keeps_memory_and_window() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Vulkan", "26.3").unwrap();
    let summary = serde_json::to_value(&created).unwrap();
    let sent = serde_json::json!({
        "requestId": "4f7b2c1e-8d6a-4b3f-9e2d-1a5c7b9d3e01",
        "payload": {
            "instanceId": summary["id"],
            "maxHeapMib": summary["maxHeapMib"],
            "resolution": summary["resolution"],
            "graphics": "vulkan",
        },
    });
    let request: MutationRequest<UpdateInstanceSettingsPayload> =
        serde_json::from_value(sent).expect("the lab's call reads");
    let updated = state.update_instance_settings(request).unwrap();
    assert_eq!(updated.graphics.choice, crate::graphics::Choice::Vulkan);
    assert_eq!(updated.max_heap_mib, created.max_heap_mib);
    assert_eq!(updated.resolution, created.resolution);
    assert_eq!(updated.memory_auto, created.memory_auto);
}

#[test]
fn phone_renderer_is_ignored_off_phone_and_syncs_with_zink() {
    use crate::launch::phone::PhoneRendererChoice;
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let created = create(&state, "Classic", "1.20.1").unwrap();
    let summary = serde_json::to_value(&created).unwrap();
    let sent = serde_json::json!({
        "requestId": "6f7b2c1e-8d6a-4b3f-9e2d-1a5c7b9d3e02",
        "payload": {
            "instanceId": summary["id"],
            "maxHeapMib": summary["maxHeapMib"],
            "resolution": summary["resolution"],
            "phoneRenderer": "gl4es",
        },
    });
    let request: MutationRequest<UpdateInstanceSettingsPayload> =
        serde_json::from_value(sent).unwrap();
    let updated = state.update_instance_settings(request).unwrap();
    let stored = state.instance(created.id).unwrap();
    if crate::smooth::PHONE {
        assert_eq!(
            stored.effective_phone_renderer(),
            PhoneRendererChoice::Gl4es
        );
        assert!(!stored.zink);
        assert_eq!(updated.phone_renderer, Some(PhoneRendererChoice::Gl4es));
    } else {
        assert_eq!(stored.effective_phone_renderer(), PhoneRendererChoice::Auto);
        assert!(!stored.zink);
        assert_eq!(updated.phone_renderer, None);
    }

    // Direct helper sync check (desktop & Android).
    let mut file = stored;
    file.set_phone_renderer(PhoneRendererChoice::Zink);
    assert!(file.zink);
    assert_eq!(file.effective_phone_renderer(), PhoneRendererChoice::Zink);
    file.set_phone_renderer(PhoneRendererChoice::Gl4es);
    assert!(!file.zink);
    assert_eq!(file.effective_phone_renderer(), PhoneRendererChoice::Gl4es);
    file.set_phone_renderer(PhoneRendererChoice::Auto);
    assert!(!file.zink);
    assert_eq!(file.effective_phone_renderer(), PhoneRendererChoice::Auto);
}

#[test]
fn an_amount_of_memory_from_a_bigger_computer_never_blocks_other_settings() {
    let dir = tempfile::tempdir().unwrap();
    let payload = |id, heap, fullscreen| UpdateInstanceSettingsPayload {
        liteloader: None,
        instance_id: id,
        max_heap_mib: heap,
        memory_auto: None,
        resolution: Resolution::default(),
        fullscreen,
        game_arguments: None,
        launcher_skins: None,
        own_game_settings: None,
        graphics: None,
        open_console: None,
        compat: None,
        sandbox: None,
        offline: None,
        zink: None,
        phone_renderer: None,
        retina: None,
        phone_resolution: None,
    };
    let id = {
        let state = state_at(dir.path(), RecordingSink::default());
        let id = create(&state, "Big", "1.21.1").unwrap().id;
        state
            .update_instance_settings(request(payload(id, 8192, None)))
            .unwrap();
        id
    };
    let small = MemoryPolicy::from_physical_bytes(4 * GIB);
    assert!(small.as_ref().unwrap().validate_heap(8192).is_err());
    let state = AppState::initialize(
        DataRoot::new(dir.path().to_path_buf()),
        "0.1.0",
        small,
        Box::new(RecordingSink::default()),
    );
    let kept = state
        .update_instance_settings(request(payload(id, 8192, Some(true))))
        .unwrap();
    assert!(kept.fullscreen);
    assert_eq!(kept.max_heap_mib, 8192);
    // A new amount is still checked against this computer.
    let error = state
        .update_instance_settings(request(payload(id, 8000, None)))
        .unwrap_err();
    assert_eq!(error.code, ErrorCode::InvalidInput);
}

#[test]
fn memory_the_launcher_set_for_rtx_stays_through_a_shared_change() {
    let dir = tempfile::tempdir().unwrap();
    let state = state_at(dir.path(), RecordingSink::default());
    let id = create(&state, "Remix", "1.20.1").unwrap().id;
    let mut instance = state.require_instance(id).unwrap();
    crate::state::shared::own_memory(&mut instance, 2048);
    assert!(crate::state::shared::is_own(
        &instance,
        crate::state::shared::SharedSetting::Memory
    ));
    let settings = crate::storage::models::Settings {
        default_max_heap_mib: Some(4096),
        ..crate::storage::models::Settings::default()
    };
    crate::state::shared::settle(&mut instance, &settings, None);
    assert_eq!((instance.memory_auto, instance.max_heap_mib), (false, 2048));
}
