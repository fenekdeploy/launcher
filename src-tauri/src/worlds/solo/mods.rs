//! A player's own game with mods opened for friends: guests get its
//! mods by the rules of worlds with mods (W12). Every mod jar of the
//! installation must be in the catalog; one that is not stops the opening
//! and is named on the Worlds tab. The client side goes to the catalog as a
//! room pack once for each set of files, and the room's sessions name it, so
//! a guest installs it into their room installation as for any world.
//!
//! What was published is kept in `worlds/solo/<world>.json`: the set's
//! fingerprint and the catalog's project and version, so the next opening
//! with the same mods publishes nothing.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest as _;

use crate::error::{LauncherError, LauncherResult};
use crate::mods::publish::Published;
use crate::storage::paths::DataRoot;
use crate::worlds::pack::{self, Built, PublishRoom};
use crate::worlds::service::SessionPack;

/// Names a band lists before it stops.
pub const MAX_NAMES: usize = 30;
/// A kept record is never this large.
const MAX_RECORD: u64 = 4096;

/// What the catalog holds for one world's room pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    fingerprint: String,
    project: String,
    version: String,
    sha256: String,
    mods: u32,
}

/// The set of files a guest gets, and the game and loader they run with: the
/// same set has the same fingerprint, whatever the order.
pub fn fingerprint(built: &Built, minecraft: &str) -> String {
    let loader = &built.pack.loader;
    let mut lines: Vec<String> = built
        .pack
        .files
        .iter()
        .filter(|f| f.side.on_client())
        .map(|f| format!("{}\t{}", f.path, f.sha256.as_str()))
        .collect();
    lines.sort_unstable();
    let mut digest = sha2::Sha256::new();
    digest.update(format!("{minecraft}\n{:?}\n{}\n", loader.kind, loader.version).as_bytes());
    for line in lines {
        digest.update(line.as_bytes());
        digest.update(b"\n");
    }
    hex::encode(digest.finalize())
}

/// Where a world's record is; `None` for an ID that is not a world's.
fn record_path(root: &DataRoot, world: &str) -> Option<PathBuf> {
    let id = uuid::Uuid::parse_str(world).ok()?;
    Some(
        root.solo_worlds_dir()
            .join(format!("{}.json", id.hyphenated())),
    )
}

fn read_record(path: &Path) -> Option<Record> {
    let meta = std::fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_RECORD {
        return None;
    }
    let record: Record = serde_json::from_slice(&std::fs::read(path).ok()?).ok()?;
    let pack = SessionPack {
        version: record.version.clone(),
        sha256: record.sha256.clone(),
        mods: Some(record.mods),
    };
    (pack.valid() && record.fingerprint.len() == 64 && !record.project.is_empty()).then_some(record)
}

/// The room pack of `built` for the world `world`: the one published before
/// for the same files, else a new one (a new version of the world's room
/// pack when it has one).
pub async fn room_pack(
    root: &DataRoot,
    world: &str,
    built: Built,
    minecraft: &str,
    publish: PublishRoom,
) -> LauncherResult<SessionPack> {
    let path = record_path(root, world)
        .ok_or_else(|| LauncherError::invalid_input("This world can’t be opened to friends."))?;
    let fingerprint = fingerprint(&built, minecraft);
    let before = read_record(&path);
    if let Some(record) = before.as_ref().filter(|r| r.fingerprint == fingerprint) {
        return Ok(SessionPack {
            version: record.version.clone(),
            sha256: record.sha256.clone(),
            mods: Some(record.mods),
        });
    }
    let mods = pack::room_mods(&built.pack);
    let (archive, sha256) = {
        let (dir, minecraft) = (root.solo_worlds_dir(), minecraft.to_owned());
        tokio::task::spawn_blocking(move || pack::room_archive_from(&built, &minecraft, &dir))
            .await
            .map_err(|_| LauncherError::internal("Couldn’t save the world’s mod pack."))??
    };
    let published = publish(archive.clone(), before.map(|r| r.project)).await;
    let _ = std::fs::remove_file(&archive);
    let (project, version) = match published? {
        Published::Published {
            project_id,
            version_id,
            ..
        } => (project_id, version_id),
        Published::Refused { paths, .. } | Published::OwnRefused { paths, .. } => {
            return Err(pack::refused_by_catalog(&paths));
        }
        // Only a co-author's update to a code is ever behind.
        Published::Behind { .. } => return Err(pack::refused_by_catalog(&[])),
    };
    let record = Record {
        fingerprint,
        project,
        version,
        sha256: sha256.to_string(),
        mods,
    };
    let bytes = serde_json::to_vec(&record)
        .map_err(|_| LauncherError::internal("Couldn’t save the world’s mod pack."))?;
    // A record that could not be kept only means publishing again next time.
    let _ = crate::storage::atomic::write(&path, &bytes);
    Ok(SessionPack {
        version: record.version,
        sha256: record.sha256,
        mods: Some(record.mods),
    })
}

/// The names a band lists: at most [`MAX_NAMES`], the rest as one `…`.
pub fn listed(mut names: Vec<String>) -> Vec<String> {
    if names.len() > MAX_NAMES {
        names.truncate(MAX_NAMES);
        names.push("…".to_owned());
    }
    names
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::sync::{Arc, Mutex};

    use super::*;
    use crate::loader::{LoaderChoice, LoaderKind};
    use crate::storage::paths::{Sha1, Sha256};
    use crate::worlds::pack::{PackFile, Side, SideFrom, WorldPack};

    const WORLD: &str = "6f1d3b8e-2c4a-4f7e-9b1a-0c2d3e4f5a6b";

    fn file(dir: &Path, name: &str, bytes: &[u8], side: Side) -> (PackFile, PathBuf) {
        use sha2::Digest as _;
        let full = dir.join(name);
        std::fs::write(&full, bytes).unwrap();
        let sha1 = {
            use sha1::Digest as _;
            hex::encode(sha1::Sha1::digest(bytes))
        };
        (
            PackFile {
                path: format!("mods/{name}"),
                sha1: Sha1::parse(&sha1).unwrap(),
                sha256: Sha256::parse(&hex::encode(sha2::Sha256::digest(bytes))).unwrap(),
                sha512: "0".repeat(128),
                size: bytes.len() as u64,
                side,
                side_from: SideFrom::Jar,
                project_id: None,
                version_id: None,
                title: None,
                version_number: None,
            },
            full,
        )
    }

    fn built(files: Vec<(PackFile, PathBuf)>, loader: &str) -> Built {
        let (files, sources) = files.into_iter().unzip();
        Built {
            pack: WorldPack {
                generation: 1,
                loader: LoaderChoice {
                    kind: LoaderKind::Fabric,
                    version: loader.into(),
                },
                files,
                made_at: chrono::Utc::now(),
                archive_sha256: None,
                server_manifest: None,
                room: None,
                source: None,
            },
            sources,
        }
    }

    #[test]
    fn the_same_files_have_the_same_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        let a = file(dir.path(), "a.jar", b"a", Side::Both);
        let b = file(dir.path(), "b.jar", b"b", Side::Client);
        let server = file(dir.path(), "s.jar", b"s", Side::Server);
        let one = fingerprint(&built(vec![a.clone(), b.clone()], "0.17.2"), "1.21.1");
        assert_eq!(one.len(), 64);
        // Order does not count, nor what only the host's game runs.
        assert_eq!(
            one,
            fingerprint(
                &built(vec![server, b.clone(), a.clone()], "0.17.2"),
                "1.21.1"
            )
        );
        // Another file, loader build or game version does.
        let c = file(dir.path(), "a.jar", b"changed", Side::Both);
        assert_ne!(
            one,
            fingerprint(&built(vec![c, b.clone()], "0.17.2"), "1.21.1")
        );
        assert_ne!(
            one,
            fingerprint(&built(vec![a.clone(), b.clone()], "0.17.3"), "1.21.1")
        );
        assert_ne!(one, fingerprint(&built(vec![a, b], "0.17.2"), "1.21.4"));
    }

    type Sent = Arc<Mutex<Vec<Option<String>>>>;

    fn publisher(sent: &Sent, answer: Published) -> PublishRoom {
        let sent = Arc::clone(sent);
        Box::new(move |archive, project| {
            assert!(archive.is_file());
            sent.lock().unwrap().push(project);
            Box::pin(async move { Ok(answer) })
        })
    }

    fn published(version: &str) -> Published {
        Published::Published {
            project_id: "00000000-0000-4000-8000-000000000007".into(),
            slug: "world-pack".into(),
            version_id: version.into(),
            code: None,
        }
    }

    #[tokio::test]
    async fn the_room_pack_is_published_once_for_each_set_of_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let game = dir.path().join("game");
        std::fs::create_dir_all(&game).unwrap();
        let first = || built(vec![file(&game, "a.jar", b"a", Side::Both)], "0.17.2");
        let sent: Sent = Arc::default();
        let v1 = "00000000-0000-4000-8000-000000000008";
        let v2 = "00000000-0000-4000-8000-000000000009";

        let pack = room_pack(
            &root,
            WORLD,
            first(),
            "1.21.1",
            publisher(&sent, published(v1)),
        )
        .await
        .unwrap();
        assert_eq!((pack.version.as_str(), pack.mods), (v1, Some(1)));
        assert!(pack.valid());
        assert_eq!(*sent.lock().unwrap(), [None]);
        // Only the record stays: the archive is gone.
        assert_eq!(
            std::fs::read_dir(root.solo_worlds_dir()).unwrap().count(),
            1
        );

        // The same mods again: nothing is sent.
        let again = room_pack(
            &root,
            WORLD,
            first(),
            "1.21.1",
            publisher(&sent, published(v2)),
        )
        .await
        .unwrap();
        assert_eq!(again, pack);
        assert_eq!(sent.lock().unwrap().len(), 1);

        // Other mods: a new version of the same project.
        let other = built(vec![file(&game, "b.jar", b"b", Side::Both)], "0.17.2");
        let newer = room_pack(
            &root,
            WORLD,
            other,
            "1.21.1",
            publisher(&sent, published(v2)),
        )
        .await
        .unwrap();
        assert_eq!(newer.version, v2);
        assert_eq!(
            sent.lock().unwrap().last().unwrap().as_deref(),
            Some("00000000-0000-4000-8000-000000000007")
        );

        // Refused by the catalog: the files are named and nothing is kept.
        let refused = Published::Refused {
            code: "held".into(),
            paths: vec!["mods/c.jar".into()],
        };
        let third = built(vec![file(&game, "c.jar", b"c", Side::Both)], "0.17.2");
        let error = room_pack(&root, WORLD, third, "1.21.1", publisher(&sent, refused))
            .await
            .unwrap_err();
        assert!(error.message.contains("c.jar"), "{}", error.message);
        let kept = read_record(&record_path(&root, WORLD).unwrap()).unwrap();
        assert_eq!(kept.version, v2);
    }

    #[tokio::test]
    async fn a_damaged_record_or_a_strange_world_is_never_trusted() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().join("data")).unwrap();
        let game = dir.path().join("game");
        std::fs::create_dir_all(&game).unwrap();
        let sent: Sent = Arc::default();
        let one = || built(vec![file(&game, "a.jar", b"a", Side::Both)], "0.17.2");

        for world in ["../escape", "", "not-a-uuid"] {
            assert!(
                room_pack(
                    &root,
                    world,
                    one(),
                    "1.21.1",
                    publisher(&sent, published("x"))
                )
                .await
                .is_err()
            );
        }
        assert!(sent.lock().unwrap().is_empty());

        let path = record_path(&root, WORLD).unwrap();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let good = Record {
            fingerprint: fingerprint(&one(), "1.21.1"),
            project: "p".into(),
            version: "00000000-0000-4000-8000-000000000008".into(),
            sha256: "0".repeat(64),
            mods: 1,
        };
        for junk in [
            b"{".to_vec(),
            serde_json::to_vec(&Record {
                version: "../../x".into(),
                ..good.clone()
            })
            .unwrap(),
            serde_json::to_vec(&Record {
                sha256: "zz".into(),
                ..good.clone()
            })
            .unwrap(),
            vec![b' '; 5000],
        ] {
            std::fs::write(&path, junk).unwrap();
            assert_eq!(read_record(&path), None);
        }
        std::fs::write(&path, serde_json::to_vec(&good).unwrap()).unwrap();
        assert_eq!(read_record(&path), Some(good));
    }

    #[test]
    fn a_band_names_thirty_and_says_there_are_more() {
        let few: Vec<String> = (0..3).map(|i| format!("m{i}.jar")).collect();
        assert_eq!(listed(few.clone()), few);
        let many: Vec<String> = (0..40).map(|i| format!("m{i}.jar")).collect();
        let shown = listed(many);
        assert_eq!(shown.len(), 31);
        assert_eq!(shown.last().unwrap(), "…");
    }
}
