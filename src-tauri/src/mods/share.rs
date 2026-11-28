//! Sharing an installation by a short code, and taking it to another
//! computer through the account (the comparison with other launchers,
//! stage 2).
//!
//! The launcher publishes the installation as a room pack (never shown in
//! the catalog) whose index names only files the catalog has, by their
//! hashes; the player's own files (settings, worlds, anything the catalog
//! lacks) never leave the computer. The catalog gives the pack a code like
//! `K7QM-3XRP`: a friend types it, or opens `fenek://share/<code>`, and
//! installs the pack as a new installation the usual way. The account keeps
//! its codes, so on another computer they are listed to install again.
//!
//! An installation keeps its code (`share.json` next to it): shared again,
//! the same code leads to its new state, and unchanged it is not published
//! again.

use std::collections::HashMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{Client, MAX_ANSWER_BYTES, line, not_found, our_id, server};
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::storage::paths::{DataRoot, InstanceId};
use tauri::{AppHandle, Runtime};

/// The symbols of a code (services/mods/src/share.rs).
const ALPHABET: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
const LENGTH: usize = 8;
/// The longest code text read, with dashes and spaces.
const MAX_INPUT: usize = 32;
/// Codes listed for the account.
const MAX_LISTED: usize = 200;
const MAX_TITLE: usize = 80;
const RECORD: &str = "share.json";

/// A code as a player types or pastes it (any case, dashes and spaces
/// anywhere), as the catalog keeps it; `None` for anything else.
pub fn read_code(text: &str) -> Option<String> {
    let text = text.trim();
    if text.len() > MAX_INPUT {
        return None;
    }
    let code: String = text
        .chars()
        .filter(|c| *c != '-' && *c != ' ')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    (code.len() == LENGTH && code.bytes().all(|b| ALPHABET.contains(&b))).then_some(code)
}

/// A code as the player sees it: `K7QM-3XRP`.
pub fn shown(code: &str) -> String {
    let (a, b) = code.split_at(code.len().min(LENGTH / 2));
    format!("{a}-{b}")
}

/// A shared pack: its code, and the version of the pack it leads to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Share {
    /// As the player sees it, `K7QM-3XRP`.
    pub code: String,
    pub version: String,
    pub project: String,
    pub title: String,
    pub created: i64,
    /// When the code was last pointed at a new version.
    pub updated: i64,
    /// What a friend's chat card shows (stage 6), when the catalog
    /// read the pack: its Minecraft version, loader and number of mods.
    pub game: Option<String>,
    pub loader: Option<String>,
    pub mods: Option<u32>,
}

/// The longest game version or loader name believed.
const MAX_GAME: usize = 32;

/// A game version or loader as the catalog writes them: `1.21.1`, `fabric`,
/// `25w14a`; anything else is not shown.
fn game_word(value: &Value) -> Option<String> {
    value
        .as_str()
        .filter(|w| {
            !w.is_empty()
                && w.len() <= MAX_GAME
                && w.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_' | b'+'))
        })
        .map(str::to_owned)
}

/// Codes checked in one request (services/mods `CHECKED_CODES`).
pub const CHECKED: usize = 20;

impl Share {
    fn from(value: &Value) -> Option<Self> {
        let code = read_code(value["code"].as_str()?)?;
        let version = value["version"].as_str().filter(|v| our_id(v))?;
        let project = value["project"].as_str().filter(|p| our_id(p))?;
        Some(Self {
            code: shown(&code),
            version: version.to_owned(),
            project: project.to_owned(),
            title: line(value["title"].as_str().unwrap_or_default(), MAX_TITLE),
            created: value["created"].as_i64().unwrap_or_default().max(0),
            updated: value["updated"]
                .as_i64()
                .or_else(|| value["created"].as_i64())
                .unwrap_or_default()
                .max(0),
            game: game_word(&value["game"]),
            loader: game_word(&value["loader"]),
            mods: value["mods"]
                .as_u64()
                .and_then(|n| u32::try_from(n.min(100_000)).ok()),
        })
    }
}

fn gone() -> LauncherError {
    LauncherError::invalid_input("This code no longer leads to a pack. Ask for a new one.")
}

fn unknown() -> LauncherError {
    LauncherError::invalid_input("There’s no pack with this code. Check the code and try again.")
}

/// What the catalog's "not found" says, to tell it from other refusals.
pub fn not_found_message() -> String {
    not_found().message
}

/// Whether a publish failed because the installation's earlier pack is gone
/// (removed by the catalog's owner, or not the account's): then a new one.
pub fn earlier_gone(error: &LauncherError) -> bool {
    error.message == not_found_message()
        || super::publish::problem(410, "").is_some_and(|gone| gone.message == error.message)
}

impl Client {
    /// A code for a version of the account's pack; with `code`, the
    /// account's code for that pack leads to the version from now on.
    pub async fn share<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        version: &str,
        code: Option<&str>,
    ) -> LauncherResult<Share> {
        if !our_id(version) {
            return Err(not_found());
        }
        let mut body = json!({ "version": version });
        if let Some(code) = code.and_then(read_code) {
            body["code"] = code.into();
        }
        let value = self
            .with_token(app, self.http.post(Self::url("/v1/shares")).json(&body))
            .await?;
        Share::from(&value).ok_or_else(server)
    }

    /// Where a code an installation keeps leads now: `None` when it leads
    /// nowhere (taken back, or its pack removed).
    pub async fn lead(&self, code: &str) -> LauncherResult<Option<Share>> {
        match self.shared(code).await {
            Ok(share) => Ok(Some(share)),
            Err(e) if e.message == unknown().message || e.message == gone().message => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Where codes an installation keeps lead now, in requests of up to
    /// [`CHECKED`] codes: `None` for a code that leads nowhere. Only
    /// the codes are sent; a code the answer does not name is left out.
    pub async fn leads(&self, codes: &[String]) -> LauncherResult<HashMap<String, Option<Share>>> {
        let codes: Vec<String> = {
            let mut seen = std::collections::BTreeSet::new();
            codes
                .iter()
                .filter_map(|c| read_code(c))
                .filter(|c| seen.insert(c.clone()))
                .collect()
        };
        let mut found = HashMap::new();
        for chunk in codes.chunks(CHECKED) {
            let (status, value) = Self::answer(
                self.http
                    .post(Self::url("/v1/shares/check"))
                    .json(&json!({ "codes": chunk })),
                MAX_ANSWER_BYTES,
            )
            .await?;
            match status {
                200 => {}
                429 => {
                    return Err(LauncherError::new(
                        ErrorCode::RateLimited,
                        "You’ve checked too many codes in a short time. Try again in an hour.",
                    ));
                }
                _ => return Err(server()),
            }
            for share in value["shares"].as_array().into_iter().flatten() {
                if let Some(share) = Share::from(share)
                    && let Some(code) = read_code(&share.code)
                    && chunk.contains(&code)
                {
                    found.insert(code, Some(share));
                }
            }
            for gone in value["gone"].as_array().into_iter().flatten() {
                if let Some(code) = gone.as_str().and_then(read_code)
                    && chunk.contains(&code)
                {
                    found.entry(code).or_insert(None);
                }
            }
        }
        Ok(found)
    }

    /// Where a code leads; open to anyone who has it.
    pub async fn shared(&self, code: &str) -> LauncherResult<Share> {
        let code = read_code(code).ok_or_else(unknown)?;
        let (status, value) = Self::answer(
            self.http.get(Self::url(&format!("/v1/shares/{code}"))),
            MAX_ANSWER_BYTES,
        )
        .await?;
        match status {
            200 => Share::from(&value).ok_or_else(server),
            404 => Err(unknown()),
            410 => Err(gone()),
            429 => Err(LauncherError::new(
                ErrorCode::RateLimited,
                "You’ve tried too many codes in a short time. Try again in an hour.",
            )),
            _ => Err(server()),
        }
    }

    /// The account's codes, newest first.
    pub async fn shares<R: Runtime>(&self, app: &AppHandle<R>) -> LauncherResult<Vec<Share>> {
        let value = self
            .with_token(app, self.http.get(Self::url("/v1/shares")))
            .await?;
        Ok(value["shares"]
            .as_array()
            .into_iter()
            .flatten()
            .take(MAX_LISTED)
            .filter_map(Share::from)
            .collect())
    }

    /// Takes a code back: it leads nowhere from then on.
    pub async fn unshare<R: Runtime>(&self, app: &AppHandle<R>, code: &str) -> LauncherResult<()> {
        let code = read_code(code).ok_or_else(unknown)?;
        self.with_token(
            app,
            self.http.delete(Self::url(&format!("/v1/shares/{code}"))),
        )
        .await
        .map(|_| ())
    }
}

/// Who has a code's pack, as its owner sees it ("Installed by"): friends
/// by nick, everyone else only counted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Members {
    pub friends: Vec<MemberFriend>,
    /// Others with the version the code leads to now.
    pub others_current: u64,
    /// Others with an older one.
    pub others_old: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberFriend {
    /// Their account, as the friends service names it.
    pub id: String,
    pub nick: String,
    /// They have the version the code leads to now.
    pub current: bool,
}

/// An account as the account service makes it: a UUID, lower case.
fn account_ok(id: &str) -> bool {
    id.len() == 36 && uuid::Uuid::parse_str(id).is_ok() && id == id.to_ascii_lowercase()
}

/// Friends named when the owner reads a list (services/mods `FRIENDS_ASKED`).
const FRIENDS_ASKED: usize = 300;
/// Others counted at most: a list holds 100 (services/mods `MEMBERS`).
const MAX_MEMBERS: u64 = 100;

impl Client {
    /// Tells the catalog the signed-in account has a code's pack at
    /// `version` ("Installed by"); true when it is on the code's list.
    pub async fn join<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        version: &str,
    ) -> LauncherResult<bool> {
        let code = read_code(code).ok_or_else(unknown)?;
        if !our_id(version) {
            return Err(not_found());
        }
        let value = self
            .with_token(
                app,
                self.http
                    .post(Self::url(&format!("/v1/shares/{code}/member")))
                    .json(&json!({ "version": version })),
            )
            .await?;
        Ok(value["listed"].as_bool() == Some(true))
    }

    /// Takes the signed-in account off a code's list.
    pub async fn leave<R: Runtime>(&self, app: &AppHandle<R>, code: &str) -> LauncherResult<()> {
        let code = read_code(code).ok_or_else(unknown)?;
        self.with_token(
            app,
            self.http
                .delete(Self::url(&format!("/v1/shares/{code}/member"))),
        )
        .await
        .map(|_| ())
    }

    /// Who has the pack of the account's code: of `friends` (id, nick), those
    /// on its list; the rest counted. Nicks never leave the computer.
    pub async fn members<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        friends: &[(String, String)],
    ) -> LauncherResult<Members> {
        let code = read_code(code).ok_or_else(unknown)?;
        let named: HashMap<&str, &str> = friends
            .iter()
            .filter(|(id, _)| account_ok(id))
            .take(FRIENDS_ASKED)
            .map(|(id, nick)| (id.as_str(), nick.as_str()))
            .collect();
        let ids: Vec<&str> = named.keys().copied().collect();
        let value = self
            .with_token(
                app,
                self.http
                    .post(Self::url(&format!("/v1/shares/{code}/members")))
                    .json(&json!({ "friends": ids })),
            )
            .await?;
        Ok(read_members(&value, &named))
    }

    /// The owner takes a friend's account off the code's list.
    pub async fn remove_member<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        account: &str,
    ) -> LauncherResult<()> {
        let code = read_code(code).ok_or_else(unknown)?;
        if !account_ok(account) {
            return Err(not_found());
        }
        self.with_token(
            app,
            self.http
                .delete(Self::url(&format!("/v1/shares/{code}/members/{account}"))),
        )
        .await
        .map(|_| ())
    }
}

/// The catalog's answer about a code's list: only the friends asked about,
/// once each, by the nick this computer has; counts bounded.
fn read_members(value: &Value, named: &HashMap<&str, &str>) -> Members {
    let mut seen = std::collections::HashSet::new();
    let mut members = Members {
        friends: value["friends"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                let id = f["account"].as_str()?;
                // Only the friends asked about, once each.
                let nick = named.get(id)?;
                seen.insert(id.to_owned()).then(|| MemberFriend {
                    id: id.to_owned(),
                    nick: (*nick).to_owned(),
                    current: f["current"].as_bool() == Some(true),
                })
            })
            .take(FRIENDS_ASKED)
            .collect(),
        others_current: value["others"]["current"]
            .as_u64()
            .unwrap_or_default()
            .min(MAX_MEMBERS),
        others_old: value["others"]["old"]
            .as_u64()
            .unwrap_or_default()
            .min(MAX_MEMBERS),
    };
    members.friends.sort_by_key(|f| f.nick.to_lowercase());
    members
}

/// How often an installation says again that it has its code's pack: the
/// catalog forgets it after 90 days without.
pub const LISTED_EVERY_SECS: i64 = 86_400;

/// Tells the catalog in the background that an installation has its code's
/// pack ("Installed by"), when a launcher account is signed in and the
/// player gets its updates; writes down when. Without an account, or when
/// it fails, nothing happens: it is said again later.
pub fn say_listed<R: Runtime>(app: &AppHandle<R>, id: InstanceId) {
    use tauri::Manager;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let state = app.state::<crate::state::AppState>();
        let Ok((root, _)) = super::content::instance_of(&state, id) else {
            return;
        };
        let Some(pack) = super::content::load_lock(&root, id).pack else {
            return;
        };
        let Some(code) = pack.share.as_deref().and_then(read_code) else {
            return;
        };
        if pack.unfollowed {
            return;
        }
        let mods = std::sync::Arc::clone(&app.state::<std::sync::Arc<super::Mods>>());
        if mods
            .client
            .join(&app, &code, &pack.version_id)
            .await
            .is_err()
        {
            return;
        }
        // Only the time is written, to the pack as it is now.
        let Ok(_claim) = mods.content.claim(id) else {
            return;
        };
        let mut lock = super::content::load_lock(&root, id);
        if let Some(now) = lock
            .pack
            .as_mut()
            .filter(|p| p.share.as_deref().and_then(read_code).as_deref() == Some(code.as_str()))
        {
            now.listed = Some(chrono::Utc::now().timestamp());
            let _ = super::content::save_lock(&root, id, &lock);
        }
    });
}

/// Takes the signed-in account off a code's list in the background: the
/// player wants no more of its updates, or removed the installation.
pub fn say_left<R: Runtime>(app: &AppHandle<R>, code: String) {
    use tauri::Manager;
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mods = std::sync::Arc::clone(&app.state::<std::sync::Arc<super::Mods>>());
        let _ = mods.client.leave(&app, &code).await;
    });
}

/// What sharing an installation would carry, for the player to see first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShareCheck {
    /// Files the catalog has: they go, named by their hashes.
    pub linked: u64,
    /// Mods the catalog does not have: to be added first.
    pub missing: Vec<String>,
    /// The player's own files that stay on this computer.
    pub left: u64,
    /// The code this installation was shared by, as the player sees it.
    pub code: Option<String>,
}

/// What an installation remembers of its last share.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub schema_version: u64,
    /// The room pack it was published as.
    pub project: String,
    pub code: String,
    /// What the pack named (`publish::Sorted::digest`).
    pub digest: String,
}

fn record_path(root: &DataRoot, id: InstanceId) -> PathBuf {
    root.instance_dir(id).join(RECORD)
}

/// The installation's last share; `None` when there is none or it is not
/// one of ours.
pub fn record(root: &DataRoot, id: InstanceId) -> Option<Record> {
    use crate::storage::document::{Loaded, load};
    match load::<Record>(&record_path(root, id), None) {
        Ok(Loaded::Valid(r) | Loaded::RecoveredFromBackup { value: r, .. })
            if our_id(&r.project) && read_code(&r.code).is_some() =>
        {
            Some(r)
        }
        _ => None,
    }
}

pub fn save_record(
    root: &DataRoot,
    id: InstanceId,
    project: &str,
    code: &str,
    digest: &str,
) -> LauncherResult<()> {
    let record = Record {
        schema_version: crate::storage::document::SCHEMA_VERSION,
        project: project.to_owned(),
        code: read_code(code).unwrap_or_default(),
        digest: digest.to_owned(),
    };
    crate::storage::document::save(&record_path(root, id), &record, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving the installation's code"))
}

/// The pack's `catalog.json`: the installation's name, and the time as its
/// version number (each share of a changed installation is a new version).
pub fn meta(name: &str, now: i64) -> Value {
    let title: String = line(name, MAX_TITLE);
    let title = if title.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
        "Minecraft".to_owned()
    } else {
        title
    };
    json!({
        "title": title, "summary": "", "body": "",
        "version": now.max(1).to_string(), "changes": "",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_is_read_as_players_type_it() {
        assert_eq!(read_code("k7qm-3xrp").as_deref(), Some("K7QM3XRP"));
        assert_eq!(read_code("  K7QM 3XRP\n").as_deref(), Some("K7QM3XRP"));
        assert_eq!(shown("K7QM3XRP"), "K7QM-3XRP");
        for junk in [
            "",
            "K7QM3XR",
            "K7QM3XRPA",
            "K7QM-3XR0",
            "K7QM-3XRL",
            "K7QM/3XRP",
            "../../etc",
            "К7QM3XRP",
            "K7QM3XRP?x=1",
            &"-".repeat(40),
        ] {
            assert_eq!(read_code(junk), None, "{junk:?}");
        }
    }

    #[test]
    fn only_a_share_of_ours_is_believed() {
        let good = json!({
            "code": "K7QM3XRP",
            "version": "0190a000-0000-7000-8000-000000000001",
            "project": "0190a000-0000-7000-8000-000000000002",
            "title": "My\u{0}pack\nnow", "created": 5,
        });
        let share = Share::from(&good).unwrap();
        assert_eq!(share.code, "K7QM-3XRP");
        assert_eq!(share.title, "Mypack now");
        assert_eq!((share.game, share.loader, share.mods), (None, None, None));
        // A chat card's facts: shown only as the catalog writes them.
        let mut full = good.clone();
        full["game"] = json!("1.21.1");
        full["loader"] = json!("fabric");
        full["mods"] = json!(42);
        let share = Share::from(&full).unwrap();
        assert_eq!(share.game.as_deref(), Some("1.21.1"));
        assert_eq!(share.loader.as_deref(), Some("fabric"));
        assert_eq!(share.mods, Some(42));
        for junk in [
            json!("<img src=x>"),
            json!("1.21 \u{202e}"),
            json!("x".repeat(40)),
            json!(""),
            json!(7),
            json!(null),
        ] {
            full["game"] = junk.clone();
            full["loader"] = junk.clone();
            full["mods"] = json!(-1);
            let share = Share::from(&full).unwrap();
            assert_eq!(
                (share.game, share.loader, share.mods),
                (None, None, None),
                "{junk}"
            );
        }
        for (key, bad) in [
            ("code", json!("K7QM3XR0")),
            ("version", json!("../x")),
            ("project", json!(7)),
        ] {
            let mut value = good.clone();
            value[key] = bad;
            assert_eq!(Share::from(&value), None, "{key}");
        }
    }

    #[test]
    fn a_share_is_named_after_the_installation() {
        let meta = meta("  Survival\u{7}  ", 1_762_500_000);
        assert_eq!(meta["title"], "Survival");
        assert_eq!(meta["version"], "1762500000");
        assert_eq!(super::meta("!", 0)["title"], "Minecraft");
        assert_eq!(super::meta("!", 0)["version"], "1");
        let long = "a".repeat(200);
        assert_eq!(
            super::meta(&long, 1)["title"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            MAX_TITLE
        );
    }

    #[test]
    fn a_record_is_kept_and_junk_is_not_believed() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        std::fs::create_dir_all(root.instance_dir(id)).unwrap();
        assert_eq!(record(&root, id), None);
        let project = "0190a000-0000-7000-8000-000000000002";
        save_record(&root, id, project, "k7qm-3xrp", "d").unwrap();
        let kept = record(&root, id).unwrap();
        assert_eq!(
            (kept.project.as_str(), kept.code.as_str()),
            (project, "K7QM3XRP")
        );
        save_record(&root, id, "../x", "K7QM3XRP", "d").unwrap();
        assert_eq!(record(&root, id), None);
    }

    #[test]
    fn a_codes_list_names_only_the_friends_asked_about() {
        let ana = "0190a000-0000-7000-8000-000000000002";
        let bo = "0190a000-0000-7000-8000-000000000003";
        let stranger = "0190a000-0000-7000-8000-000000000009";
        let named: HashMap<&str, &str> = [(ana, "ana"), (bo, "Bo")].into_iter().collect();
        let answer = json!({
            "friends": [
                { "account": bo, "current": false },
                { "account": ana, "current": true },
                { "account": ana, "current": false },
                { "account": stranger, "current": true },
                { "account": 7 },
                "junk",
            ],
            "others": { "current": 3, "old": 1_000_000 },
        });
        let members = read_members(&answer, &named);
        assert_eq!(
            members.friends,
            vec![
                MemberFriend {
                    id: ana.to_owned(),
                    nick: "ana".to_owned(),
                    current: true,
                },
                MemberFriend {
                    id: bo.to_owned(),
                    nick: "Bo".to_owned(),
                    current: false,
                },
            ]
        );
        assert_eq!((members.others_current, members.others_old), (3, 100));
        assert_eq!(read_members(&json!("junk"), &named), Members::default());
        // Only accounts as the account service makes them are sent.
        assert!(account_ok(ana));
        for junk in ["", "x", &ana.to_uppercase(), &format!("{ana}0"), "../../v1"] {
            assert!(!account_ok(junk), "{junk}");
        }
    }
}
