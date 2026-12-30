//! "Why are you uninstalling?" on the uninstaller's last screen (stage 4b), decided as
//! text and tested on every system.
//!
//! One record of a run goes to stats.lapi.sh when the window closes, only while the
//! launcher's anonymous statistics are on (nothing turns them back on): how it ended
//! and the reason picked, once "Done" is pressed. It carries no ID: a
//! random batch used once, the day, the work the service asks for
//! (`services/stats/src/pow.rs`), whether everything was erased, and the launcher's version.
//! The player's own words and the logs go to the crash service (`report.rs`).

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::health::Trouble;
use crate::remove::Read;

/// The words the services count, in the order the question shows them.
pub const REASONS: [&str; 9] = [
    "crash",
    "slow",
    "sign_in",
    "friends",
    "virus",
    "hard",
    "missing",
    "other_launcher",
    "temporary",
];

/// The name the work is done for (the same on every way in).
pub const HOST: &str = "stats.lapi.sh";
/// Where a record is sent, in turn: the service itself, then its doors in Europe and
/// Asia, for a network that cannot reach the first.
pub const HOSTS: &[&str] = &["stats.lapi.sh", "stats.eu.lapi.sh", "stats.cn.lapi.sh"];
pub const PATH: &str = "/v1/uninstall";
/// Zero bits asked unless the service says more; at most this many are done.
pub const DEFAULT_BITS: u32 = 20;
pub const MAX_BITS: u32 = 24;
/// The launcher's settings are read up to this size.
pub const MAX_SETTINGS: u64 = 1024 * 1024;

/// What the launcher's files say about its statistics: its settings and their backup
/// in its data folder, and the installer's choices it has not read yet, in every
/// place the installer leaves them (`choices::places`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Saved {
    pub settings: Read,
    pub backup: Read,
    pub choices: Vec<Read>,
}

/// The launcher's settings and the backup it keeps of them (`storage::document`).
pub const SETTINGS: &str = "settings.json";
pub const SETTINGS_BACKUP: &str = "settings.json.bak";

impl Saved {
    pub fn read(data: &Path, choices: &[PathBuf]) -> Self {
        Self {
            settings: crate::remove::read_bounded(&data.join(SETTINGS), MAX_SETTINGS),
            backup: crate::remove::read_bounded(&data.join(SETTINGS_BACKUP), MAX_SETTINGS),
            choices: choices
                .iter()
                .map(|dir| {
                    crate::remove::read_bounded(&dir.join(crate::choices::CHOICES_FILE), 64 * 1024)
                })
                .collect(),
        }
    }
}

/// Whether the question may be asked: not when the launcher's statistics are off, in
/// its settings (or, with none, in the backup the launcher falls back to) or in the
/// installer's choices it has not read yet; not when its settings cannot be read as
/// the launcher writes them, or cannot be read at all.
pub fn asks(saved: &Saved) -> bool {
    let off = |text: &str| {
        serde_json::from_str::<serde_json::Value>(text)
            .ok()
            .filter(serde_json::Value::is_object)
            .map(|v| v.get("stats") == Some(&serde_json::Value::Bool(false)))
    };
    // Unreadable settings: nobody knows what the player chose, so nothing is asked.
    let settings_on = match (&saved.settings, &saved.backup) {
        (Read::Text(text), _) => off(text) == Some(false),
        (Read::Unknown, _) => false,
        (Read::Missing, Read::Missing) => true,
        // The launcher reads a lone backup as its settings.
        (Read::Missing, Read::Text(text)) => off(text) != Some(true),
        (Read::Missing, Read::Unknown) => false,
    };
    // A broken choices file is the launcher's to drop; one that says off counts.
    settings_on
        && !saved
            .choices
            .iter()
            .filter_map(Read::text)
            .any(|text| off(text) == Some(true))
}

/// The launcher's version that last ran, from its settings: `1.4.0`, `1.4.0-beta.2`;
/// empty when unknown or of another form.
pub fn version(settings: Option<&str>) -> String {
    let value = settings
        .and_then(|t| serde_json::from_str::<serde_json::Value>(t).ok())
        .and_then(|v| v.get("lastVersion")?.as_str().map(str::to_owned))
        .unwrap_or_default();
    let (core, pre) = value.split_once('-').unwrap_or((&value, ""));
    let numbers = core.split('.').count() == 3
        && core
            .split('.')
            .all(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()));
    let label = (!value.contains('-') || (1..=16).contains(&pre.len()))
        && pre
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.');
    if numbers && label {
        value
    } else {
        String::new()
    }
}

/// The UTC day of a moment, `YYYY-MM-DD` (days from 1970 to a civil date).
pub fn utc_day(secs: u64) -> String {
    let days = i64::try_from(secs / 86_400).unwrap_or(0) + 719_468;
    let era = days.div_euclid(146_097);
    let doe = days.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

/// Today in UTC.
pub fn today() -> String {
    utc_day(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
    )
}

/// A version 4 UUID from 128 bits, as the service reads batches.
pub fn batch_id(bits: u128) -> String {
    let mut b = bits.to_be_bytes();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let hex = hex(&b);
    format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    )
}

/// 128 bits nobody can tell in advance: the batch only has to be new, and says
/// nothing about the computer. Windows' own generator (`BCryptGenRandom`, Windows 7
/// and later), not std's hasher keys, which import `ProcessPrng` of Windows 10.
#[cfg(windows)]
#[allow(unsafe_code)]
pub fn random_bits() -> u128 {
    use windows::Win32::Security::Cryptography::{
        BCRYPT_USE_SYSTEM_PREFERRED_RNG, BCryptGenRandom,
    };
    let mut b = [0u8; 16];
    // SAFETY: the buffer outlives the call; no algorithm handle with this flag.
    let ok = unsafe { BCryptGenRandom(None, &mut b, BCRYPT_USE_SYSTEM_PREFERRED_RNG) }.is_ok();
    if !ok {
        // Never expected; a batch from the clock is still new.
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        return now ^ (u128::from(std::process::id()) << 96);
    }
    u128::from_le_bytes(b)
}

/// The same off Windows, where only the tests run it.
#[cfg(not(windows))]
pub fn random_bits() -> u128 {
    use std::io::Read;
    let mut b = [0u8; 16];
    std::fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut b))
        .expect("/dev/urandom");
    u128::from_le_bytes(b)
}

/// Bytes in lower-case hexadecimal.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// SHA-256 (FIPS 180-4).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*word);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 32];
    for (chunk, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(h) {
        chunk.copy_from_slice(&word.to_be_bytes());
    }
    out
}

fn zeros(digest: &[u8]) -> u32 {
    let mut bits = 0;
    for byte in digest {
        if *byte == 0 {
            bits += 8;
        } else {
            return bits + byte.leading_zeros();
        }
    }
    bits
}

/// A nonce whose SHA-256 of `stats.lapi.sh|<batch>|<day>|<nonce>` starts with
/// `bits` zero bits, as the service checks it.
pub fn solve(batch: &str, day: &str, bits: u32) -> String {
    let prefix = format!("{HOST}|{batch}|{day}|");
    (0u64..)
        .map(|n| n.to_string())
        .find(|nonce| zeros(&sha256(format!("{prefix}{nonce}").as_bytes())) >= bits)
        .unwrap_or_default()
}

/// How the uninstaller's window ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// Closed with the launcher still there.
    Kept,
    Removed,
    /// The removal did not work out.
    Failed,
    Mended,
    /// The launcher opened at what the help named.
    Helped,
    /// The mending did not work out, and nothing after it.
    Stuck,
}

impl Ended {
    /// The word the statistics count.
    pub fn word(self) -> &'static str {
        match self {
            Ended::Kept => "kept",
            Ended::Removed => "removed",
            Ended::Failed => "failed",
            Ended::Mended => "mended",
            Ended::Helped => "helped",
            Ended::Stuck => "stuck",
        }
    }
}

/// One run of the uninstaller, counted once when its window closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct End {
    pub ended: Ended,
    /// What the look at the launcher said: `None` when it did not finish in time,
    /// `Some(None)` when all was well.
    pub found: Option<Option<Trouble>>,
    /// The answer picked, by its place in [`REASONS`], once "Done" is pressed.
    pub reason: Option<usize>,
    /// The games, mods and worlds are gone too.
    pub erased: bool,
    /// The launcher's version that last ran.
    pub version: String,
}

/// The body of a run's record; its reason is "none" without an answer.
pub fn end_body(batch: &str, day: &str, nonce: &str, end: &End) -> String {
    serde_json::json!({
        "schema": 1,
        "batch": batch,
        "day": day,
        "nonce": nonce,
        "reason": end.reason.and_then(|i| REASONS.get(i)).copied().unwrap_or("none"),
        "erased": end.erased,
        "version": end.version,
        "ended": end.ended.word(),
        "found": match end.found {
            None => "unknown",
            Some(None) => "fine",
            Some(Some(trouble)) => trouble.word(),
        },
    })
    .to_string()
}

/// What an answer means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reply {
    Taken,
    /// More work asked: the bits, if we do that many.
    Work(u32),
    Failed,
}

pub fn reply(status: u16, body: &str) -> Reply {
    match status {
        // The service answers 204 alone: a 200 page is a network's own (a hotel's
        // sign-in page), and the record did not arrive.
        204 => Reply::Taken,
        422 => serde_json::from_str::<serde_json::Value>(body)
            .ok()
            .filter(|v| v.get("error").and_then(|e| e.as_str()) == Some("work"))
            .and_then(|v| v.get("bits")?.as_u64())
            .and_then(|b| u32::try_from(b).ok())
            .filter(|b| (1..=MAX_BITS).contains(b))
            .map_or(Reply::Failed, Reply::Work),
        _ => Reply::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_gives_the_standard_digests() {
        assert_eq!(
            hex(&sha256(b"")),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(&sha256(
                b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"
            )),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        let million = vec![b'a'; 1_000_000];
        assert_eq!(
            hex(&sha256(&million)),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn the_work_is_what_the_service_checks() {
        let nonce = solve("b", "2026-10-22", 12);
        let digest = sha256(format!("stats.lapi.sh|b|2026-10-22|{nonce}").as_bytes());
        assert!(zeros(&digest) >= 12);
        assert!(nonce.bytes().all(|b| b.is_ascii_digit()));
        assert_eq!(zeros(&[0, 0, 0x0f, 0xff]), 20);
    }

    #[test]
    fn days_and_batches_have_the_services_forms() {
        assert_eq!(utc_day(0), "1970-01-01");
        assert_eq!(utc_day(951_782_400), "2000-02-29");
        assert_eq!(utc_day(1_793_577_599), "2026-11-01");
        assert_eq!(utc_day(1_793_577_600), "2026-11-02");
        let id = batch_id(u128::MAX);
        assert_eq!(id, "ffffffff-ffff-4fff-bfff-ffffffffffff");
        assert_eq!(batch_id(0), "00000000-0000-4000-8000-000000000000");
        assert_ne!(batch_id(random_bits()), batch_id(random_bits()));
    }

    fn saved(settings: Read, backup: Read, choices: &[Read]) -> Saved {
        Saved {
            settings,
            backup,
            choices: choices.to_vec(),
        }
    }

    fn text(t: &str) -> Read {
        Read::Text(t.to_owned())
    }

    #[test]
    fn the_question_is_asked_only_while_statistics_are_on() {
        use Read::{Missing, Unknown};
        let asks1 = |s: Read, c: Read| asks(&saved(s, Missing, &[c]));
        assert!(asks1(Missing, Missing));
        assert!(asks1(text(r#"{"stats":true}"#), Missing));
        assert!(asks1(text(r#"{"language":"ru"}"#), Missing));
        assert!(asks1(text("{}"), text(r#"{"schemaVersion":1}"#)));
        assert!(!asks1(text(r#"{"stats":false}"#), Missing));
        assert!(!asks1(
            Missing,
            text(r#"{"schemaVersion":1,"stats":false}"#)
        ));
        assert!(!asks1(
            text(r#"{"stats":true}"#),
            text(r#"{"stats":false}"#)
        ));
        // Settings that cannot be read: nobody knows, nothing is asked.
        for junk in ["", "garbage", "[]", "5", r#"{"stats":"#] {
            assert!(!asks1(text(junk), Missing), "{junk:?}");
        }
        // Settings that are there but cannot be read (locked, too large): the same.
        assert!(!asks1(Unknown, Missing));
        // A broken choices file does not stop the question once settings say on.
        assert!(asks1(text(r#"{"stats":true}"#), text("garbage")));
        assert!(asks1(text(r#"{"stats":true}"#), Unknown));
    }

    #[test]
    fn a_lone_backup_and_every_place_of_choices_count() {
        use Read::{Missing, Unknown};
        // The launcher falls back to the backup when settings.json is gone.
        assert!(!asks(&saved(Missing, text(r#"{"stats":false}"#), &[])));
        assert!(asks(&saved(Missing, text(r#"{"stats":true}"#), &[])));
        assert!(!asks(&saved(Missing, Unknown, &[])));
        // With settings there, the backup is not what the launcher reads.
        assert!(asks(&saved(
            text(r#"{"stats":true}"#),
            text(r#"{"stats":false}"#),
            &[]
        )));
        // A portable launcher's choices beside it count as the profile's do.
        assert!(!asks(&saved(
            Missing,
            Missing,
            &[Missing, text(r#"{"schemaVersion":1,"stats":false}"#)]
        )));
    }

    #[test]
    fn files_are_read_as_missing_text_or_unknown() {
        let dir = std::env::temp_dir().join(format!("reason-saved-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("portable")).unwrap();
        let none = Saved::read(&dir, &[dir.join("portable")]);
        assert_eq!(none, saved(Read::Missing, Read::Missing, &[Read::Missing]));
        // Larger than the launcher reads: not "missing".
        std::fs::write(dir.join(SETTINGS), vec![b' '; MAX_SETTINGS as usize + 1]).unwrap();
        // A folder in the choices' place: not "missing" either.
        std::fs::create_dir(dir.join("portable").join(crate::choices::CHOICES_FILE)).unwrap();
        let odd = Saved::read(&dir, &[dir.join("portable")]);
        assert_eq!(odd, saved(Read::Unknown, Read::Missing, &[Read::Unknown]));
        assert!(!asks(&odd));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_version_is_the_launchers_or_nothing() {
        let v = |t: &str| version(Some(t));
        assert_eq!(v(r#"{"lastVersion":"0.1.0"}"#), "0.1.0");
        assert_eq!(v(r#"{"lastVersion":"1.4.0-beta.2"}"#), "1.4.0-beta.2");
        for junk in [
            r#"{"lastVersion":"C:\\Users\\Alex"}"#,
            r#"{"lastVersion":"1.4"}"#,
            r#"{"lastVersion":"1.4.0-"}"#,
            r#"{"lastVersion":"1.4.0-Beta"}"#,
            r#"{"lastVersion":5}"#,
            r#"{}"#,
            "garbage",
        ] {
            assert_eq!(v(junk), "", "{junk}");
        }
        assert_eq!(version(None), "");
    }

    #[test]
    fn the_body_and_the_answers_are_read_strictly() {
        let end = |found| End {
            ended: Ended::Mended,
            found,
            version: "1.2.9".to_owned(),
            reason: None,
            erased: false,
        };
        for (found, word) in [
            (None, "unknown"),
            (Some(None), "fine"),
            (Some(Some(Trouble::Damaged)), "damaged"),
        ] {
            let text = end_body("b", "2026-12-28", "42", &end(found));
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["found"], word);
            assert_eq!(v["ended"], "mended");
            assert_eq!(v["reason"], "none");
            assert_eq!(v["erased"], false);
            assert_eq!(v["version"], "1.2.9");
        }
        let left = End {
            ended: Ended::Removed,
            reason: Some(7),
            erased: true,
            ..end(None)
        };
        let text = end_body("b", "2026-12-28", "42", &left);
        let v: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(v["reason"], "other_launcher");
        assert_eq!(v["erased"], true);
        assert_eq!(v["schema"], 1);
        assert_eq!(reply(204, ""), Reply::Taken);
        assert_eq!(reply(200, "<html>"), Reply::Failed);
        assert!(
            HOSTS
                .iter()
                .all(|h| h.starts_with("stats.") && h.ends_with(".lapi.sh"))
        );
        assert_eq!(reply(422, r#"{"error":"work","bits":22}"#), Reply::Work(22));
        assert_eq!(reply(422, r#"{"error":"work","bits":40}"#), Reply::Failed);
        assert_eq!(reply(422, r#"{"error":"json"}"#), Reply::Failed);
        assert_eq!(reply(429, ""), Reply::Failed);
        assert_eq!(reply(0, ""), Reply::Failed);
    }
}
