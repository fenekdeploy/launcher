use std::io::Write as _;

use sha2::{Digest as _, Sha256};

use super::files::testing;
use super::*;

fn zip_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for (name, body) in entries {
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        writer.start_file(*name, options).unwrap();
        writer.write_all(body).unwrap();
    }
    writer.finish().unwrap().into_inner()
}

fn sum(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

/// The built-in release read out of an archive (0.1.0) with its jar replaced by
/// `jar`, inside `archive`.
fn archived_release(jar: &[u8], archive: &[u8]) -> Release {
    let mut release = release_of("0.1.0").unwrap().clone();
    release.jar.sha256 = sum(jar);
    release.jar.size = jar.len() as u64;
    let pinned = release.archive.as_mut().unwrap();
    pinned.sha256 = sum(archive);
    pinned.size = archive.len() as u64;
    release
}

const DLL: &[u8] = b"MZ the runtime";
const SHADER: &[u8] = b"a shader";

fn test_jar() -> Vec<u8> {
    zip_bytes(&[
        ("fabric.mod.json", b"{}"),
        ("native/remix-sdk-win64/d3d9.dll", DLL),
        ("native/remix-sdk-win64/shaders/a.spv", SHADER),
        ("native/remix-sdk-arm64/d3d9.dll", b"MZ arm"),
        ("native/rtx.conf", b"rtx.x = 1"),
    ])
}

#[test]
fn the_built_in_releases_read() {
    let all = releases();
    assert_eq!(
        all.iter().map(|r| r.version.as_str()).collect::<Vec<_>>(),
        ["0.2.0", "0.1.1", "0.1.0"]
    );
    let allowed = |at: &str| SourcePolicy::RtxRemix.allows(&url::Url::parse(at).unwrap());
    let newest = release().expect("shared/rtx-remix.json reads");
    assert_eq!(newest.version, "0.2.0");
    assert_eq!(newest.game, "1.21.1");
    assert_eq!(newest.geforce, Driver(616, 92));
    assert_eq!(newest.spark, Driver(621, 1));
    // Its jar is a release file of its own, with NVIDIA's pack and world.
    assert!(newest.archive.is_none());
    assert!(allowed(&newest.jar.at) && newest.jar.at.ends_with(".jar"));
    assert_eq!(newest.download(), &newest.jar);
    assert_eq!(
        newest.materials_name(),
        Some("RTX-Remix-Materials-0.61.0.zip")
    );
    let (world, folder) = newest.world.as_ref().unwrap();
    assert!(allowed(&world.at));
    assert_eq!(folder, "NVIDIA RTX Demo");
    // 0.1.0's jar is read out of its archive; its pack and world are CurseForge's.
    let old = release_of("0.1.0").unwrap();
    assert!(old.jar.at.starts_with("mods/"));
    assert!(allowed(&old.archive.as_ref().unwrap().at));
    assert_eq!(old.materials_name(), Some("RTX-Remix-Materials-0.58.0.zip"));
    assert!(allowed(&old.materials.as_ref().unwrap().at));
    let (world, folder) = old.world.as_ref().unwrap();
    assert!(
        allowed(&world.at)
            && world
                .at
                .starts_with("https://mediafilez.forgecdn.net/files/")
    );
    assert_eq!(folder, "NVIDIA RTX Demo");
    // Nothing else of CurseForge's file host is a source of RTX Remix.
    assert!(!allowed("https://mediafilez.forgecdn.net/other/1/2/a.zip"));
    assert!(release_of("9.9.9").is_none());
}

#[test]
fn a_record_names_its_release_and_keeps_the_choices() {
    let newest = release().unwrap();
    let old = release_of("0.1.0").unwrap();
    let record = Record::new(newest, true, true);
    assert!(record.materials && record.world && !record.reports);
    assert_eq!(release_for(&record), Some(newest));
    // Moving to another release takes the player's new choices and keeps the reports'.
    let moved = Record {
        reports: true,
        ..record.clone()
    }
    .moved_to(old, true, false);
    assert_eq!(release_for(&moved), Some(old));
    assert!(moved.reports && moved.materials && !moved.world);
    // A release without the pack and the world never keeps them.
    let bare = Release {
        materials: None,
        world: None,
        ..old.clone()
    };
    let moved = record.clone().moved_to(&bare, true, true);
    assert!(!moved.materials && !moved.world);
    assert!(!Record::new(&bare, true, true).materials);
    // A record whose jar is no longer pinned has no release.
    let gone = Record {
        jar_sha256: "0".repeat(64),
        ..record
    };
    assert_eq!(release_for(&gone), None);
    // Records written before the pack and the world read as without them.
    let older: Record =
        serde_json::from_str(r#"{"version":"0.1.0","jarSha256":"ab","reports":false}"#).unwrap();
    assert!(!older.materials && !older.world);
}

use crate::net::SourcePolicy;

#[test]
fn a_list_with_anything_off_is_refused() {
    let good = PINS.to_owned();
    assert_eq!(parse(&good).map(|r| r.len()), Some(3));
    let url = &release_of("0.1.0").unwrap().archive.as_ref().unwrap().at;
    let jar_url = &release().unwrap().jar.at;
    let world_url = &release().unwrap().world.as_ref().unwrap().0.at;
    let cf_url = &release_of("0.1.0").unwrap().materials.as_ref().unwrap().at;
    assert!(cf_url.starts_with("https://mediafilez.forgecdn.net/files/"));
    let bad = [
        good.replace(jar_url, "https://github.com/someone/else/releases/download/v1/a.jar"),
        good.replace(jar_url, &jar_url.replace(".jar", ".exe")),
        good.replace(jar_url, &format!("{jar_url}#x")),
        good.replace(world_url, "https://evil.example/NVIDIAGameWorks/rtx-remix-minecraft/releases/download/v1/w.zip"),
        good.replace("\"NVIDIA RTX Demo\"", "\"../NVIDIA RTX Demo\""),
        good.replace("\"NVIDIA RTX Demo\"", "\"\""),
        good.replace("\"NVIDIA RTX Demo\"", "\" NVIDIA\""),
        good.replace("\"version\": \"0.1.0\"", "\"version\": \"0.1.1\""),
        // CurseForge holds a pack or a world, never the jar or its archive.
        good.replace(jar_url, "https://mediafilez.forgecdn.net/files/9306/880/a.jar"),
        good.replace(url, "https://mediafilez.forgecdn.net/files/9306/880/a.zip"),
        good.replace(cf_url, "https://mediafilez.forgecdn.net/files/9306/880/x/RTX-Remix-Materials-0.58.0.zip"),
        good.replace(cf_url, "https://mediafilez.forgecdn.net/files/93a6/880/RTX-Remix-Materials-0.58.0.zip"),
        good.replace(cf_url, "https://mediafilez.forgecdn.net/other/9306/880/RTX-Remix-Materials-0.58.0.zip"),
        good.replace(cf_url, "https://edge.forgecdn.net/files/9306/880/RTX-Remix-Materials-0.58.0.zip"),
        good.replace(cf_url, "http://mediafilez.forgecdn.net/files/9306/880/RTX-Remix-Materials-0.58.0.zip"),
        good.replace(cf_url, "https://mediafilez.forgecdn.net/files/9306/880/RTX-Remix-Materials-0.58.0.zip?x=1"),
        good.replace(cf_url, "https://mediafilez.forgecdn.net/files/9306/880/RTX-Remix-Materials-0.58.0.exe"),
        good.replace(cf_url, "https://mediafilez.forgecdn.net/files/9306/880/RTX%20Materials.zip"),
        // A jar with an address and an archive at once.
        good.replace("\"path\": \"mods/", "\"url\": \"mods/"),
        good.replace(url, "https://github.com/someone/else/releases/download/v1/a.zip"),
        good.replace(url, "https://evil.example/NVIDIAGameWorks/rtx-remix-minecraft/releases/download/v1/a.zip"),
        good.replace(url, &format!("{url}?x=1")),
        good.replace(url, "http://github.com/NVIDIAGameWorks/rtx-remix-minecraft/releases/download/v1/a.zip"),
        good.replace(url, "https://github.com/NVIDIAGameWorks/rtx-remix-minecraft/releases/download/v1/../../x/a.zip"),
        good.replace(url, "https://github.com/NVIDIAGameWorks/rtx-remix-minecraft/releases/download/v1/a.exe"),
        good.replace("\"mods/", "\"../mods/"),
        good.replace("\"mods/", "\"mods/x/"),
        good.replace("\"616.92\"", "\"616.9\""),
        good.replace("\"616.92\"", "\"latest\""),
        good.replace("\"version\": \"0.1.0\"", "\"version\": \"0.1.0 \""),
        good.replace("\"version\": \"0.1.0\"", "\"version\": \"1\""),
        good.replace("1031023911", "0"),
        good.replace("1031023911", "99999999999"),
        good.replace(
            &release().unwrap().jar.sha256,
            &release().unwrap().jar.sha256.to_ascii_uppercase(),
        ),
        good.replace("\"1.21.1\"", "\"1.21.1/../x\""),
        "{}".to_owned(),
        "[]".to_owned(),
        "not json".to_owned(),
        format!("{good}{}", " ".repeat(70_000)),
    ];
    for (i, text) in bad.iter().enumerate() {
        assert!(parse(text).is_none(), "case {i}");
    }
}

#[test]
fn cards_by_their_names() {
    for name in [
        "NVIDIA GeForce RTX 3050",
        "NVIDIA GeForce RTX 3060 Ti",
        "NVIDIA GeForce RTX 4090",
        "NVIDIA GeForce RTX 5070 Laptop GPU",
        "nvidia geforce rtx 5090 d",
    ] {
        assert_eq!(kind(name), Some(Kind::GeForce), "{name}");
    }
    assert_eq!(kind("NVIDIA RTX Spark"), Some(Kind::Spark));
    for name in [
        "NVIDIA GeForce RTX 2080 Ti",
        "NVIDIA GeForce GTX 1660 SUPER",
        "NVIDIA RTX A2000",
        "NVIDIA RTX 2000 Ada Generation",
        "AMD Radeon RX 7600",
        "Intel(R) UHD Graphics",
        "",
        "RTX",
        "GeForce RTX 30",
        "GeForce RTX 30000",
    ] {
        assert_eq!(kind(name), None, "{name}");
    }
    assert_eq!(
        kind(&format!("NVIDIA GeForce RTX 4090{}", " x".repeat(200))),
        None
    );
}

#[test]
fn nvidia_drivers_from_windows_versions() {
    assert_eq!(nvidia_driver("32.0.16.1692"), Some(Driver(616, 92)));
    assert_eq!(nvidia_driver("32.0.16.2101"), Some(Driver(621, 1)));
    assert_eq!(nvidia_driver("31.0.15.5222"), Some(Driver(552, 22)));
    assert_eq!(nvidia_driver(" 32.0.15.6094 "), Some(Driver(560, 94)));
    for junk in [
        "",
        "616.92",
        "32.0.16",
        "32.0.16.1692.1",
        "32.0.16.99999",
        "a.b.c.d",
        "32.0.-1.1692",
        "32..16.1692",
    ] {
        assert_eq!(nvidia_driver(junk), None, "{junk}");
    }
    assert!(Driver(616, 92) > Driver(616, 9));
    assert!(Driver(617, 0) > Driver(616, 99));
    assert_eq!(Driver(621, 1).to_string(), "621.01");
}

fn card(hardware: &str, name: &str, driver: &str) -> Adapter {
    Adapter {
        hardware: hardware.to_owned(),
        name: name.to_owned(),
        driver: driver.to_owned(),
        ..Adapter::default()
    }
}

#[test]
fn the_best_card_decides() {
    let release = release().unwrap();
    let nvidia = "PCI\\VEN_10DE&DEV_2C58";
    let ready = card(nvidia, "NVIDIA GeForce RTX 5070 Laptop GPU", "32.0.16.1692");
    let old = card(nvidia, "NVIDIA GeForce RTX 3060", "31.0.15.5222");
    let intel = card(
        "pci\\ven_8086&dev_a7a0",
        "Intel(R) Iris(R) Xe Graphics",
        "31.0.101.5186",
    );
    let check = check_cards(&[intel.clone(), old.clone(), ready.clone()], release);
    assert_eq!(check.fit, Fit::Ready);
    assert_eq!(
        check.card.as_deref(),
        Some("NVIDIA GeForce RTX 5070 Laptop GPU")
    );
    assert_eq!(check.driver.as_deref(), Some("616.92"));
    let check = check_cards(&[intel.clone(), old], release);
    assert_eq!(check.fit, Fit::OldDriver);
    assert_eq!(check.driver.as_deref(), Some("552.22"));
    assert_eq!(check.needs.as_deref(), Some("616.92"));
    assert_eq!(check_cards(&[intel], release).fit, Fit::NoCard);
    assert_eq!(check_cards(&[], release).fit, Fit::NoCard);
    // A name that says RTX on another maker's hardware ID is not the card.
    let fake = card(
        "pci\\ven_1002&dev_73ff",
        "NVIDIA GeForce RTX 4090",
        "32.0.16.1692",
    );
    assert_eq!(check_cards(&[fake], release).fit, Fit::NoCard);
    // A driver Windows does not tell is an old one.
    let unknown = card(nvidia, "NVIDIA GeForce RTX 4070", "");
    assert_eq!(check_cards(&[unknown], release).fit, Fit::OldDriver);
    let spark = card(nvidia, "NVIDIA RTX Spark", "32.0.16.1692");
    assert_eq!(check_cards(&[spark], release).fit, Fit::OldDriver);
    let spark = card(nvidia, "NVIDIA RTX Spark", "32.0.16.2101");
    assert_eq!(check_cards(&[spark], release).fit, Fit::Ready);
}

fn jar_with(ids: &[&str], path: &str) -> LocalJar {
    LocalJar {
        natives: mod_meta::Natives::default(),
        path: path.to_owned(),
        manifests: vec![mod_meta::Manifest {
            loader: mod_meta::Loader::Fabric,
            mcmod: false,
            mods: ids
                .iter()
                .map(|id| mod_meta::Provided {
                    id: (*id).to_owned(),
                    version: None,
                    name: None,
                    nested: false,
                    side: mod_meta::Side::default(),
                    alias: false,
                })
                .collect(),
            needs: Vec::new(),
            breaks: Vec::new(),
        }],
    }
}

#[test]
fn rendering_mods_are_in_the_way() {
    let local = vec![
        jar_with(&["fabric-api"], "mods/fabric-api.jar"),
        jar_with(&["sodium"], "mods/sodium.jar"),
        jar_with(&["iris"], "mods/iris.jar.disabled"),
        jar_with(&["pack", "c2me"], "mods/pack.jar"),
        jar_with(&[MOD_ID], "mods/rtx.jar"),
    ];
    assert_eq!(conflicts(&local), vec!["c2me", MOD_ID, "sodium"]);
    assert!(conflicts(&local[..1]).is_empty());
}

#[test]
fn the_choice_is_written_and_other_lines_kept() {
    assert_eq!(
        consent::with_choice(None, false),
        "allowCrashReporting = False\nallowUsageTracking = False\n"
    );
    let old = "neverShowFirstUseGuide = True\nallowCrashReporting = True\n allowUsageTracking=True\nrtx.x = 2";
    assert_eq!(
        consent::with_choice(Some(old), false),
        "neverShowFirstUseGuide = True\nrtx.x = 2\nallowCrashReporting = False\nallowUsageTracking = False\n"
    );
    assert!(consent::with_choice(Some(old), true).ends_with("allowUsageTracking = True\n"));
    // XXH3-64 of nothing, as the reference implementation gives it.
    assert_eq!(consent::file_name_for(""), "2d06800538d394c2.conf");
    assert_eq!(consent::file_name_for(r"C:\Games\x").len(), 21);
}

#[test]
fn consent_files_are_written_for_each_root() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path().join("game");
    std::fs::create_dir_all(&game).unwrap();
    let dir = temp.path().join("settings");
    consent::write(&dir, &[game.clone(), temp.path().join("missing")], false).unwrap();
    let files: Vec<_> = std::fs::read_dir(&dir).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    let text = std::fs::read_to_string(files[0].path()).unwrap();
    assert!(text.contains("allowCrashReporting = False"));
    consent::write(&dir, &[game], true).unwrap();
    let text = std::fs::read_to_string(files[0].path()).unwrap();
    assert!(text.contains("allowUsageTracking = True") && !text.contains("False"));
}

#[test]
fn reports_and_dumps_go() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let sentry = game.join("rtx-remix/logs/.sentry-native/x");
    std::fs::create_dir_all(&sentry).unwrap();
    std::fs::write(sentry.join("envelope"), b"e").unwrap();
    std::fs::create_dir_all(game.join("rtx-remix/crash")).unwrap();
    std::fs::write(game.join("rtx-remix/crash/a.DMP"), b"d").unwrap();
    std::fs::write(game.join("b.dmp"), b"d").unwrap();
    std::fs::create_dir_all(game.join("saves/w")).unwrap();
    std::fs::write(game.join("saves/w/keep.dmp"), b"d").unwrap();
    std::fs::write(game.join("rtx-remix/logs/remix-dxvk.log"), b"log").unwrap();
    consent::clear_reports(game);
    assert!(!game.join("rtx-remix/logs/.sentry-native").exists());
    assert!(!game.join("rtx-remix/crash/a.DMP").exists());
    assert!(!game.join("b.dmp").exists());
    assert!(game.join("saves/w/keep.dmp").exists());
    assert!(game.join("rtx-remix/logs/remix-dxvk.log").exists());
}

#[test]
fn only_the_pinned_jar_is_read_out_of_the_archive() {
    let temp = tempfile::tempdir().unwrap();
    let jar = test_jar();
    let path = release_of("0.1.0").unwrap().jar.at.clone();
    let archive = zip_bytes(&[("install.bat", b"echo"), (path.as_str(), &jar)]);
    let release = archived_release(&jar, &archive);
    let archive_path = temp.path().join("a.zip");
    std::fs::write(&archive_path, &archive).unwrap();
    let to = temp.path().join("out.jar");
    testing::take(&archive_path, &release, &to).unwrap();
    assert_eq!(std::fs::read(&to).unwrap(), jar);
    // Another jar under the pinned name is refused and leaves nothing.
    let other = zip_bytes(&[(path.as_str(), b"not the jar")]);
    std::fs::write(&archive_path, &other).unwrap();
    let to = temp.path().join("other.jar");
    assert!(testing::take(&archive_path, &release, &to).is_err());
    assert!(!to.exists());
    assert!(!to.with_extension("jar.part").exists());
    // An archive without it.
    std::fs::write(&archive_path, zip_bytes(&[("mods/else.jar", &jar)])).unwrap();
    assert!(testing::take(&archive_path, &release, &to).is_err());
}

#[test]
fn runtime_paths_in_the_jar_are_plain() {
    assert_eq!(
        testing::relative_path("a/b.dll").as_deref(),
        Some("a/b.dll")
    );
    for bad in [
        "", "../a", "a/../b", "a//b", "./a", "a\\b", "c:/a", "a/\u{0}",
    ] {
        assert_eq!(testing::relative_path(bad), None, "{bad:?}");
    }
    let temp = tempfile::tempdir().unwrap();
    let jar = zip_bytes(&[("native/remix-sdk-win64/../evil.dll", DLL)]);
    let path = temp.path().join("j.jar");
    std::fs::write(&path, &jar).unwrap();
    assert!(testing::list_of_jar(&path, &archived_release(&jar, b"")).is_err());
    let jar = zip_bytes(&[("fabric.mod.json", b"{}")]);
    std::fs::write(&path, &jar).unwrap();
    assert!(testing::list_of_jar(&path, &archived_release(&jar, b"")).is_err());
}

fn unpack(game: &std::path::Path) {
    let sdk = game.join(files::SDK_DIR);
    std::fs::create_dir_all(sdk.join("shaders")).unwrap();
    std::fs::write(sdk.join("d3d9.dll"), DLL).unwrap();
    std::fs::write(sdk.join("shaders/a.spv"), SHADER).unwrap();
    std::fs::write(game.join(files::MARKER), "0.1.0|remix-sdk-win64").unwrap();
}

#[cfg(not(target_arch = "aarch64"))]
#[test]
fn the_runtime_in_the_game_folder_is_checked() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().join("data")).unwrap();
    let game = temp.path().join("game");
    std::fs::create_dir_all(&game).unwrap();
    let jar = test_jar();
    let release = archived_release(&jar, b"");
    assert!(verified_jar(&root, &release).is_none());
    let kept = testing::keep(&root, &release, &jar).unwrap();
    assert_eq!(
        verified_jar(&root, &release).as_deref(),
        Some(kept.as_path())
    );

    // Not unpacked yet: a marker alone goes.
    std::fs::write(game.join(files::MARKER), "0.1.0|remix-sdk-win64").unwrap();
    assert!(!files::check_runtime(&root, &release, &game).unwrap());
    assert!(!game.join(files::MARKER).exists());

    unpack(&game);
    assert!(files::check_runtime(&root, &release, &game).unwrap());
    // Files the runtime writes that cannot run stay fine.
    std::fs::write(game.join("remix-sdk/cache.bin"), b"c").unwrap();
    assert!(files::check_runtime(&root, &release, &game).unwrap());

    // A changed program, a program that is not the jar's, a missing file, a changed
    // size: everything goes, and the mod unpacks again.
    for change in [
        |g: &std::path::Path| {
            std::fs::write(g.join("remix-sdk/d3d9.dll"), b"MZ evil!!!!!!!").unwrap()
        },
        |g: &std::path::Path| std::fs::write(g.join("remix-sdk/version.dll"), b"MZ").unwrap(),
        |g: &std::path::Path| std::fs::write(g.join("remix-sdk/shaders/x.DLL"), b"MZ").unwrap(),
        |g: &std::path::Path| {
            std::fs::write(g.join("remix-sdk/d3d9.dll.manifest"), b"<x/>").unwrap()
        },
        |g: &std::path::Path| std::fs::create_dir_all(g.join("remix-sdk/java.exe.local")).unwrap(),
        |g: &std::path::Path| std::fs::remove_file(g.join("remix-sdk/shaders/a.spv")).unwrap(),
        |g: &std::path::Path| {
            std::fs::write(g.join("remix-sdk/shaders/a.spv"), b"longer shader").unwrap()
        },
    ] {
        unpack(&game);
        change(&game);
        std::fs::create_dir_all(game.join("remix-sdk.old-123")).unwrap();
        assert!(!files::check_runtime(&root, &release, &game).unwrap());
        assert!(!game.join(files::SDK_DIR).exists());
        assert!(!game.join(files::MARKER).exists());
        assert!(!game.join("remix-sdk.old-123").exists());
    }

    // A jar that changed on disk is no longer the verified one.
    std::fs::write(&kept, b"changed").unwrap();
    assert!(verified_jar(&root, &release).is_none());
    assert!(files::check_runtime(&root, &release, &game).is_err());
}

#[cfg(unix)]
#[test]
fn a_link_in_the_runtime_is_not_followed() {
    let temp = tempfile::tempdir().unwrap();
    let root = DataRoot::new(temp.path().join("data")).unwrap();
    let game = temp.path().join("game");
    std::fs::create_dir_all(&game).unwrap();
    let jar = test_jar();
    let release = archived_release(&jar, b"");
    testing::keep(&root, &release, &jar).unwrap();
    let outside = temp.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("keep.txt"), b"k").unwrap();
    unpack(&game);
    std::os::unix::fs::symlink(&outside, game.join("remix-sdk/shaders/link")).unwrap();
    assert!(!files::check_runtime(&root, &release, &game).unwrap());
    assert!(outside.join("keep.txt").exists());
    // The runtime folder itself as a link: removed as a link, its target kept.
    std::os::unix::fs::symlink(&outside, game.join(files::SDK_DIR)).unwrap();
    assert!(!files::check_runtime(&root, &release, &game).unwrap());
    assert!(outside.join("keep.txt").exists());
}

#[test]
fn packs_and_imports_never_bring_the_runtime() {
    for path in [
        "remix-sdk/d3d9.dll",
        "remix-sdk/shaders/a.spv",
        "remix-sdk.staging/d3d9.dll",
        ".rtx-remix-version",
        "rtx.conf",
        "rtx.conf.staging",
        "textures/rtx/a.dds",
        "rtx-remix/mods/minecraft-logic/water.conf",
        "rtx-remix/logs/.sentry-native/x",
    ] {
        assert!(!crate::mods::pack::pack_path(path), "{path}");
    }
}

#[test]
fn nvidias_pack_is_turned_on_above_fabrics() {
    use super::extras::with_pack;
    const NAME: &str = "RTX-Remix-Materials-0.61.0.zip";
    // A game folder the game never started in gets a file with the version and the list.
    assert_eq!(
        with_pack(None, NAME, "1.21.1").unwrap(),
        "version:3955\nresourcePacks:[\"vanilla\",\"fabric\",\"file/RTX-Remix-Materials-0.61.0.zip\"]\n"
    );
    // Above Fabric's own pack, below the player's; every other line kept.
    let text = "version:3955\nfov:0.5\nresourcePacks:[\"vanilla\",\"fabric\",\"file/Mine.zip\"]\nlang:ru_ru\n";
    let out = with_pack(Some(text), NAME, "1.21.1").unwrap();
    assert_eq!(
        out,
        "version:3955\nfov:0.5\nresourcePacks:[\"vanilla\",\"fabric\",\"file/RTX-Remix-Materials-0.61.0.zip\",\"file/Mine.zip\"]\nlang:ru_ru\n"
    );
    // On already: nothing to write.
    assert_eq!(with_pack(Some(&out), NAME, "1.21.1"), None);
    // An older one of NVIDIA's goes for the new one; without Fabric's, it goes on top.
    let old = "resourcePacks:[\"vanilla\",\"file/RTX-Remix-Materials-0.60.0.zip\"]\n";
    assert_eq!(
        with_pack(Some(old), NAME, "1.21.1").unwrap(),
        "resourcePacks:[\"vanilla\",\"file/RTX-Remix-Materials-0.61.0.zip\"]\n"
    );
    // A file without the list, or with a list that does not read, gets a fresh one.
    let junk = "fov:0.5\nresourcePacks:[1,2\n";
    let fixed = with_pack(Some(junk), NAME, "1.21.1").unwrap();
    assert!(fixed.starts_with("fov:0.5\nresourcePacks:[\"vanilla\",\"fabric\",\"file/RTX"));
    assert!(
        with_pack(Some("fov:0.5\n"), NAME, "1.21.1")
            .unwrap()
            .ends_with(
                "resourcePacks:[\"vanilla\",\"fabric\",\"file/RTX-Remix-Materials-0.61.0.zip\"]\n"
            )
    );
}

#[test]
fn a_pack_turned_off_is_taken_out_of_the_list_only() {
    use super::extras::without_pack;
    let on = "fov:0.5\nresourcePacks:[\"vanilla\",\"fabric\",\"file/RTX-Remix-Materials-0.58.0.zip\",\"file/mine.zip\"]\nlang:en_us\n";
    assert_eq!(
        without_pack(on).as_deref(),
        Some("fov:0.5\nresourcePacks:[\"vanilla\",\"fabric\",\"file/mine.zip\"]\nlang:en_us\n")
    );
    // Nothing of NVIDIA's on, no list, a list that does not read: left as it is.
    assert_eq!(
        without_pack("resourcePacks:[\"vanilla\",\"file/mine.zip\"]\n"),
        None
    );
    assert_eq!(without_pack("fov:0.5\n"), None);
    assert_eq!(
        without_pack("resourcePacks:[file/RTX-Remix-Materials-0.58.0.zip\n"),
        None
    );
}

#[test]
fn the_pack_is_copied_once_and_never_through_a_link() {
    use super::extras::place_pack;
    const NAME: &str = "RTX-Remix-Materials-0.61.0.zip";
    let temp = tempfile::tempdir().unwrap();
    let kept = temp.path().join("kept.zip");
    std::fs::write(&kept, b"the pack").unwrap();
    let game = temp.path().join("game");
    place_pack(&kept, &game, NAME, "1.21.1").unwrap();
    assert_eq!(
        std::fs::read(game.join("resourcepacks").join(NAME)).unwrap(),
        b"the pack"
    );
    let options = std::fs::read_to_string(game.join("options.txt")).unwrap();
    assert!(options.contains("\"file/RTX-Remix-Materials-0.61.0.zip\""));
    // Again: the same file stays, the options are not written twice.
    place_pack(&kept, &game, NAME, "1.21.1").unwrap();
    let left: Vec<_> = std::fs::read_dir(game.join("resourcepacks"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(left, [std::ffi::OsString::from(NAME)]);
    // A folder in the pack's place is not replaced.
    let other = temp.path().join("other");
    std::fs::create_dir_all(other.join("resourcepacks").join(NAME)).unwrap();
    assert!(place_pack(&kept, &other, NAME, "1.21.1").is_err());
    #[cfg(unix)]
    {
        let linked = temp.path().join("linked");
        std::fs::create_dir_all(linked.join("resourcepacks")).unwrap();
        let outside = temp.path().join("outside.zip");
        std::fs::write(&outside, b"x").unwrap();
        std::os::unix::fs::symlink(&outside, linked.join("resourcepacks").join(NAME)).unwrap();
        assert!(place_pack(&kept, &linked, NAME, "1.21.1").is_err());
        assert_eq!(std::fs::read(&outside).unwrap(), b"x");
        // A link the game left at the old copy's name is never written through.
        let parted = temp.path().join("parted");
        std::fs::create_dir_all(parted.join("resourcepacks")).unwrap();
        std::os::unix::fs::symlink(
            &outside,
            parted.join("resourcepacks").join(format!(".{NAME}.part")),
        )
        .unwrap();
        place_pack(&kept, &parted, NAME, "1.21.1").unwrap();
        assert_eq!(std::fs::read(&outside).unwrap(), b"x");
        assert_eq!(
            std::fs::read(parted.join("resourcepacks").join(NAME)).unwrap(),
            b"the pack"
        );
    }
}

mod signed_list {
    use base64::Engine as _;

    use super::super::list::{Taken, take, verify};
    use super::super::{Release, built_in, choose};

    struct Keys {
        pk: minisign::PublicKey,
        sk: minisign::SecretKey,
    }

    fn b64(text: &str) -> String {
        base64::engine::general_purpose::STANDARD.encode(text)
    }

    fn keys() -> Keys {
        let pair = minisign::KeyPair::generate_unencrypted_keypair().unwrap();
        Keys {
            pk: pair.pk,
            sk: pair.sk,
        }
    }

    const NOW: u64 = 1_800_000_000;
    const DAY: u64 = 86_400;

    /// The list the update service signs: the repository's releases with a head.
    fn list_json(kind: &str, serial: u64, expires: u64, releases: serde_json::Value) -> String {
        serde_json::json!({
            "kind": kind,
            "serial": serial,
            "expires": expires,
            "releases": releases,
        })
        .to_string()
    }

    fn repository_releases() -> serde_json::Value {
        let pins: serde_json::Value =
            serde_json::from_str(include_str!("../../../shared/rtx-remix.json")).unwrap();
        pins["releases"].clone()
    }

    impl Keys {
        fn public(&self) -> String {
            b64(&self.pk.to_box().unwrap().to_string())
        }

        fn envelope(&self, list: &str, comment: &str) -> Vec<u8> {
            let signature = minisign::sign(
                Some(&self.pk),
                &self.sk,
                list.as_bytes(),
                Some(comment),
                None,
            )
            .unwrap();
            serde_json::to_vec(&serde_json::json!({
                "list": list,
                "signature": b64(&signature.to_string()),
            }))
            .unwrap()
        }

        fn signed(&self, serial: u64, expires: u64, releases: serde_json::Value) -> Vec<u8> {
            self.envelope(
                &list_json("rtx-remix", serial, expires, releases),
                &format!(
                    "timestamp:{serial}\tfile:rtx-remix.json\tkind:rtx-remix\tserial:{serial}"
                ),
            )
        }
    }

    #[test]
    fn a_signed_list_verifies_and_nothing_else_does() {
        let keys = keys();
        let good = keys.signed(NOW, NOW + 30 * DAY, repository_releases());
        let listed = verify(&keys.public(), &good, NOW + 1).unwrap();
        assert_eq!(listed.serial, NOW);
        assert_eq!(listed.releases, built_in());

        // Another key; expired; held too long; changed after signing.
        assert!(verify(&self::keys().public(), &good, NOW + 1).is_none());
        assert!(verify(&keys.public(), &good, NOW + 30 * DAY).is_none());
        let long = keys.signed(NOW, NOW + 121 * DAY, repository_releases());
        assert!(verify(&keys.public(), &long, NOW + 1).is_none());
        let mut changed: serde_json::Value = serde_json::from_slice(&good).unwrap();
        let text = changed["list"].as_str().unwrap().replace("0.1.1", "0.1.9");
        changed["list"] = text.into();
        assert!(
            verify(
                &keys.public(),
                &serde_json::to_vec(&changed).unwrap(),
                NOW + 1
            )
            .is_none()
        );

        // Another signed file of ours: another kind or serial in the comment or list.
        let list = list_json("rtx-remix", NOW, NOW + DAY, repository_releases());
        for comment in [
            format!("timestamp:{NOW}\tfile:routes.json\tkind:routes\tserial:{NOW}"),
            format!(
                "timestamp:{NOW}\tfile:rtx-remix.json\tkind:rtx-remix\tserial:{}",
                NOW + 1
            ),
            format!("timestamp:{NOW}\tfile:launcher.tar.gz\tversion:1.0.0"),
        ] {
            assert!(verify(&keys.public(), &keys.envelope(&list, &comment), NOW + 1).is_none());
        }
        let routes = list_json("routes", NOW, NOW + DAY, repository_releases());
        let comment = format!("timestamp:{NOW}\tfile:rtx-remix.json\tkind:rtx-remix\tserial:{NOW}");
        assert!(verify(&keys.public(), &keys.envelope(&routes, &comment), NOW + 1).is_none());

        // A signed release that is not as the built-in ones must be: another host.
        let mut releases = repository_releases();
        releases[0]["jar"]["url"] = "https://evil.example/a.jar".into();
        assert!(
            verify(
                &keys.public(),
                &keys.signed(NOW, NOW + DAY, releases),
                NOW + 1
            )
            .is_none()
        );

        for junk in [&b""[..], b"{}", b"null", b"{\"list\": 1, \"signature\": 2}"] {
            assert!(verify(&keys.public(), junk, NOW + 1).is_none());
        }
        let big = vec![b' '; 65 * 1024];
        assert!(verify(&keys.public(), &big, NOW + 1).is_none());
    }

    fn with_version(release: &Release, version: &str) -> Release {
        Release {
            version: version.to_owned(),
            ..release.clone()
        }
    }

    #[test]
    fn a_list_is_used_while_it_holds_and_is_not_behind_the_launcher() {
        let built = built_in();
        let newer = [with_version(&built[0], "0.2.10"), built[0].clone()];
        let older = [with_version(&built[0], "0.1.0")];
        let same = [built[0].clone()];
        assert_eq!(choose(built, None, NOW), built);
        assert_eq!(choose(built, Some((NOW + DAY, &newer)), NOW), &newer);
        // The newest the same: the list's, which may take an older release out.
        assert_eq!(choose(built, Some((NOW + DAY, &same)), NOW), &same);
        // Behind the launcher, or no longer holding: the built-in releases.
        assert_eq!(choose(built, Some((NOW + DAY, &older)), NOW), built);
        assert_eq!(choose(built, Some((NOW, &newer)), NOW), built);
    }

    #[test]
    fn only_a_newer_list_is_kept() {
        let keys = keys();
        let temp = tempfile::tempdir().unwrap();
        let root = crate::storage::paths::DataRoot::new(temp.path().to_path_buf()).unwrap();
        let now = super::super::list::now();
        // The repository's releases, so the list in use stays the same for the
        // other tests.
        let first = keys.signed(now - 10, now + DAY, repository_releases());
        assert_eq!(
            take(&root, &keys.public(), &first, now),
            Taken::New("0.2.0".into())
        );
        assert!(temp.path().join("rtx").join("list.json").exists());
        assert_eq!(take(&root, &keys.public(), &first, now), Taken::Same);
        let older = keys.signed(now - 20, now + DAY, repository_releases());
        assert_eq!(take(&root, &keys.public(), &older, now), Taken::Same);
        assert_eq!(
            take(&root, &self::keys().public(), &first, now),
            Taken::Refused
        );
    }
}

#[cfg(unix)]
#[test]
fn clearing_reports_never_follows_a_folder_the_game_linked() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(outside.join("sub")).unwrap();
    std::fs::create_dir_all(outside.join("logs/.sentry-native")).unwrap();
    std::fs::write(outside.join("sub/keep.dmp"), b"x").unwrap();
    std::fs::write(outside.join("keep.dmp"), b"x").unwrap();
    std::fs::write(outside.join("logs/.sentry-native/keep.txt"), b"x").unwrap();
    let game = dir.path().join("game");
    std::fs::create_dir(&game).unwrap();
    std::os::unix::fs::symlink(&outside, game.join("rtx-remix")).unwrap();
    std::os::unix::fs::symlink(&outside, game.join("crash")).unwrap();
    after_game(&game);
    assert!(outside.join("sub/keep.dmp").exists());
    assert!(outside.join("keep.dmp").exists());
    assert!(outside.join("logs/.sentry-native/keep.txt").exists());
}
