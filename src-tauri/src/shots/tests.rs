use std::io::Write as _;

use iroh::SecretKey;

use super::outbox::Outbox;
use super::*;
use crate::tunnel::endpoint::{Reach, bind_for};

/// A PNG of `width` × `height` RGBA pixels with a text chunk, as a camera
/// or an editor would leave.
fn png(width: u32, height: u32) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .add_text_chunk("Comment".into(), "C:\\Users\\me\\secret".into())
        .unwrap();
    let mut writer = encoder.write_header().unwrap();
    let pixels: Vec<u8> = (0..width * height * 4).map(|i| (i % 251) as u8).collect();
    writer.write_image_data(&pixels).unwrap();
    writer.finish().unwrap();
    out
}

fn shot_of(bytes: &[u8], width: u32, height: u32) -> Shot {
    Shot {
        size: bytes.len() as u64,
        sha256: sha256_hex(bytes),
        width,
        height,
        endpoint: "ab".repeat(32),
    }
}

#[test]
fn pictures_are_sent_at_most_2560_a_side() {
    assert_eq!(fit(1920, 1080), (1920, 1080));
    assert_eq!(fit(3840, 2160), (2560, 1440));
    assert_eq!(fit(1080, 5000), (552, 2560));
    assert_eq!(fit(100_000, 1), (2560, 1));
    assert_eq!(fit(0, 0), (1, 1));
}

#[test]
fn a_screenshot_is_rebuilt_to_nothing_but_its_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("big.png");
    std::fs::write(&path, png(3000, 1000)).unwrap();
    let rebuilt = prepare(std::fs::File::open(&path).unwrap()).unwrap();
    assert_eq!((rebuilt.width, rebuilt.height), (2560, 853));
    assert!(
        !rebuilt.png.windows(7).any(|w| w == b"Comment"),
        "no text chunk survives"
    );
    std::fs::write(&path, b"not a picture").unwrap();
    assert_eq!(
        prepare(std::fs::File::open(&path).unwrap()).unwrap_err(),
        ShotProblem::Unreadable
    );
}

#[test]
fn a_received_picture_must_be_exactly_what_its_message_names() {
    let bytes = png(64, 32);
    let shot = shot_of(&bytes, 64, 32);
    let copy = accept(&bytes, &shot).unwrap();
    assert_eq!((copy.width, copy.height), (64, 32));
    assert!(
        !copy.png.windows(7).any(|w| w == b"Comment"),
        "a copy made here"
    );
    // One byte changed, one more or fewer.
    let mut changed = bytes.clone();
    let last = changed.len() - 20;
    changed[last] ^= 1;
    assert_eq!(accept(&changed, &shot).unwrap_err(), ShotProblem::Mismatch);
    assert_eq!(
        accept(&bytes[..bytes.len() - 1], &shot).unwrap_err(),
        ShotProblem::Mismatch
    );
    let mut longer = bytes.clone();
    longer.push(0);
    assert_eq!(accept(&longer, &shot).unwrap_err(), ShotProblem::Mismatch);
    // Other sides than the message says.
    assert_eq!(
        accept(&bytes, &shot_of(&bytes, 32, 64)).unwrap_err(),
        ShotProblem::Unreadable
    );
    // Not a PNG, though its hash and size match: a JPEG, a GIF, HTML.
    for other in [
        b"\xff\xd8\xff\xe0 jpeg".to_vec(),
        b"GIF89a....".to_vec(),
        b"<script>alert(1)</script>".to_vec(),
    ] {
        assert_eq!(
            accept(&other, &shot_of(&other, 1, 1)).unwrap_err(),
            ShotProblem::Unreadable
        );
    }
    // A message out of bounds is refused before anything is read.
    let mut wide = shot.clone();
    wide.width = MAX_SIDE + 1;
    assert_eq!(accept(&bytes, &wide).unwrap_err(), ShotProblem::Mismatch);
}

#[test]
fn a_picture_claiming_huge_sides_is_refused_before_its_pixels() {
    // A header for 60000 × 60000 (14 GB decoded) and a few bytes of data.
    let mut header = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut header, 60_000, 60_000);
        encoder.set_color(png::ColorType::Rgba);
        let writer = encoder.write_header().unwrap();
        drop(writer);
    }
    let shot = shot_of(&header, MAX_SIDE, MAX_SIDE);
    assert_eq!(accept(&header, &shot).unwrap_err(), ShotProblem::Unreadable);
    // Sides that match the message but go past the limit never get there.
    let mut big = shot.clone();
    big.width = 60_000;
    assert!(!big.valid());
}

#[test]
fn the_outbox_keeps_a_shot_until_everyone_has_it_or_a_week_passes() {
    let dir = tempfile::tempdir().unwrap();
    let outbox = Outbox::new(dir.path().join("outbox"));
    assert!(outbox.is_empty());
    let picture = png(8, 8);
    let sha = sha256_hex(&picture);
    outbox.keep(&sha, &picture, 1000).unwrap();
    let key = outbox.key().unwrap();
    assert_eq!(
        outbox.key().unwrap().public(),
        key.public(),
        "one key while shots wait"
    );
    outbox
        .sent(&sha, 7, vec!["bob".into(), "carol".into()])
        .unwrap();
    assert_eq!(outbox.get(&sha).unwrap(), picture);
    // Names that are not hashes find nothing.
    for bad in ["../outbox/key", "key", "", &sha.to_uppercase()] {
        assert!(outbox.get(bad).is_none(), "{bad}");
    }
    outbox.got(7, "bob");
    outbox.got(99, "carol");
    assert!(outbox.get(&sha).is_some(), "Carol has not fetched it");
    outbox.got(7, "carol");
    assert!(outbox.get(&sha).is_none(), "everyone has it");
    outbox.prune(1000);
    assert!(outbox.is_empty());
    assert_ne!(
        outbox.key().unwrap().public(),
        key.public(),
        "the next shot gets a new key"
    );
    // A week on, a shot nobody fetched goes too, and its key with it.
    outbox.keep(&sha, &picture, 1000).unwrap();
    outbox.sent(&sha, 8, vec!["bob".into()]).unwrap();
    outbox.prune(1000 + KEEP_SECONDS - 1);
    assert!(outbox.get(&sha).is_some());
    outbox.prune(1000 + KEEP_SECONDS);
    assert!(outbox.get(&sha).is_none());
    assert!(!dir.path().join("outbox").join("key").exists());
    // Sent to another chat later, it is kept a week from then for both.
    outbox.keep(&sha, &picture, 1000).unwrap();
    outbox.sent(&sha, 9, vec!["bob".into()]).unwrap();
    outbox.keep(&sha, &picture, 5000).unwrap();
    outbox.sent(&sha, 10, vec!["dave".into()]).unwrap();
    outbox.prune(5000 + KEEP_SECONDS - 1);
    assert!(outbox.get(&sha).is_some());
    outbox.got(10, "dave");
    assert!(outbox.get(&sha).is_some(), "bob still waits");
    outbox.got(9, "bob");
    assert!(outbox.is_empty());
    // A message that did not go out takes its shot along.
    outbox.keep(&sha, &picture, 2000).unwrap();
    outbox.unsent(&sha);
    assert!(outbox.is_empty());
    // Junk in the folder is never read as a shot.
    let folder = dir.path().join("outbox");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join(format!("{sha}.json")), b"{not json").unwrap();
    std::fs::write(folder.join("notes.json"), b"{}").unwrap();
    assert!(outbox.is_empty());
    assert!(outbox.keep("../escape", &picture, 1).is_err());
    assert!(
        outbox
            .keep(&sha, &vec![0; MAX_BYTES as usize + 1], 1)
            .is_err()
    );
}

#[test]
fn received_copies_are_kept_a_week() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("5.png");
    std::fs::File::create(&file)
        .unwrap()
        .write_all(b"x")
        .unwrap();
    let now = chrono::Utc::now().timestamp();
    service::prune_received(dir.path(), now);
    assert!(file.exists());
    service::prune_received(dir.path(), now + KEEP_SECONDS + 60);
    assert!(!file.exists());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_friend_fetches_a_shot_only_by_its_hash_and_within_its_size() {
    let sender = bind_for(Reach::Loopback, Some(wire::ALPN), SecretKey::generate())
        .await
        .unwrap();
    let friend = bind_for(Reach::Loopback, None, SecretKey::generate())
        .await
        .unwrap();
    let picture = png(16, 16);
    let hash = hash_of(&sha256_hex(&picture)).unwrap();
    let kept = picture.clone();
    let serving = sender.clone();
    let server = tokio::spawn(async move {
        while let Some(incoming) = serving.accept().await {
            let connection = incoming.await.unwrap();
            let kept = kept.clone();
            tokio::spawn(async move {
                wire::answer(connection, move |asked| {
                    (asked == hash).then(|| kept.clone())
                })
                .await;
            });
        }
    });
    let connection = friend.connect(sender.addr(), wire::ALPN).await.unwrap();
    let got = wire::ask(&connection, hash, picture.len() as u64)
        .await
        .unwrap();
    assert_eq!(got.as_deref(), Some(picture.as_slice()));
    // Another hash: nothing.
    assert_eq!(
        wire::ask(&connection, [7; 32], 1 << 20).await.unwrap(),
        None
    );
    // More than the message says: refused, not read.
    assert!(
        wire::ask(&connection, hash, picture.len() as u64 - 1)
            .await
            .is_err()
    );
    connection.close(0u32.into(), b"done");
    server.abort();
    friend.close().await;
    sender.close().await;
}

#[test]
fn a_report_carries_the_copy_as_it_is_or_scaled_to_fit() {
    // Small: the very bytes, so the service can tell it is what was sent.
    let small = png(64, 32);
    assert_eq!(
        report_copy(small.clone()).as_deref(),
        Some(small.as_slice())
    );
    // Past the limit (noise does not compress): scaled down, still a PNG.
    let noise = noise_png(2560, 1440);
    assert!(noise.len() > REPORT_BYTES);
    let copy = report_copy(noise).unwrap();
    assert!(copy.len() <= REPORT_BYTES);
    let decoder = png::Decoder::new(std::io::Cursor::new(&copy));
    let reader = decoder.read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (1920, 1080));
    // Past the limit with no side over 1920: the next smaller side, not nothing.
    let square = noise_png(1900, 1900);
    assert!(square.len() > REPORT_BYTES);
    let copy = report_copy(square).unwrap();
    assert!(copy.len() <= REPORT_BYTES);
    let decoder = png::Decoder::new(std::io::Cursor::new(&copy));
    let reader = decoder.read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (1280, 1280));
    // Junk is not sent.
    assert!(report_copy(vec![0; REPORT_BYTES + 1]).is_none());
}

/// An RGB PNG of noise, which does not compress.
fn noise_png(width: u32, height: u32) -> Vec<u8> {
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut noise = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut noise, width, height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        let pixels: Vec<u8> = (0..width * height * 3)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 7;
                seed ^= seed << 17;
                (seed >> 24) as u8
            })
            .collect();
        writer.write_image_data(&pixels).unwrap();
        writer.finish().unwrap();
    }
    noise
}

#[test]
fn the_copy_a_friend_makes_is_the_senders_picture_byte_for_byte() {
    // So a report's copy proves what was sent (friends.lapi.sh checks the hash).
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("shot.png");
    std::fs::write(&path, png(300, 200)).unwrap();
    let sent = prepare(std::fs::File::open(&path).unwrap()).unwrap();
    let shot = shot_of(&sent.png, sent.width, sent.height);
    assert_eq!(accept(&sent.png, &shot).unwrap().png, sent.png);
}

#[cfg(unix)]
#[test]
fn a_sweep_beside_a_shot_being_kept_takes_nothing_of_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("outbox");
    let done = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let sweeping = Outbox::new(path.clone());
            while !done.load(std::sync::atomic::Ordering::Relaxed) {
                sweeping.prune(1000);
                // Without a pause the sweep takes the lock back before the other side
                // wakes up, and on a busy machine the test never ends.
                std::thread::sleep(std::time::Duration::from_micros(200));
            }
        });
        let outbox = Outbox::new(path.clone());
        let lost = (0..150u32).find(|i| {
            let bytes = i.to_le_bytes();
            let sha = sha256_hex(&bytes);
            outbox.keep(&sha, &bytes, 1000).is_err() || outbox.get(&sha).is_none()
        });
        done.store(true, std::sync::atomic::Ordering::Relaxed);
        assert_eq!(lost, None);
    });
}

#[test]
fn unknown_keys_never_use_up_the_asks_for_grants() {
    use std::time::{Duration, Instant};
    let mut extra = super::service::ExtraAsks::default();
    let start = Instant::now();
    let taken = (0..200)
        .filter(|i| extra.take(start + Duration::from_secs(*i)))
        .count();
    // With the launcher's own 30 in five minutes: under the service's 60.
    assert_eq!(taken, 20);
    assert!(extra.take(start + Duration::from_secs(301)));
}

#[cfg(unix)]
#[test]
fn the_outbox_key_is_written_for_this_user_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let outbox = Outbox::new(dir.path().join("outbox"));
    let key = outbox.key().unwrap();
    let mut modes = Vec::new();
    for entry in std::fs::read_dir(dir.path().join("outbox")).unwrap() {
        modes.push(entry.unwrap().metadata().unwrap().permissions().mode());
    }
    assert!(!modes.is_empty());
    assert!(modes.iter().all(|m| m & 0o077 == 0), "modes {modes:?}");
    assert_eq!(outbox.key().unwrap().to_bytes(), key.to_bytes());
}
