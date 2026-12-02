//! Loopback end-to-end tests for stopped-world host handoff (`wwf-handoff/1`).

use std::fs;
use std::sync::Arc;
use std::time::Duration;

use chrono::Utc;
use iroh::SecretKey;
use tokio::sync::watch;

use super::ALPN;
use super::give::{self, Given};
use super::manifest::{
    HandoffFile, assemble_world, blobs_dir, build_offer, valid_rel_path, validate_manifest,
};
use super::take::{self, Problem};
use crate::download::CancelToken;
use crate::loader::{LoaderChoice, LoaderKind};
use crate::storage::paths::DataRoot;
use crate::tunnel::endpoint::{Reach, bind_for};
use crate::worlds::ops::{Commands, CommandsMode};
use crate::worlds::pack::WorldPack;
use crate::worlds::properties::WorldSettings;
use crate::worlds::world;

fn temp_root() -> (tempfile::TempDir, DataRoot) {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    (dir, root)
}

#[tokio::test]
async fn loopback_handoff_transfers_modded_world_and_resets_host_fields() {
    let (_src_dir, src_root) = temp_root();
    let (_dst_dir, dst_root) = temp_root();

    let settings = WorldSettings {
        keep_open: true,
        commands: Commands {
            mode: CommandsMode::Owner,
            friends: Default::default(),
        },
        ..WorldSettings::default()
    };
    let mut src_world = world::create(&src_root, "Shared Base", "1.21.1", settings).unwrap();
    src_world.eula_accepted_at = Some(Utc::now());
    src_world.room_pack = Some("proj-123".into());
    src_world.pack = Some(WorldPack {
        generation: 1,
        loader: LoaderChoice {
            kind: LoaderKind::Fabric,
            version: "0.16.9".into(),
        },
        files: Vec::new(),
        made_at: Utc::now(),
        archive_sha256: None,
        server_manifest: Some(crate::storage::paths::Sha1::parse(&"a".repeat(40)).unwrap()),
        room: None,
        source: None,
    });
    world::save(&src_root, &src_world).unwrap();

    let server_dir = src_root.world_server_dir(src_world.id);
    fs::create_dir_all(server_dir.join("world/region")).unwrap();
    fs::create_dir_all(server_dir.join("config")).unwrap();
    fs::create_dir_all(src_root.world_pack_dir(src_world.id)).unwrap();
    fs::write(server_dir.join("world/level.dat"), b"level-data-bytes").unwrap();
    fs::write(
        server_dir.join("world/region/r.0.0.mca"),
        vec![42u8; 96 * 1024],
    )
    .unwrap();
    fs::write(server_dir.join("world/session.lock"), b"lock").unwrap();
    fs::write(server_dir.join("config/mod.toml"), b"enabled = true\n").unwrap();
    fs::write(
        server_dir.join("server.properties"),
        b"rcon.password=secret\n",
    )
    .unwrap();
    fs::write(
        src_root
            .world_pack_dir(src_world.id)
            .join("generation-1.mrpack"),
        b"zip-bytes",
    )
    .unwrap();

    let offer = Arc::new(build_offer(&src_root, src_world.id).unwrap());
    // Secret server.properties and session.lock are excluded.
    assert!(
        offer
            .manifest
            .files
            .iter()
            .all(|f| !f.path.contains("server.properties"))
    );
    assert!(
        offer
            .manifest
            .files
            .iter()
            .all(|f| !f.path.contains("session.lock"))
    );
    assert_eq!(offer.manifest.file_count, 4);

    let giver_ep = bind_for(Reach::Loopback, Some(ALPN), SecretKey::generate())
        .await
        .unwrap();
    let taker_ep = bind_for(Reach::Loopback, None, SecretKey::generate())
        .await
        .unwrap();
    let giver_addr = giver_ep.addr();
    let taker_id = taker_ep.id();

    let (_peer_tx, peer_rx) = watch::channel(Some(taker_id));
    let handoff_id = "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa";
    let expected_sha = offer.manifest_sha256.clone();

    let give_task = tokio::spawn(give::serve(
        vec![giver_ep],
        handoff_id.to_owned(),
        Arc::clone(&offer),
        peer_rx,
        Arc::new(|_| {}),
        CancelToken::new(),
        Duration::from_secs(15),
    ));

    let blobs = blobs_dir(&dst_root, handoff_id);
    // Pre-seed a valid partial file for r.0.0.mca to exercise resume from offset.
    fs::create_dir_all(&blobs).unwrap();
    let region_entry = offer
        .manifest
        .files
        .iter()
        .find(|f| f.path == "server/world/region/r.0.0.mca")
        .unwrap();
    fs::write(
        blobs.join(format!("{}.part", region_entry.sha256)),
        vec![42u8; 32 * 1024],
    )
    .unwrap();

    let received = take::fetch(
        &taker_ep,
        giver_addr,
        handoff_id,
        &expected_sha,
        &blobs,
        Arc::new(|_| {}),
        CancelToken::new(),
        Duration::from_secs(10),
    )
    .await
    .unwrap();
    taker_ep.close().await;
    assert_eq!(give_task.await.unwrap(), Given::Done);

    let assembled = assemble_world(&dst_root, &received, &blobs, handoff_id).unwrap();
    assert_ne!(assembled.id, src_world.id);
    assert!(assembled.eula_accepted_at.is_none());
    assert!(assembled.server.is_none());
    assert!(assembled.room_pack.is_none());
    assert!(!assembled.settings.keep_open);
    assert_eq!(assembled.settings.commands, Commands::default());
    assert!(assembled.pack.as_ref().unwrap().server_manifest.is_none());
    assert_eq!(
        fs::read(
            dst_root
                .world_server_dir(assembled.id)
                .join("world/level.dat")
        )
        .unwrap(),
        b"level-data-bytes"
    );
    assert_eq!(
        fs::read(
            dst_root
                .world_server_dir(assembled.id)
                .join("world/region/r.0.0.mca")
        )
        .unwrap(),
        vec![42u8; 96 * 1024]
    );
    assert_eq!(
        fs::read(
            dst_root
                .world_server_dir(assembled.id)
                .join("config/mod.toml")
        )
        .unwrap(),
        b"enabled = true\n"
    );
    assert_eq!(
        fs::read(
            dst_root
                .world_pack_dir(assembled.id)
                .join("generation-1.mrpack")
        )
        .unwrap(),
        b"zip-bytes"
    );
}

#[tokio::test]
async fn handoff_rejects_unauthorized_peer_and_invalid_paths_or_hashes() {
    assert!(!valid_rel_path("../escape"));
    assert!(!valid_rel_path("server/world/../../escape"));
    assert!(!valid_rel_path("server/server.properties"));
    assert!(!valid_rel_path("server/world/session.lock"));
    assert!(valid_rel_path("server/world/level.dat"));
    assert!(valid_rel_path("server/config/foo.toml"));
    assert!(valid_rel_path("pack/generation-1.mrpack"));

    let (_src_dir, src_root) = temp_root();
    let (_dst_dir, dst_root) = temp_root();
    let src_world = world::create(&src_root, "Safe", "1.21.1", WorldSettings::default()).unwrap();
    fs::create_dir_all(src_root.world_server_dir(src_world.id).join("world")).unwrap();
    fs::write(
        src_root
            .world_server_dir(src_world.id)
            .join("world/level.dat"),
        b"hello",
    )
    .unwrap();
    let offer = Arc::new(build_offer(&src_root, src_world.id).unwrap());

    // Tampered manifest fails validation against expected SHA-256.
    let mut bad = offer.manifest.clone();
    bad.files.push(HandoffFile {
        path: "server/world/../evil".into(),
        sha256: "a".repeat(64),
        size: 1,
    });
    assert!(validate_manifest(&bad, &offer.manifest_sha256).is_err());
    let bad_sha = bad.sha256().unwrap();
    assert!(validate_manifest(&bad, &bad_sha).is_err());

    // Unauthorized peer (different endpoint key than allowed_peer) is refused.
    let giver_ep = bind_for(Reach::Loopback, Some(ALPN), SecretKey::generate())
        .await
        .unwrap();
    let stranger_ep = bind_for(Reach::Loopback, None, SecretKey::generate())
        .await
        .unwrap();
    let expected_ep = SecretKey::generate().public();
    let giver_addr = giver_ep.addr();
    let (_tx, peer_rx) = watch::channel(Some(expected_ep));
    let cancel = CancelToken::new();
    let give_task = tokio::spawn(give::serve(
        vec![giver_ep],
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb".into(),
        Arc::clone(&offer),
        peer_rx,
        Arc::new(|_| {}),
        cancel.clone(),
        Duration::from_secs(10),
    ));

    let err = take::fetch(
        &stranger_ep,
        giver_addr,
        "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb",
        &offer.manifest_sha256,
        &blobs_dir(&dst_root, "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb"),
        Arc::new(|_| {}),
        CancelToken::new(),
        Duration::from_secs(5),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Problem::Dropped | Problem::Refused(_)));
    stranger_ep.close().await;
    cancel.cancel();
    assert_eq!(give_task.await.unwrap(), Given::Stopped);
}
