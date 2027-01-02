use std::env;
use std::path::PathBuf;

fn main() {
    // The Microsoft public-client ID is non-secret build configuration.
    println!("cargo:rerun-if-env-changed=LAUNCHER_MSA_CLIENT_ID");
    // The update public key; without it the launcher does not look for updates.
    println!("cargo:rerun-if-env-changed=LAUNCHER_UPDATE_PUBKEY");
    println!("cargo:rerun-if-env-changed=LAUNCHER_UPDATE_URL");
    println!("cargo:rerun-if-env-changed=LAUNCHER_ACCOUNT_URL");
    println!("cargo:rerun-if-env-changed=LAUNCHER_FRIENDS_URL");
    println!("cargo:rerun-if-env-changed=LAUNCHER_MODS_URL");
    println!("cargo:rerun-if-env-changed=LAUNCHER_SKINS_URL");
    // The Discord application of the game status; without it no status is sent.
    println!("cargo:rerun-if-env-changed=LAUNCHER_DISCORD_APP_ID");
    // The Google Drive sign-in's Desktop app; without it no Google Drive.
    println!("cargo:rerun-if-env-changed=LAUNCHER_GOOGLE_CLIENT_ID");
    println!("cargo:rerun-if-env-changed=LAUNCHER_GOOGLE_CLIENT_SECRET");

    // The development repository holds the services beside the launcher; the public one
    // (publish/allow.txt) only the launcher and the mods. Tests that check the launcher
    // against a service's own source, or against the development workflows, run only
    // where those are (cfg `dev_tree`).
    // A checkout keeps or lacks services/ for its whole life, so no rerun is asked for.
    println!("cargo::rustc-check-cfg=cfg(dev_tree)");
    if std::path::Path::new("../services").is_dir() {
        for file in ["stats/src/model.rs", "monitor/src/catalog.rs"] {
            assert!(
                std::path::Path::new("../services").join(file).is_file(),
                "services/{file} moved: update the dev_tree tests that read it"
            );
        }
        println!("cargo::rustc-cfg=dev_tree");
    }

    // Declaring the app's commands makes Tauri generate one permission per command,
    // so each window must be granted every command explicitly in capabilities/.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "get_app_info",
        "game_licenses",
        "site_link_take",
        "game_invite_take",
        "game_shot_take",
        "get_app_snapshot",
        "create_instance",
        "update_instance_settings",
        "make_instances_shared",
        "set_instance_notes",
        "set_instance_icon",
        "set_instance_shelf",
        "set_instance_labels",
        "set_group_collapsed",
        "world_targets",
        "world_advancements",
        "world_quests",
        "worlds_room_quests",
        "worlds_room_quests_kept",
        "worlds_share_quests",
        "world_advancements_move",
        "world_copy",
        "instance_saves",
        "save_details",
        "save_duplicate",
        "save_rename",
        "save_set_icon",
        "save_export",
        "save_import_zip",
        "save_delete",
        "save_undelete",
        "save_datapacks",
        "save_set_datapack",
        "save_set_rules",
        "instance_icon_extras",
        "rename_instance",
        "set_app_settings",
        "show_main_window",
        "open_console",
        "get_data_location",
        "move_data_location",
        "get_data_place",
        "assess_data_folder",
        "keep_data_place",
        "move_data_to_safety",
        "free_old_data",
        "space_view",
        "space_free",
        "space_hint",
        "space_sweep",
        "space_move_to_disk",
        "space_empty_bin",
        "space_open_system",
        "space_continued",
        "space_install_size",
        "pick_data_folder",
        "check_java",
        "set_instance_java",
        "use_launcher_java",
        "phone_javas",
        "phone_java_choice",
        "remove_phone_java",
        "advanced_launch",
        "set_advanced_launch",
        "confirm_advanced_launch",
        "smooth_on",
        "rtx_check",
        "rtx_set_up",
        "rtx_reports",
        "rtx_switch",
        "smooth_off",
        "smooth_need",
        "smooth_told",
        "driver_offer",
        "broken_driver_before_launch",
        "open_driver_page",
        "gamepad_on",
        "gamepad_off",
        "touch_layout",
        "game_servers",
        "game_server_status",
        "edit_game_servers",
        "instance_servers",
        "edit_instance_servers",
        "key_conflicts",
        "key_set",
        "key_fine",
        "key_conflicts_shown",
        "set_touch_layout",
        "put_touch_layout",
        "undo_touch_layout",
        "touch_code",
        "save_touch_layout",
        "load_touch_layout",
        "read_touch_code",
        "touch_pictures",
        "arrange_touch_layout",
        "open_touch_help",
        "set_instance_loader",
        "pick_java_file",
        "list_backups",
        "create_backup",
        "restore_backup",
        "delete_backup",
        "inspect_instance",
        "instance_duplicate_preview",
        "instance_duplicate",
        "transfer_give_start",
        "transfer_give_answer",
        "transfer_give_stop",
        "transfer_take_open",
        "transfer_take",
        "transfer_take_stop",
        "transfer_back_answer",
        "transfer_phones",
        "transfer_forget",
        "transfer_home_state",
        "transfer_stop_waiting",
        "transfer_update_open",
        "transfer_update",
        "transfer_back_worlds",
        "transfer_give_back",
        "delete_instance",
        "reset_preview",
        "reset_launcher",
        "recommend_memory",
        "list_screenshots",
        "delete_screenshot",
        "copy_screenshot",
        "share_screenshot",
        "screenshot_to_gallery",
        "phone_opened_file",
        "phone_opened_drop",
        "phone_opened_add",
        "phone_opened_skin",
        "phone_pick_game_file",
        "open_screenshot",
        "read_console",
        "console_stop_game",
        "read_console_steps",
        "console_cancel_task",
        "console_open_crash",
        "request_quit",
        "begin_login",
        "begin_phone_login",
        "cancel_login",
        "sign_out",
        "verify_account",
        "add_notoken_profile",
        "remove_notoken_profile",
        "set_default_profile",
        "set_instance_profile",
        "open_external",
        "restart_launcher",
        "open_crash_help",
        "open_error_help",
        "help_error_codes",
        "site_languages",
        "game_languages",
        "list_supported_versions",
        "preview_install_plan",
        "list_loader_game_versions",
        "list_loader_versions",
        "install_instance",
        "repair_instance",
        "cancel_operation",
        "answer_download",
        "check_network",
        "get_traffic",
        "reset_traffic",
        "launch_game",
        "phone_game_cover",
        "stop_game",
        "open_instance_folder",
        "instance_jar_mods",
        "instance_jar_mods_add",
        "instance_jar_mods_move",
        "instance_jar_mods_remove",
        "export_diagnostics",
        "report_frontend_error",
        "window_alive",
        "note_shown_error",
        "list_launcher_failures",
        "dismiss_launcher_failure",
        "preview_crash_report",
        "send_crash_report",
        "preview_log_share",
        "create_log_share",
        "list_log_shares",
        "delete_log_share",
        "open_log_share",
        "send_explanation_feedback",
        "crash_solution",
        "crash_ask",
        "stats_sent",
        "stats_tab",
        "stats_crash_changes",
        "stats_pad_mode",
        "stats_pad_part",
        "instance_shortcut",
        "steam_state",
        "leave_preview",
        "leave_computer",
        "leave_quit",
        "steam_add",
        "steam_remove",
        "steam_fix",
        "steam_offer",
        "stats_links",
        "stats_invite",
        "stats_fenek",
        "set_instance_guard",
        "check_for_update",
        "download_update",
        "update_space",
        "restart_to_update",
        "dismiss_whats_new",
        "faster_downloads",
        "app_place",
        "move_to_applications",
        "app_menu",
        "add_to_app_menu",
        "decline_app_menu",
        "open_update_page",
        "interface_ready",
        "launcher_account_open",
        "launcher_account_cancel",
        "launcher_account_phone_begin",
        "launcher_account_phone_cancel",
        "launcher_account_computer_look",
        "launcher_account_computer_decide",
        "phone_link_code",
        "phone_take_link",
        "launcher_account_sign_out",
        "launcher_account_set_nick",
        "launcher_account_resend_confirmation",
        "launcher_account_email",
        "launcher_account_set_email",
        "launcher_account_recheck",
        "account_safety",
        "account_safety_adult_email",
        "account_safety_remove_adult",
        "account_safety_new_code",
        "account_safety_save_code",
        "account_safety_forget_device",
        "account_safety_stop_recovery",
        "account_safety_open_security",
        "friends_state",
        "sync_state",
        "sync_turn_on",
        "sync_turn_off",
        "sync_now",
        "sync_set_parts",
        "sync_forget_device",
        "sync_erase",
        "sync_cloud_connect",
        "sync_cloud_reopen",
        "sync_cloud_cancel",
        "sync_cloud_disconnect",
        "sync_cloud_move",
        "sync_world_keep_here",
        "sync_world_bring",
        "mc_friends_state",
        "mc_friends_open",
        "mc_friends_choose",
        "mc_friends_act",
        "mc_friends_set_prefs",
        "mc_friends_play_together",
        "mc_skin_state",
        "mc_skin_wear",
        "mc_skin_restore",
        "mc_skin_cape",
        "mc_skin_seen",
        "achievements_check",
        "achievements_view",
        "achievements_picture",
        "achievements_seen",
        "achievements_show",
        "nick_view",
        "nick_check",
        "nick_suggest",
        "nick_create",
        "nick_change",
        "nick_recheck",
        "friends_request",
        "friends_invite",
        "friends_invite_look",
        "friends_invite_join",
        "friends_invite_send",
        "friends_act",
        "friends_open_direct",
        "friends_send_pack",
        "friends_react",
        "friends_send_emote",
        "friends_set_room_mute",
        "friends_edit",
        "friends_delete",
        "friends_create_group",
        "friends_change_room",
        "friends_messages",
        "friends_send",
        "friends_read",
        "friends_report",
        "fenek_status",
        "fenek_ask",
        "fenek_report",
        "fenek_suggest",
        "fenek_replies_seen",
        "fenek_open_help",
        "fenek_show_way",
        "voice_devices",
        "voice_state",
        "voice_calls",
        "voice_join",
        "voice_leave",
        "voice_set",
        "voice_hold",
        "voice_peer_volume",
        "voice_test",
        "shot_send",
        "shot_fetch",
        "shot_picture",
        "shot_save",
        "shot_copy",
        "shot_report",
        "friends_set_visible",
        "friends_set_status",
        "friends_decline_all",
        "friends_report_request",
        "launcher_account_export",
        "mods_search",
        "mods_categories",
        "mods_similar",
        "mods_review",
        "mods_collections",
        "mods_versions_page",
        "mods_project",
        "mods_versions",
        "mods_version",
        "mods_fetch_version",
        "mods_imports",
        "mods_import",
        "mods_import_state",
        "mods_choose",
        "mods_plan",
        "mods_check",
        "mods_folder_check",
        "mods_install",
        "mods_world_plan",
        "mods_install_world",
        "mods_import_pick",
        "mods_import_dropped",
        "mods_content_drop",
        "mods_safety_confirm",
        "mods_safety_before_launch",
        "mods_safety_resolve_prelaunch",
        "mods_import_places",
        "mods_import_place",
        "mods_import_phone",
        "dropped_files",
        "mods_import_create",
        "mods_import_apply",
        "mods_import_check",
        "mods_import_report",
        "mods_import_close",
        "mods_pack",
        "mods_create_pack_instance",
        "mods_moods",
        "mods_mood_plan",
        "mods_create_mood_instance",
        "mods_apply_mood",
        "mods_mood_news",
        "mods_mood_add",
        "mods_mood_decline",
        "mods_enqueue_pack_install",
        "mods_retry_pack_without_copy",
        "mods_queue_preparing_pack",
        "mods_cancel_preparing_pack",
        "mods_enqueue_content",
        "mods_cancel_content",
        "mods_retry_content_without_copy",
        "mods_enqueue_mood_install",
        "filming_worlds",
        "filming_picture",
        "filming_create",
        "mods_enqueue_import",
        "mods_mood_update",
        "mods_apply_pack",
        "mods_update_pack",
        "mods_export_pack",
        "mods_publish_check",
        "mods_share",
        "mods_share_looks",
        "mods_shared",
        "mods_pack_newest",
        "mods_pack_items",
        "mods_pin",
        "mods_pin_many",
        "mods_pack_code",
        "mods_pack_due",
        "mods_pack_changes",
        "mods_pack_answer",
        "mods_share_changes",
        "mods_share_members",
        "mods_share_member_remove",
        "mods_share_history",
        "mods_share_restore",
        "mods_versions_changes",
        "mods_share_authors",
        "mods_share_author_add",
        "mods_share_author_remove",
        "mods_shares",
        "mods_mine",
        "mods_unshare",
        "mods_favs",
        "mods_favs_change",
        "mods_fav_cards",
        "mods_fav_plan",
        "mods_fav_install",
        "mods_fav_undo",
        "mods_fav_share",
        "mods_fav_unshare",
        "mods_fav_shared",
        "mods_fav_waits",
        "mods_fav_waits_hide",
        "mods_fav_collection",
        "mods_fav_pairs",
        "mods_create_fav_instance",
        "mods_publish_icon",
        "mods_own_file_draft",
        "mods_own_file_share",
        "mods_install_shared",
        "mods_publish",
        "mods_pack_hidden",
        "mods_report",
        "mods_cancel",
        "mods_content",
        "mods_find_installed",
        "mods_fix",
        "mods_harmful",
        "mods_identify",
        "mods_updates",
        "mods_set_enabled",
        "mods_set_enabled_many",
        "bisect_status",
        "bisect_offer",
        "bisect_start",
        "bisect_resume",
        "bisect_put_back",
        "bisect_stop",
        "bisect_answer",
        "bisect_dismiss",
        "mods_needed_by",
        "mods_needed_by_many",
        "mods_links",
        "mods_remove",
        "mods_remove_many",
        "mods_open_link",
        "skins_mine",
        "skins_texture",
        "skins_decor_catalog",
        "skins_decor_preview",
        "skins_decor_model",
        "skins_decor_texture",
        "skins_decor_mine",
        "skins_decor_wear",
        "skins_heads",
        "skins_by_nick",
        "skins_microsoft_heads",
        "skins_wardrobe",
        "skins_keep",
        "skins_wardrobe_change",
        "skins_catalog",
        "skins_catalog_mine",
        "skins_catalog_report",
        "skins_pick",
        "skins_take",
        "skins_create_random",
        "skins_create_similar",
        "skins_create_draw",
        "skins_create_finish",
        "skins_create_choices",
        "skins_create_take",
        "skins_create_cape_random",
        "skins_create_cape_similar",
        "skins_create_cape_for_skin",
        "skins_create_cape_draw",
        "skins_create_cape_choices",
        "skins_create_cape_take",
        "skins_create_state",
        "skins_create_ask",
        "skins_create_result",
        "skins_upload",
        "skins_remove",
        "skins_report",
        "skins_save_picture",
        "skins_save_texture",
        "feed_get",
        "feed_server_ads",
        "feed_server_ad_event",
        "monitor_server_shown",
        "monitor_page",
        "monitor_categories",
        "monitor_server",
        "monitor_build_instance",
        "monitor_build_facts",
        "monitor_build_step",
        "monitor_build_shortcut",
        "monitor_check",
        "monitor_claim",
        "monitor_verify",
        "monitor_submit",
        "monitor_mine",
        "monitor_edit",
        "monitor_banner_pick",
        "monitor_banner_remove",
        "monitor_save_qr",
        "monitor_link_key",
        "monitor_link_key_drop",
        "monitor_link_mod_save",
        "monitor_link_mod_upload",
        "monitor_builds_save",
        "monitor_build_picture_pick",
        "monitor_build_picture_remove",
        "monitor_remove",
        "monitor_set_alerts",
        "monitor_delete_alerts",
        "monitor_test_alerts",
        "monitor_vote",
        "reviews_logs",
        "reviews_text_file",
        "reviews_screenshot",
        "reviews_send",
        "reviews_mine",
        "reviews_hint",
        "reviews_hints_seen",
        "reviews_seen",
        "reviews_delete",
        "earn_view",
        "earn_join",
        "earn_add_video",
        "earn_recheck",
        "earn_open_video",
        "earn_payout",
        "earn_cancel_payout",
        "earn_open_tx",
        "feed_page",
        "feed_note",
        "feed_play",
        "feed_open_link",
        "feed_open_our_link",
        "feed_channels",
        "feed_add_channel",
        "feed_remove_channel",
        "feed_own_videos",
        "feed_streamers",
        "feed_add_streamer",
        "feed_remove_streamer",
        "feed_own_streams",
        "feed_marks",
        "feed_mod_updates",
        "feed_hide_mod_updates",
        "feed_world_backups",
        "feed_week",
        "instance_playtime",
        "parental_set_pin",
        "parental_unlock",
        "parental_lock",
        "parental_set_rules",
        "parental_more_time",
        "parental_off",
        "feed_outages",
        "feed_reminders",
        "feed_remind",
        "mods_keep_old",
        "mods_restore_old",
        "mods_kept_at",
        "mods_restore_point",
        "feed_mark",
        "feed_favorites",
        "feed_watched",
        "worlds_state",
        "worlds_connection",
        "worlds_versions",
        "worlds_local",
        "worlds_rooms",
        "worlds_room",
        "worlds_activity",
        "worlds_create",
        "worlds_waiting_drop",
        "worlds_pass_mods",
        "worlds_mod_sources",
        "worlds_watched",
        "worlds_watch",
        "worlds_accept_eula",
        "worlds_moderate",
        "worlds_leave_room",
        "worlds_update_room",
        "worlds_delete_room",
        "worlds_change_settings",
        "worlds_set_commands",
        "worlds_console",
        "worlds_console_send",
        "worlds_open_folder",
        "worlds_open_deleted",
        "worlds_invite",
        "worlds_preview",
        "worlds_redeem",
        "worlds_host",
        "worlds_stop_hosting",
        "worlds_solo_open",
        "worlds_solo_close",
        "worlds_handoff_start",
        "worlds_handoff_accept",
        "worlds_handoff_cancel",
        "worlds_handoff_state",
        "phone_wanted_screen",
        "phone_back_to_game",
        "worlds_join",
        "worlds_wake_join",
        "worlds_wake_cancel",
        "worlds_disconnect",
        "worlds_cancel",
        "worlds_instance",
        "worlds_prepared",
        "worlds_set_icon",
        "notification_clicked",
        "tray_asked",
        "window_to_background",
        "set_unsaved_settings",
        "close_main_window",
        "settings_defaults",
        "worlds_play",
        "worlds_devices",
        "worlds_revoke_device",
        "worlds_importable",
        "worlds_map",
        "worlds_import",
        "worlds_world_mods",
        "worlds_backups",
        "worlds_back_up",
        "worlds_restore",
        "worlds_server_mod",
        "worlds_update_preview",
        "worlds_update",
        "worlds_export",
        "server_pack_preview",
        "server_pack_export",
        "server_pack_cancel",
        "install_rosetta",
        "open_software_update",
        "safari_version",
        // Registered only in debug builds; release builds have no handler for them.
        "start_lifecycle_test",
        "stop_lifecycle_test",
        "lab_launcher_sign_in",
        "lab_play_take",
        "lab_play_say",
        "lab_play_world",
        "lab_play_end",
    ]);
    let mut attributes = tauri_build::Attributes::new().app_manifest(manifest);

    if is_windows_msvc() {
        // tauri-build embeds its Windows manifest only into the binary target. Test
        // executables then load Common Controls v5 and abort with
        // STATUS_ENTRYPOINT_NOT_FOUND, so embed the same manifest for every target.
        attributes = attributes
            .windows_attributes(tauri_build::WindowsAttributes::new_without_app_manifest());
        embed_windows_manifest();
    }

    generate_native_i18n();
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}

fn is_windows_msvc() -> bool {
    env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
}

fn embed_windows_manifest() {
    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"))
        .join("windows-app-manifest.xml");
    println!("cargo:rerun-if-changed={}", manifest.display());
    println!("cargo:rustc-link-arg=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg=/MANIFESTINPUT:{}", manifest.display());
}

/// Extracts only `ui.native` from every language catalog in `src/locales/messages/`
/// into sorted static tables in `OUT_DIR/native_i18n.rs`.
fn generate_native_i18n() {
    use std::collections::BTreeMap;
    use std::fmt::Write as _;

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let dir = manifest_dir.join("../src/locales/messages");
    println!("cargo:rerun-if-changed={}", dir.display());

    let mut files: Vec<(String, PathBuf)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter_map(|path| {
            let tag = path
                .file_name()?
                .to_str()?
                .strip_suffix(".json")?
                .to_owned();
            let valid = !tag.is_empty()
                && tag.len() <= 16
                && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
            valid.then_some((tag, path))
        })
        .collect();
    files.sort_by(|(a, _), (b, _)| match (a.as_str(), b.as_str()) {
        ("en", "en") => std::cmp::Ordering::Equal,
        ("en", _) => std::cmp::Ordering::Less,
        (_, "en") => std::cmp::Ordering::Greater,
        _ => a.cmp(b),
    });

    assert!(
        files.first().is_some_and(|(tag, _)| tag == "en"),
        "{} must contain en.json",
        dir.display()
    );

    let mut catalogs: Vec<(String, BTreeMap<String, String>)> = Vec::with_capacity(files.len());
    let mut rtl_tags: Vec<String> = Vec::new();
    for (tag, path) in &files {
        println!("cargo:rerun-if-changed={}", path.display());
        let text =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let parsed: serde_json::Value = serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("{}: invalid JSON: {e}", path.display()));
        if parsed
            .get("_meta")
            .and_then(|meta| meta.get("dir"))
            .and_then(serde_json::Value::as_str)
            == Some("rtl")
        {
            rtl_tags.push(tag.clone());
        }
        let mut flat = BTreeMap::new();
        if let Some(native) = parsed.get("ui").and_then(|ui| ui.get("native")) {
            flatten_strings(native, "", &mut flat);
        }
        if let Some(new_answers) = parsed
            .get("ui")
            .and_then(|ui| ui.get("nav"))
            .and_then(|nav| nav.get("newAnswers"))
            .and_then(serde_json::Value::as_str)
        {
            flat.insert("nav.newAnswers".to_owned(), new_answers.to_owned());
        }
        // The cosmetics a notification names.
        for id in ["lightning_wings", "storm_crown", "storm_cub"] {
            if let Some(name) = parsed
                .pointer(&format!("/ui/accounts/skins/decor/items/{id}"))
                .and_then(serde_json::Value::as_str)
            {
                flat.insert(format!("cosmetics.{id}"), name.to_owned());
            }
        }
        catalogs.push((tag.clone(), flat));
    }

    let mut code = String::new();
    code.push_str("pub const TAGS: &[&str] = &[\n");
    for (tag, _) in &catalogs {
        let _ = writeln!(code, "    {tag:?},");
    }
    code.push_str("];\n\n");

    code.push_str("pub const RTL_TAGS: &[&str] = &[\n");
    for tag in &rtl_tags {
        let _ = writeln!(code, "    {tag:?},");
    }
    code.push_str("];\n\n");

    code.push_str("pub const ENGLISH: &[(&str, &str)] = &[\n");
    if let Some((_, en)) = catalogs.first() {
        for (key, value) in en {
            let _ = writeln!(code, "    ({key:?}, {value:?}),");
        }
    }
    code.push_str("];\n\n");

    code.push_str("pub const CATALOGS: &[(&str, &[(&str, &str)])] = &[\n");
    for (tag, entries) in &catalogs {
        if tag == "en" {
            code.push_str("    (\"en\", ENGLISH),\n");
        } else if entries.is_empty() {
            let _ = writeln!(code, "    ({tag:?}, &[]),");
        } else {
            let _ = writeln!(code, "    ({tag:?}, &[");
            for (key, value) in entries {
                let _ = writeln!(code, "        ({key:?}, {value:?}),");
            }
            code.push_str("    ]),\n");
        }
    }
    code.push_str("];\n");

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR")).join("native_i18n.rs");
    // Write only when changed so edits outside `ui.native` do not trigger a Rust rebuild.
    if std::fs::read_to_string(&out).ok().as_deref() != Some(code.as_str()) {
        std::fs::write(&out, code).expect("writing native_i18n.rs");
    }
}

fn flatten_strings(
    value: &serde_json::Value,
    prefix: &str,
    out: &mut std::collections::BTreeMap<String, String>,
) {
    match value {
        serde_json::Value::String(text) if !prefix.is_empty() => {
            out.insert(prefix.to_owned(), text.clone());
        }
        serde_json::Value::Object(map) => {
            for (key, child) in map {
                let next = if prefix.is_empty() {
                    key.clone()
                } else {
                    format!("{prefix}.{key}")
                };
                flatten_strings(child, &next, out);
            }
        }
        _ => {}
    }
}
