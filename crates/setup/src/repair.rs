//! Repairing a broken launcher from the uninstaller: which version to put back, where its
//! package is, and whether the package is ours. The package is the launcher's own update
//! (upd.lapi.sh), signed with the update key this program carries too; nothing in it is run,
//! its programs are taken out and put in place (`moved.rs`). The HTTP client comes in
//! through [`Http`], so the rules are tested on any system.

use std::io::Read;
use std::path::Path;

use minisign_verify::{PublicKey, Signature};
use serde_json::Value;

use crate::version::{self, Version};
use crate::webview::{Http, NetError, Url};

/// Where updates come from, in turn: the service itself, then its doors in Europe and
/// Asia, for a network that cannot reach the first.
pub const HOSTS: [&str; 3] = ["upd.lapi.sh", "upd.eu.lapi.sh", "upd.cn.lapi.sh"];
/// The largest manifest read (about 4 KB on 2026-12-28).
const MAX_MANIFEST: u64 = 256 * 1024;
/// The largest package taken, as its check reads it whole.
const MAX_PACKAGE: u64 = 512 * 1024 * 1024;

/// The key updates are signed with, as the launcher's build has it; a build of one's own
/// has none and repairs nothing.
const KEY: Option<&str> = option_env!("LAUNCHER_UPDATE_PUBKEY");

/// The update key, if this build carries one.
pub fn key() -> Option<&'static str> {
    KEY.map(str::trim).filter(|k| !k.is_empty())
}

/// The channel the player gets versions from, as the launcher's settings say.
pub fn channel(settings: Option<&str>) -> &'static str {
    let beta = settings
        .and_then(|t| serde_json::from_str::<Value>(t).ok())
        .is_some_and(|v| v.get("updateChannel").and_then(Value::as_str) == Some("beta"));
    if beta { "beta" } else { "stable" }
}

/// A version's package, as its manifest names it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub version: String,
    /// Its path on every host.
    path: String,
    /// Its file's name.
    pub name: String,
    signature: String,
}

impl Package {
    /// Its addresses, the main one first.
    pub fn sources(&self) -> Vec<String> {
        HOSTS
            .iter()
            .map(|host| format!("https://{host}{}", self.path))
            .collect()
    }

    /// Whether the file at `path` is this version's package for this processor, signed
    /// with `key`. The manifest is not signed, so the signature's own words count: what it
    /// signs, for which system and in which version.
    pub fn is_signed(&self, path: &Path, key: &str) -> bool {
        self.signed_by(path, key, &target()).is_some()
    }

    fn signed_by(&self, path: &Path, key: &str, target: &str) -> Option<()> {
        let key = PublicKey::decode(&text_of(key)?).ok()?;
        let signature = Signature::decode(&text_of(&self.signature)?).ok()?;
        let comment = signature.trusted_comment();
        let field = |name: &str| comment.split('\t').find_map(|f| f.strip_prefix(name));
        let ours = field("kind:").is_none()
            && field("version:").map(|v| v.trim_start_matches('v')) == Some(&self.version)
            && field("target:") == Some(target);
        if !ours {
            return None;
        }
        let mut file = std::fs::File::open(path).ok()?;
        if file.metadata().ok()?.len() > MAX_PACKAGE {
            return None;
        }
        let mut check = key.verify_stream(&signature).ok()?;
        let mut buf = vec![0u8; 256 * 1024];
        loop {
            match file.read(&mut buf).ok()? {
                0 => break,
                n => check.update(&buf[..n]),
            }
        }
        check.finalize().ok()
    }
}

/// The system and processor this program is for, as releases name them: the launcher
/// beside it is for the same.
fn target() -> String {
    format!("windows-{}", std::env::consts::ARCH)
}

/// Base64 text (the padded, one-line form keys and signatures come in) as the text inside.
fn text_of(base64: &str) -> Option<String> {
    let bytes = base64.trim().as_bytes();
    if bytes.is_empty() || bytes.len() > 4096 || !bytes.len().is_multiple_of(4) {
        return None;
    }
    let digits = bytes.len() - bytes.iter().rev().take_while(|b| **b == b'=').count();
    if bytes.len() - digits > 2 {
        return None;
    }
    let mut out = Vec::with_capacity(bytes.len() / 4 * 3);
    let (mut held, mut bits) = (0u32, 0u32);
    for b in &bytes[..digits] {
        let value = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        held = (held << 6) | u32::from(value);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((held >> bits) as u8);
            held &= (1 << bits) - 1;
        }
    }
    // Bits left over must be nothing.
    (held == 0).then_some(())?;
    String::from_utf8(out).ok()
}

/// What a channel offers now.
struct Offer {
    package: Package,
    version: Version,
    /// Given to every player, not to a share of them first.
    to_all: bool,
}

/// A manifest as read: only a package of its own version on our hosts, with a signature.
fn offer(text: &str) -> Option<Offer> {
    let v: Value = serde_json::from_str(text).ok()?;
    let word = |name: &str| v.get(name).and_then(Value::as_str);
    let number = word("version")?.trim_start_matches('v').to_owned();
    let version = version::parse(&number)?;
    if v.get("installable").and_then(Value::as_bool) == Some(false) {
        return None;
    }
    let url = Url::parse(word("url")?).filter(|u| u.port == 443)?;
    if !HOSTS.contains(&url.host.as_str()) {
        return None;
    }
    let name = url.path.strip_prefix(&format!("/releases/{number}/"))?;
    let plain = name.len() <= 120
        && name.ends_with(".exe")
        && !name.starts_with('.')
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'));
    if !plain {
        return None;
    }
    let name = name.to_owned();
    Some(Offer {
        package: Package {
            version: number,
            name,
            path: url.path,
            signature: word("signature")?.to_owned(),
        },
        version,
        to_all: v.get("rollout").and_then(Value::as_u64).unwrap_or(100) >= 100,
    })
}

/// The manifest at `path` from the first host that has it; `None` inside where the
/// service answers that there is none.
fn manifest<H: Http>(http: &mut H, path: &str) -> Result<Option<Offer>, NetError> {
    let mut last = NetError::Offline(0);
    for host in HOSTS {
        match http.get(&format!("https://{host}{path}"), None) {
            Ok((head, body)) if head.status == 200 => {
                let mut text = String::new();
                let read = body.take(MAX_MANIFEST + 1).read_to_string(&mut text);
                if read.is_ok() && text.len() as u64 <= MAX_MANIFEST {
                    return Ok(offer(&text));
                }
            }
            Ok((head, _)) if head.status == 404 => return Ok(None),
            Ok((head, _)) => last = NetError::Refused(head.status),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// The package to repair with: what the player's channel offers, but never a version older
/// than `last`, the one that last ran: its data may be of a newer form. Then, and while the
/// newest one goes to a share of the players only, it is `last` itself; a version taken
/// back is the launcher's to step back from once it opens.
pub fn choose<H: Http>(http: &mut H, channel: &str, last: &str) -> Result<Package, NetError> {
    let target = target();
    let now = manifest(http, &format!("/v1/{channel}/{target}-nsis.json"))?
        .ok_or(NetError::Refused(404))?;
    let Some(ran) = version::parse(last) else {
        return Ok(now.package);
    };
    let fits = now.version >= ran;
    if fits && now.to_all {
        return Ok(now.package);
    }
    let same = manifest(http, &format!("/releases/{last}/{target}-nsis.json"))?
        .filter(|o| o.package.version == last)
        .map(|o| o.package);
    match same {
        Some(package) => Ok(package),
        // Its files are gone from the service: the newest one, if it is no step back.
        None if fits => Ok(now.package),
        None => Err(NetError::Refused(404)),
    }
}

/// How large the package is, from the first host that says.
pub fn size<H: Http>(http: &mut H, package: &Package) -> Option<u64> {
    package.sources().iter().find_map(|source| {
        let (head, _) = http.get(source, None).ok()?;
        (head.status == 200).then_some(head.length).flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webview::Head;
    use std::collections::HashMap;
    use std::io::Cursor;

    /// Answers by address; an address not named here is not found, a host in `down` does
    /// not answer.
    #[derive(Default)]
    struct Fake {
        pages: HashMap<String, String>,
        down: Vec<&'static str>,
        asked: Vec<String>,
    }

    impl Http for Fake {
        type Body = Cursor<Vec<u8>>;
        fn get(
            &mut self,
            url: &str,
            _: Option<(u64, &str)>,
        ) -> Result<(Head, Self::Body), NetError> {
            self.asked.push(url.to_owned());
            let parsed = Url::parse(url).unwrap();
            if self.down.contains(&parsed.host.as_str()) {
                return Err(NetError::Offline(12007));
            }
            let page = self.pages.get(&parsed.path).cloned();
            let head = Head {
                status: if page.is_some() { 200 } else { 404 },
                final_url: url.to_owned(),
                length: page.as_ref().map(|p| p.len() as u64),
                ..Head::default()
            };
            Ok((head, Cursor::new(page.unwrap_or_default().into_bytes())))
        }
    }

    fn json(version: &str, rollout: u64) -> Value {
        serde_json::json!({
            "version": version,
            "url": format!("https://upd.lapi.sh/releases/{version}/Fenek-Launcher_{version}-update.exe"),
            "signature": "c2ln",
            "installable": true,
            "rollout": rollout,
        })
    }

    fn service(channel: &str, now: Value, old: &[&str]) -> Fake {
        let t = target();
        let mut fake = Fake::default();
        fake.pages
            .insert(format!("/v1/{channel}/{t}-nsis.json"), now.to_string());
        for v in old {
            fake.pages.insert(
                format!("/releases/{v}/{t}-nsis.json"),
                json(v, 100).to_string(),
            );
        }
        fake
    }

    fn chosen(fake: &mut Fake, channel: &str, last: &str) -> Option<String> {
        choose(fake, channel, last).ok().map(|p| p.version)
    }

    #[test]
    fn repairs_with_the_newest_version_and_never_steps_back() {
        let all =
            |now: &str, rollout| service("stable", json(now, rollout), &["1.2.8", "1.3.0-beta"]);
        let pick = |now, rollout, last| chosen(&mut all(now, rollout), "stable", last);
        assert_eq!(pick("1.2.9", 100, "1.2.8").as_deref(), Some("1.2.9"));
        assert_eq!(pick("1.2.9", 100, "1.2.9").as_deref(), Some("1.2.9"));
        // A launcher whose settings name no version, or junk.
        assert_eq!(pick("1.2.9", 5, "").as_deref(), Some("1.2.9"));
        assert_eq!(pick("1.2.9", 100, "../../x").as_deref(), Some("1.2.9"));
        // Its data is of a newer version than the channel has.
        assert_eq!(
            pick("1.2.9", 100, "1.3.0-beta").as_deref(),
            Some("1.3.0-beta")
        );
        assert_eq!(pick("1.2.9", 100, "1.4.0"), None);
        // The newest goes to some players first: the version that ran is put back.
        assert_eq!(pick("1.2.9", 20, "1.2.8").as_deref(), Some("1.2.8"));
        assert_eq!(pick("1.2.9", 20, "1.2.7").as_deref(), Some("1.2.9"));
        assert_eq!(pick("1.2.9", 100, "1.2.8").as_deref(), Some("1.2.9"));
        assert!(chosen(&mut all("1.2.9", 100), "beta", "1.2.8").is_none());
    }

    #[test]
    fn asks_the_other_doors_when_the_first_does_not_answer() {
        let mut fake = service("stable", json("1.2.9", 100), &[]);
        fake.down = vec![HOSTS[0], HOSTS[1]];
        let package = choose(&mut fake, "stable", "1.2.8").unwrap();
        assert!(fake.asked[2].starts_with("https://upd.cn.lapi.sh/"));
        assert_eq!(
            package.sources()[2],
            "https://upd.cn.lapi.sh/releases/1.2.9/Fenek-Launcher_1.2.9-update.exe"
        );
        fake.down = HOSTS.to_vec();
        assert!(matches!(
            choose(&mut fake, "stable", "1.2.8"),
            Err(NetError::Offline(12007))
        ));
    }

    #[test]
    fn a_manifest_names_only_our_own_package() {
        assert!(offer(&json("1.2.9", 100).to_string()).is_some());
        let with = |key: &str, value: Value| {
            let mut v = json("1.2.9", 100);
            v[key] = value;
            offer(&v.to_string()).is_some()
        };
        for url in [
            "http://upd.lapi.sh/releases/1.2.9/a.exe",
            "https://evil.com/releases/1.2.9/a.exe",
            "https://upd.lapi.sh.evil.com/releases/1.2.9/a.exe",
            "https://upd.lapi.sh:8443/releases/1.2.9/a.exe",
            "https://upd.lapi.sh/releases/1.2.8/a.exe",
            "https://upd.lapi.sh/releases/1.2.9/../a.exe",
            "https://upd.lapi.sh/releases/1.2.9/..%2fa.exe",
            "https://upd.lapi.sh/releases/1.2.9/a.exe?x=.exe",
            "https://upd.lapi.sh/releases/1.2.9/a.dll",
            "https://upd.lapi.sh/releases/1.2.9/.exe",
        ] {
            assert!(!with("url", url.into()), "{url}");
        }
        assert!(!with("version", "latest".into()));
        assert!(!with("installable", false.into()));
        assert!(!with("signature", Value::Null));
        for junk in ["", "[]", "{", "null"] {
            assert!(offer(junk).is_none());
        }
    }

    #[test]
    fn base64_reads_only_whole_text() {
        assert_eq!(text_of("aGVsbG8=").as_deref(), Some("hello"));
        assert_eq!(text_of(" aGVsbG8h\n").as_deref(), Some("hello!"));
        assert_eq!(text_of("aA==").as_deref(), Some("h"));
        for junk in [
            "",
            "aGVsbG8",
            "aGVs bG8=",
            "a===",
            "====",
            "aB==",
            "aGV=bG8=",
            "/w==",
        ] {
            assert_eq!(text_of(junk), None, "{junk}");
        }
    }

    #[test]
    fn the_channel_is_the_players() {
        assert_eq!(channel(None), "stable");
        assert_eq!(channel(Some(r#"{"updateChannel":"beta"}"#)), "beta");
        assert_eq!(channel(Some(r#"{"updateChannel":"../x"}"#)), "stable");
        assert_eq!(channel(Some("junk")), "stable");
    }

    /// Made once with a throwaway key: its public half, another key, and the signatures of
    /// [`SIGNED`] with the words named beside them.
    const TEST_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDBBODgyNzM0NTAwQzM3QjcKUldTM053eFFOQ2VJQ2dZanV5RktMSUFCSnFxenA2c3JlcEh5NDJIYUZBcENBSDhCS0RGdWxUdmkK";
    const OTHER_KEY: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IG1pbmlzaWduIHB1YmxpYyBrZXk6IDU2RTNENzI4N0JFRjA0MDAKUldRQUJPOTdLTmZqVm1mK2Zncm96ZXJVMWtDTERKYnh1SFJablQ1SkFRenYxVW54VzVzdHF2TW8K";
    const SIGNED: &[u8] = b"MZ the launcher's package";
    /// `version:1.2.9`, `target:windows-x86_64`.
    const GOOD: &str = "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHJzaWduIHNlY3JldCBrZXkKUlVTM053eFFOQ2VJQ2dtWUN2ZFQ0Z1c5dC91eFNTT1M4WHNsYmhXOTZoTjY2MWt0L0FSSDRuc2pwbVExbTdYR1o5WER4VjFFQmlTNnl1NjFEdXlIT3BDalg1OWQ3R2NGZEFzPQp0cnVzdGVkIGNvbW1lbnQ6IHRpbWVzdGFtcDoxCWZpbGU6YS5leGUJdmVyc2lvbjoxLjIuOQl0YXJnZXQ6d2luZG93cy14ODZfNjQKQVNZTElzYmltRU1UaFNuTDJRODJjelpISi9USWxaeDAvYnNHMGh1MGJXZW1XQ1dKK1QyZzFZRjQwZTlpWW1INkxRUHVwQTA4Y0RqQmZLN3Z2ZWZ3QXc9PQo=";
    /// `version:1.2.8`; `target:linux-x86_64`; `kind:revocation`; no target.
    const WRONG: [&str; 4] = [
        "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHJzaWduIHNlY3JldCBrZXkKUlVTM053eFFOQ2VJQ2tQbnFHU015dnFTTW96ZkJrZExTY29hMjZjRCtWMTgxQjBCalJyTUxCV01BMzhsMTBUWTViaHVUQWdtNjFCVUdqbldCSnB5RDJEM0FURnpJdXlKT0FNPQp0cnVzdGVkIGNvbW1lbnQ6IHZlcnNpb246MS4yLjgJdGFyZ2V0OndpbmRvd3MteDg2XzY0CkFBaW92YTM2U3ZBSEVXclJMMDdPbk1GSkU2Um5MUE1JSGpmZ3YzcTB0Vnk0ckJNVWRYVGtIa0xtWWFhMFlLVHJTR3V4TFFWYmlmaHpJVmUrQnViekFnPT0K",
        "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHJzaWduIHNlY3JldCBrZXkKUlVTM053eFFOQ2VJQ200MWJObTdreVBCSHJPL0pNMzZxUC9nR28wQXVjeU1wdWl2QVhYMU9Vb3cwRHgxQXg0SmF3VVV2OHhhZXpTU3pqMlRkaC9YL2hYWENWMlplLzM0S3dBPQp0cnVzdGVkIGNvbW1lbnQ6IHZlcnNpb246MS4yLjkJdGFyZ2V0OmxpbnV4LXg4Nl82NApmVCs4THpuK1BDTFI2dXppcDU5UHppREJNZVF6NUR2Wkk2aENTRHFLTC9Wc1lZTnV2ZGY2eUJFeENhaXhqOFdLSHA5UGhwOS9HZWVrN3BrVC9RREtBQT09Cg==",
        "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHJzaWduIHNlY3JldCBrZXkKUlVTM053eFFOQ2VJQ3F3b3grWlZaWi9uWXVEM2R6ZCtKci82VnhId3I4Vml2RGcrdG4vbDJxb3oxUG9oMkwyNHE3RC9UWnV6T2xxYitISnhNYW55cXhWb1J2d05Jd09iRGdFPQp0cnVzdGVkIGNvbW1lbnQ6IHZlcnNpb246MS4yLjkJdGFyZ2V0OndpbmRvd3MteDg2XzY0CWtpbmQ6cmV2b2NhdGlvbgo1cDZQcWRqWkRjVnYvSXRZaXkyeGh1Rkd0dGxiYW9TTXNTMFZPaDBwM2lDcVZjS1FsNklqWmtJbjh3dy9BeGVNalU2d2lTV09XNHhkT1FJK2owWTBEUT09Cg==",
        "dW50cnVzdGVkIGNvbW1lbnQ6IHNpZ25hdHVyZSBmcm9tIHJzaWduIHNlY3JldCBrZXkKUlVTM053eFFOQ2VJQ3JmMyswSVZLRVRnY3dHSUNIZVhVR000N25NQWwrVWw5UWxYc0FhdEtkc0xLYzZuazlGY1M4L0V0bjZzVnN4ZzZwTlJJVUhuM0trOFpjOVo0RUx6endNPQp0cnVzdGVkIGNvbW1lbnQ6IHZlcnNpb246MS4yLjkKUFUxVUQxOCttdlRpWXM1dnplVUZ4aFEvWjZ6UHRVY0h1c09VdXdoWmRWbzg1a2xtckZvZmpJWGJPbFJPMVdacUpvU2hIblE0V0tmQklKbmdDWE1OQlE9PQo=",
    ];

    #[test]
    fn only_our_package_of_that_version_is_taken() {
        let path = std::env::temp_dir().join(format!("fenek-repair-{}.exe", std::process::id()));
        std::fs::write(&path, SIGNED).unwrap();
        let mut package = offer(&json("1.2.9", 100).to_string()).unwrap().package;
        let mut check = |signature: &str, key: &str, target: &str| {
            package.signature = signature.to_owned();
            package.signed_by(&path, key, target).is_some()
        };
        const HERE: &str = "windows-x86_64";
        assert!(check(GOOD, TEST_KEY, HERE));
        assert!(!check(GOOD, TEST_KEY, "windows-aarch64"));
        assert!(!check(GOOD, OTHER_KEY, HERE));
        assert!(!check(GOOD, "", HERE));
        for wrong in WRONG {
            assert!(!check(wrong, TEST_KEY, HERE));
        }
        assert!(!check("c2ln", TEST_KEY, HERE));
        std::fs::write(&path, b"MZ another file").unwrap();
        package.signature = GOOD.to_owned();
        let changed = package.signed_by(&path, TEST_KEY, HERE);
        assert!(changed.is_none());
        std::fs::remove_file(&path).unwrap();
    }
}
