use super::*;
use crate::launch::crash::{CrashInput, CrashKind, ExitInfo, RunFile, diagnose};
use crate::launch::fingerprint::{ChangeKind, FilePrint, Fingerprint, RunChanges};

const FABRIC_PIG: &str = include_str!("fixtures/fabric-26.3-ticking-entity-crash-report.txt");

fn report(text: &str) -> super::super::CrashDiagnosis {
    diagnose(&CrashInput {
        exit: ExitInfo {
            code: Some(-1),
            signal: None,
        },
        output: &[],
        crash_report: Some(RunFile {
            name: "crash-server.txt",
            text,
        }),
        jvm_error: None,
        max_heap_mib: 4096,
        recommended_heap_mib: None,
        console_question: false,
        loading: false,
        jvm_options: &[],
        sandbox: None,
    })
    .expect("diagnosis")
}

fn a_mod(id: &str, packages: &[&str]) -> ModPrint {
    ModPrint {
        file: FilePrint {
            path: format!("mods/{id}.jar"),
            size: 1,
            modified: 1,
            sha256: None,
        },
        enabled: true,
        id: Some(id.to_owned()),
        version: Some("1.0".to_owned()),
        title: None,
        project: None,
        catalog_version: None,
        packages: packages.iter().map(|p| (*p).to_owned()).collect(),
    }
}

fn start(mods: Vec<ModPrint>) -> Fingerprint {
    Fingerprint {
        format: 1,
        at: chrono::Utc::now(),
        launcher: "1".into(),
        game: "26.3".into(),
        loader: Some("fabric 0.19.5".into()),
        liteloader: None,
        java: Some(25),
        own_java: false,
        heap_mib: 3072,
        jvm_args: String::new(),
        game_args: String::new(),
        switches: Default::default(),
        mods,
        packs: Vec::new(),
        configs: Vec::new(),
    }
}

fn nothing_changed() -> RunChanges {
    RunChanges {
        since: chrono::Utc::now(),
        items: Vec::new(),
        more: 0,
    }
}

fn lines(text: &str) -> Vec<String> {
    text.lines().map(str::to_owned).collect()
}

#[test]
fn a_real_fabric_crash_names_the_mod_by_its_stack_and_the_world() {
    let mut d = report(FABRIC_PIG);
    assert_eq!(d.kind, CrashKind::TickingEntity);
    assert_eq!(d.details["entity"], "minecraft:pig");
    assert_eq!(d.details["position"], "-4.50, 84.00, -8.50");
    assert!(d.suspects.is_empty(), "Fabric names no suspects");
    let dir = tempfile::tempdir().unwrap();
    let mods = vec![
        a_mod("sodium", &["net.caffeinemc.mods"]),
        a_mod("launchergametest", &["to.fenek.gametest"]),
    ];
    attach(
        &mut d,
        Some((nothing_changed(), start(mods))),
        dir.path(),
        SystemTime::UNIX_EPOCH,
        Some(FABRIC_PIG),
    );
    assert_eq!(d.changes.as_ref().map(|c| c.items.len()), Some(0));
    let found = d.in_world.expect("a crash in the world");
    assert_eq!(found.world.as_deref(), Some("gametest"));
    let culprit = found.culprit.expect("the mod");
    assert_eq!(culprit.id, "launchergametest");
    assert_eq!(culprit.by, FoundBy::Stack);
    assert_eq!(culprit.file.as_deref(), Some("mods/launchergametest.jar"));
}

#[test]
fn a_mixin_handler_names_the_mod_when_its_packages_are_unknown() {
    let mods = vec![a_mod("launchergametest", &[])];
    let found = culprit(Some("minecraft:pig"), &[], &lines(FABRIC_PIG), &mods).unwrap();
    assert_eq!(
        (found.id.as_str(), found.by),
        ("launchergametest", FoundBy::Mixin)
    );
}

#[test]
fn the_things_namespace_comes_first_and_forge_frames_are_read() {
    let report = lines(
        "\tat TRANSFORMER/alexsmobs@1.22.8/com.github.alexthe666.alexsmobs.entity.EntityCrow.tick(EntityCrow.java:1)\n",
    );
    let mods = vec![
        a_mod("alexsmobs", &["com.github.alexthe666"]),
        a_mod("citadel", &[]),
    ];
    let by_thing = culprit(Some("alexsmobs:crow"), &[], &report, &mods).unwrap();
    assert_eq!(
        (by_thing.id.as_str(), by_thing.by),
        ("alexsmobs", FoundBy::Thing)
    );
    let by_stack = culprit(Some("minecraft:pig"), &[], &report, &mods).unwrap();
    assert_eq!(
        (by_stack.id.as_str(), by_stack.by),
        ("alexsmobs", FoundBy::Stack)
    );
    let by_suspect = culprit(
        None,
        &["Citadel (citadel)".to_owned()],
        &lines("\tat net.minecraft.world.Level.tick(Level.java:1)\n"),
        &mods,
    )
    .unwrap();
    assert_eq!(
        (by_suspect.id.as_str(), by_suspect.by),
        ("citadel", FoundBy::Suspect)
    );
}

#[test]
fn the_game_and_loaders_are_never_the_culprit() {
    let mods = vec![
        a_mod("minecraft", &["net.minecraft"]),
        a_mod("fabricloader", &["net.fabricmc"]),
    ];
    let report = lines(
        "\tat knot//net.minecraft.world.entity.Entity.tick(Entity.java)\n\
         \tat net.fabricmc.loader.impl.Thing.run(Thing.java:1)\n",
    );
    assert!(culprit(Some("minecraft:pig"), &[], &report, &mods).is_none());
}

#[test]
fn the_world_is_the_one_opened_during_the_run_with_a_plain_name() {
    let dir = tempfile::tempdir().unwrap();
    let saves = dir.path().join("saves");
    for name in ["Old", "Остров\u{202e}"] {
        std::fs::create_dir_all(saves.join(name)).unwrap();
    }
    std::fs::write(saves.join("Old/level.dat"), "x").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(30));
    let since = SystemTime::now();
    std::thread::sleep(std::time::Duration::from_millis(30));
    std::fs::write(saves.join("Остров\u{202e}/session.lock"), "x").unwrap();
    assert_eq!(world_of_run(dir.path(), since).as_deref(), Some("Остров"));
    assert!(
        world_of_run(
            dir.path(),
            SystemTime::now() + std::time::Duration::from_secs(60)
        )
        .is_none()
    );
}

#[test]
fn a_level_name_from_the_report_is_plain_and_short() {
    let long = "w".repeat(500);
    let name = level_name(&lines(&format!(
        "\tLevel name: \u{1b}[31mMy\u{2066}World{long}\n"
    )))
    .unwrap();
    assert!(name.starts_with("[31mMyWorld"), "{name}");
    assert_eq!(name.chars().count(), MAX_WORLD);
    assert!(level_name(&lines("\tLevel name:   \n")).is_none());
}

#[test]
fn a_crash_before_any_world_has_no_world_part() {
    let mut d = report(
        "---- Minecraft Crash Report ----\nDescription: Initializing game\n\njava.lang.RuntimeException: x\n",
    );
    attach(
        &mut d,
        Some((nothing_changed(), start(Vec::new()))),
        std::path::Path::new("/nonexistent"),
        SystemTime::now(),
        Some("Description: Initializing game\n"),
    );
    assert!(d.in_world.is_none());
    let mut changed = nothing_changed();
    changed.items.push(crate::launch::fingerprint::Change {
        kind: ChangeKind::Java,
        name: "launcher>launcher".into(),
        mod_id: None,
        from: Some("21".into()),
        to: Some("25".into()),
        file: None,
        back: None,
    });
    attach(
        &mut d,
        Some((changed, start(Vec::new()))),
        std::path::Path::new("/nonexistent"),
        SystemTime::now(),
        None,
    );
    assert_eq!(d.changes.unwrap().items.len(), 1);
}

#[test]
fn a_report_carries_no_world_name_and_only_mod_loader_and_java_changes() {
    let kept = serde_json::json!({
        "analyzerVersion": 2,
        "diagnosis": {
            "kind": "ticking_entity",
            "inWorld": { "world": "Остров", "folder": "Остров", "mod": { "id": "alexsmobs", "name": "Alex's Mobs", "by": "thing" } },
            "changes": { "since": "2026-11-15T10:00:00Z", "items": [
                { "kind": "modUpdated", "name": "sodium", "from": "0.6.1", "to": "0.6.3" },
                { "kind": "jvmArgs", "name": "jvm" },
                { "kind": "configChanged", "name": "config/secret-place.toml" },
                { "kind": "java", "name": "launcher", "from": "21", "to": "25" }
            ] }
        }
    });
    let text = for_report(&kept.to_string());
    assert!(!text.contains("Остров"), "{text}");
    assert!(
        !text.contains("secret-place") && !text.contains("jvmArgs"),
        "{text}"
    );
    assert!(text.contains("sodium") && text.contains("alexsmobs") && text.contains("\"java\""));
    assert_eq!(for_report("not json"), "not json");
}

#[test]
fn a_broken_item_in_the_inventory_is_the_players_tick_and_its_mod_comes_from_the_stack() {
    let text = include_str!("fixtures/fabric-26.3-ticking-player-item-crash-report.txt");
    let mut d = report(text);
    assert_eq!(d.kind, CrashKind::TickingEntity);
    assert_eq!(d.details["entity"], "minecraft:player");
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(dir.path().join("saves/gametest")).unwrap();
    std::fs::write(dir.path().join("saves/gametest/session.lock"), "x").unwrap();
    attach(
        &mut d,
        Some((
            nothing_changed(),
            start(vec![a_mod("launchergametest", &["to.fenek.gametest"])]),
        )),
        dir.path(),
        SystemTime::UNIX_EPOCH,
        Some(text),
    );
    let found = d.in_world.unwrap();
    // This report has no level part: the world is the folder the game opened.
    assert_eq!(found.world.as_deref(), Some("gametest"));
    assert_eq!(found.culprit.unwrap().id, "launchergametest");
}

#[test]
fn a_real_neoforge_crash_names_the_mod_by_its_transformer_frame() {
    let text = include_str!("fixtures/neoforge-26.3-ticking-entity-crash-report.txt");
    let mut d = report(text);
    assert_eq!(d.kind, CrashKind::TickingEntity);
    assert_eq!(d.suspects, ["launchergametest"]);
    attach(
        &mut d,
        Some((
            nothing_changed(),
            start(vec![a_mod("launchergametest", &[])]),
        )),
        std::path::Path::new("/nonexistent"),
        SystemTime::UNIX_EPOCH,
        Some(text),
    );
    let found = d.in_world.unwrap();
    assert_eq!(found.world.as_deref(), Some("gametest"));
    let culprit = found.culprit.unwrap();
    // No packages known: NeoForge names the frame's mod.
    assert_eq!(
        (culprit.id.as_str(), culprit.by),
        ("launchergametest", FoundBy::Stack)
    );
}

#[test]
fn a_real_broken_block_entity_names_the_block_the_world_and_the_mod() {
    let text = include_str!("fixtures/fabric-26.3-ticking-block-entity-crash-report.txt");
    let mut d = report(text);
    assert_eq!(d.kind, CrashKind::TickingBlockEntity);
    assert_eq!(d.details["block"], "minecraft:brewing_stand");
    attach(
        &mut d,
        Some((
            nothing_changed(),
            start(vec![a_mod("launchergametest", &["to.fenek.gametest"])]),
        )),
        std::path::Path::new("/nonexistent"),
        SystemTime::UNIX_EPOCH,
        Some(text),
    );
    let found = d.in_world.unwrap();
    assert_eq!(found.world.as_deref(), Some("gametest"));
    let culprit = found.culprit.unwrap();
    // A game block: the mod comes from the first frame in its own classes.
    assert_eq!(
        (culprit.id.as_str(), culprit.by),
        ("launchergametest", FoundBy::Stack)
    );
}

#[test]
fn a_real_neoforge_broken_item_is_the_players_tick_with_the_mod_from_the_frame() {
    let text = include_str!("fixtures/neoforge-26.3-ticking-player-item-crash-report.txt");
    let mut d = report(text);
    assert_eq!(d.kind, CrashKind::TickingEntity);
    assert_eq!(d.details["entity"], "minecraft:player");
    attach(
        &mut d,
        Some((
            nothing_changed(),
            start(vec![a_mod("launchergametest", &[])]),
        )),
        std::path::Path::new("/nonexistent"),
        SystemTime::UNIX_EPOCH,
        Some(text),
    );
    let culprit = d.in_world.unwrap().culprit.unwrap();
    assert_eq!(
        (culprit.id.as_str(), culprit.by),
        ("launchergametest", FoundBy::Stack)
    );
}

#[test]
fn a_frame_of_the_game_or_the_loader_names_no_mod() {
    let lines = [
        "\tat TRANSFORMER/minecraft@26.3/net.minecraft.world.entity.Entity.tick(Entity.java:1)"
            .to_owned(),
        "\tat TRANSFORMER/neoforge@26.3.0.103/net.neoforged.Foo.bar(Foo.java:1)".to_owned(),
    ];
    let mods = [a_mod("minecraft", &[]), a_mod("neoforge", &[])];
    assert_eq!(culprit(None, &[], &lines, &mods), None);
}

#[test]
fn a_real_neoforge_broken_block_entity_names_the_block_and_the_mod() {
    let text = include_str!("fixtures/neoforge-26.3-ticking-block-entity-crash-report.txt");
    let mut d = report(text);
    assert_eq!(d.kind, CrashKind::TickingBlockEntity);
    assert_eq!(d.details["block"], "minecraft:brewing_stand");
    attach(
        &mut d,
        Some((
            nothing_changed(),
            start(vec![a_mod("launchergametest", &[])]),
        )),
        std::path::Path::new("/nonexistent"),
        SystemTime::UNIX_EPOCH,
        Some(text),
    );
    let found = d.in_world.unwrap();
    assert_eq!(found.world.as_deref(), Some("gametest"));
    assert_eq!(found.culprit.unwrap().id, "launchergametest");
}
