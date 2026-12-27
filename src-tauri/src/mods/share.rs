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

/// The catalog's grant to a held own file: its own path `/v1/held/<64 hex>`,
/// never another host, and the file's SHA-256.
fn held_grant(value: &Value) -> Option<(String, String)> {
    let hex64 =
        |t: &str| t.len() == 64 && t.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    let path = value["url"].as_str()?;
    let grant = path.strip_prefix("/v1/held/")?;
    let sha256 = value["sha256"].as_str()?;
    (hex64(grant) && hex64(sha256)).then(|| (path.to_owned(), sha256.to_owned()))
}

/// What the catalog's refusal of a held own file means to the player.
fn held_problem(status: u16, value: &Value) -> LauncherError {
    match (status, value["error"].as_str().unwrap_or_default()) {
        (401, _) => super::signed_out(),
        (403, "not_a_friend") => LauncherError::invalid_input(
            "Until the check is done, only the friends of the player who shared this file can install it.",
        ),
        (403, _) | (409, _) => LauncherError::invalid_input(
            "This file is still being checked. Try again in a few minutes.",
        ),
        (429, "held_full") => LauncherError::new(
            ErrorCode::RateLimited,
            "Many players already downloaded this file before it was checked. Wait until the check is done.",
        ),
        (429, _) => LauncherError::new(
            ErrorCode::RateLimited,
            "Too many requests to the catalog in a short time. Try again later.",
        ),
        (404, _) => unknown(),
        (410, _) => gone(),
        _ => server(),
    }
}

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
    /// A player's own file shared by this code, rather than a pack.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<SharedFile>,
}

/// A player's own mod, resource pack or shader behind a code, as the
/// catalog describes it for a friend's card and install.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SharedFile {
    /// `mod`, `resourcepack` or `shader`.
    pub kind: String,
    pub summary: String,
    /// The project's picture, from the catalog's own files.
    pub icon: Option<String>,
    /// The catalog still checks the file: it has no address yet.
    pub checking: bool,
    pub name: String,
    pub size: u64,
    /// SHA-256 and the address of a served file, which match each other.
    #[serde(skip)]
    pub sha256: Option<String>,
    #[serde(skip)]
    pub url: Option<url::Url>,
}

/// The longest summary a card shows.
const MAX_SUMMARY: usize = 300;
/// The largest own file believed (services/mods `player::MAX_FILE`).
const MAX_FILE: u64 = 91 * 1024 * 1024;

impl SharedFile {
    fn from(value: &Value) -> Option<Self> {
        let kind = value["kind"]
            .as_str()
            .filter(|k| matches!(*k, "mod" | "resourcepack" | "shader" | "world"))?;
        let file = &value["file"];
        let name = file["name"].as_str()?;
        let wanted = if kind == "mod" { ".jar" } else { ".zip" };
        if !super::content::plain_name(name) || !name.to_ascii_lowercase().ends_with(wanted) {
            return None;
        }
        let size = file["size"].as_u64().filter(|n| *n > 0 && *n <= MAX_FILE)?;
        let checking = value["checking"].as_bool().unwrap_or(true);
        // A served file's address must be the catalog's own, named by its sum.
        let (sha256, url) = match (file["sha256"].as_str(), file["url"].as_str()) {
            (Some(sha), Some(url)) if !checking => {
                let sha = sha.to_ascii_lowercase();
                if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return None;
                }
                let url = super::our_file(url, &sha)?;
                (Some(sha), Some(url))
            }
            _ => (None, None),
        };
        let icon = value["icon"]
            .as_str()
            .and_then(|i| url::Url::parse(i).ok())
            .filter(|u| crate::net::SourcePolicy::ModsCatalog.allows(u))
            .map(String::from);
        Some(Self {
            kind: kind.to_owned(),
            summary: line(value["summary"].as_str().unwrap_or_default(), MAX_SUMMARY),
            icon,
            checking: url.is_none(),
            name: name.to_owned(),
            size,
            sha256,
            url,
        })
    }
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
    pub(crate) fn from(value: &Value) -> Option<Self> {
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
            file: if value["file"].is_object() {
                Some(SharedFile::from(value)?)
            } else {
                None
            },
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

    /// A co-author points the owner's code at a version they published
    /// only while the code still leads to `base`, else the version
    /// it leads to now.
    pub async fn move_code<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        version: &str,
        code: &str,
        base: &str,
    ) -> LauncherResult<Moved> {
        let code = read_code(code).ok_or_else(unknown)?;
        if !our_id(version) || !our_id(base) {
            return Err(not_found());
        }
        let token = self.token(app).await?;
        let (status, value) = Self::answer(
            self.http
                .post(Self::url("/v1/shares"))
                .bearer_auth(token)
                .json(&json!({ "version": version, "code": code, "base": base })),
            MAX_ANSWER_BYTES,
        )
        .await?;
        match (status, value["error"].as_str().unwrap_or_default()) {
            (200..=299, _) => Share::from(&value)
                .map(|s| Moved::Moved(Box::new(s)))
                .ok_or_else(server),
            (409, "behind") => value["version"]
                .as_str()
                .filter(|v| our_id(v))
                .map(|v| Moved::Behind {
                    version: v.to_owned(),
                })
                .ok_or_else(server),
            _ => Err(super::problem_of(status, &value)),
        }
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

    /// A held own file's bytes (stage 2): the catalog gives a friend a
    /// short-lived address of its own service, and the bytes must have the
    /// SHA-256 it names and the size the code's answer said. Returns the SHA-256.
    pub async fn held_file<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        size: u64,
    ) -> LauncherResult<(String, Vec<u8>)> {
        let code = read_code(code).ok_or_else(unknown)?;
        let token = self.token(app).await?;
        let response = self
            .execute(
                self.http
                    .post(Self::url(&format!("/v1/shares/{code}/held")))
                    .bearer_auth(token),
            )
            .await?;
        let status = response.status().as_u16();
        let bytes = crate::launcher_account::body_within(response, MAX_ANSWER_BYTES)
            .await
            .map_err(|_| server())?;
        let value: Value = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        if status != 200 {
            return Err(held_problem(status, &value));
        }
        let (path, sha256) = held_grant(&value).ok_or_else(server)?;
        let response = self.execute(self.http.get(Self::url(&path))).await?;
        if response.status().as_u16() == 410 {
            return Err(gone());
        }
        if !response.status().is_success() {
            return Err(server());
        }
        let limit = usize::try_from(size).map_err(|_| server())?;
        let bytes = crate::launcher_account::body_within(response, limit)
            .await
            .map_err(|_| server())?;
        use sha2::Digest as _;
        if bytes.len() as u64 != size || hex::encode(sha2::Sha256::digest(&bytes)) != sha256 {
            return Err(server());
        }
        Ok((sha256, bytes.to_vec()))
    }

    /// Where a code leads now, or `None` when it leads nowhere any more (removed
    /// or blocked): a held own file's check at each start (`mods::held`).
    pub async fn shared_now(&self, code: &str) -> LauncherResult<Option<Share>> {
        let code = read_code(code).ok_or_else(unknown)?;
        let (status, value) = Self::answer(
            self.http.get(Self::url(&format!("/v1/shares/{code}"))),
            MAX_ANSWER_BYTES,
        )
        .await?;
        match status {
            200 => Share::from(&value).map(Some).ok_or_else(server),
            404 | 410 => Ok(None),
            _ => Err(server()),
        }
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

/// Versions of a code's history read (services/mods `share_authors::STEPS`).
pub const MAX_STEPS: usize = 10;
/// The longest version number believed (services/mods `RestoreBody`).
const MAX_NUMBER: usize = 64;

/// One version a code led to, newest first in [`History`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Step {
    pub version: String,
    pub number: String,
    /// Who published it: the player themselves, a friend by the nick this
    /// computer has, or no one named (an account no longer a friend).
    pub mine: bool,
    pub nick: Option<String>,
    /// Unix seconds.
    pub at: i64,
    /// The number of the earlier version this one brought back.
    pub restored_from: Option<String>,
    /// The code leads to it now.
    pub current: bool,
}

/// The last versions of a code's pack, for its owner and co-authors.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct History {
    /// The version the code leads to now.
    pub version: String,
    pub steps: Vec<Step>,
    /// The number a version brought back gets: after the newest, and none
    /// of the numbers listed.
    pub next: String,
}

/// What bringing an earlier version back did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "outcome")]
pub enum Restored {
    /// The code leads to the new version, `number`, with the old one's files.
    Done { version: String, number: String },
    /// Someone updated the pack since the player looked: it leads to `version`.
    Behind { version: String },
}

fn number_ok(number: &str) -> bool {
    !number.is_empty() && number.len() <= MAX_NUMBER && !number.chars().any(char::is_control)
}

/// The catalog's history, with each publisher named by this computer: the
/// player's own account, or one of `friends` (id, nick); bounded and checked.
pub(crate) fn read_history(
    value: &Value,
    me: Option<&str>,
    friends: &[(String, String)],
) -> Option<History> {
    let version = value["version"].as_str().filter(|v| our_id(v))?;
    let named: HashMap<&str, &str> = friends
        .iter()
        .map(|(id, nick)| (id.as_str(), nick.as_str()))
        .collect();
    let steps: Vec<Step> = value["steps"]
        .as_array()
        .into_iter()
        .flatten()
        .take(MAX_STEPS)
        .filter_map(|s| {
            let id = s["version"].as_str().filter(|v| our_id(v))?;
            let number = s["number"].as_str().filter(|n| number_ok(n))?;
            let account = s["account"].as_str().unwrap_or_default();
            let mine = me.is_some_and(|me| account_ok(account) && account == me);
            Some(Step {
                version: id.to_owned(),
                number: line(number, MAX_NUMBER),
                mine,
                nick: (!mine)
                    .then(|| named.get(account).map(|n| (*n).to_owned()))
                    .flatten(),
                at: s["at"].as_i64().unwrap_or_default().max(0),
                restored_from: s["restoredFrom"]
                    .as_str()
                    .filter(|n| number_ok(n))
                    .map(|n| line(n, MAX_NUMBER)),
                current: id == version,
            })
        })
        .collect();
    let newest = steps.first().map(|s| s.number.as_str());
    let mut next = super::publish::next_version(newest);
    // Each turn gives a new number, so one past the steps is always free.
    for _ in 0..=steps.len() {
        if !steps.iter().any(|s| s.number == next) {
            break;
        }
        next = super::publish::next_version(Some(&next));
    }
    Some(History {
        version: version.to_owned(),
        steps,
        next,
    })
}

impl Client {
    /// The last versions of a code's pack: the owner's and the
    /// co-authors' view. Accounts never leave the catalog's answer for anything
    /// but a match with `friends` here.
    pub async fn history<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        me: Option<&str>,
        friends: &[(String, String)],
    ) -> LauncherResult<History> {
        let code = read_code(code).ok_or_else(unknown)?;
        let value = self
            .with_token(
                app,
                self.http
                    .get(Self::url(&format!("/v1/shares/{code}/history"))),
            )
            .await?;
        read_history(&value, me, friends).ok_or_else(server)
    }

    /// Brings `version`, one of the code's last ones, back for everyone as a
    /// new version `number`; `base` is the version the player saw as current.
    pub async fn restore<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        version: &str,
        number: &str,
        base: &str,
    ) -> LauncherResult<Restored> {
        let code = read_code(code).ok_or_else(unknown)?;
        if !our_id(version) || !our_id(base) || !number_ok(number) {
            return Err(not_found());
        }
        let token = self.token(app).await?;
        let (status, value) = Self::answer(
            self.http
                .post(Self::url(&format!("/v1/shares/{code}/restore")))
                .bearer_auth(token)
                .json(&json!({ "version": version, "number": number, "base": base })),
            MAX_ANSWER_BYTES,
        )
        .await?;
        match (status, value["error"].as_str().unwrap_or_default()) {
            (200..=299, _) => {
                let version = value["version"]
                    .as_str()
                    .filter(|v| our_id(v))
                    .ok_or_else(server)?;
                Ok(Restored::Done {
                    version: version.to_owned(),
                    number: number.to_owned(),
                })
            }
            (409, "behind") => {
                let version = value["version"]
                    .as_str()
                    .filter(|v| our_id(v))
                    .ok_or_else(server)?;
                Ok(Restored::Behind {
                    version: version.to_owned(),
                })
            }
            _ => Err(super::problem_of(status, &value)),
        }
    }
}

/// Co-authors a code holds at most (services/mods `share_authors::AUTHORS`).
pub const MAX_AUTHORS: usize = 5;

/// One co-author of a code's pack, named by this computer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Author {
    pub id: String,
    /// The nick this computer has for the friend; none when they are no
    /// longer a friend here.
    pub nick: Option<String>,
    pub mine: bool,
}

/// Who changes a code's pack: its owner and up to five co-authors.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Authors {
    /// What the asking account is: `owner` or `author`.
    pub me: &'static str,
    /// The owner, named as a co-author is.
    pub owner: Author,
    pub authors: Vec<Author>,
    pub most: u32,
}

/// What making a friend a co-author did.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum AuthorAdded {
    Added,
    /// They have not installed the pack by its code.
    NotInstalled,
    /// The code has its five co-authors.
    Full,
    /// The catalog no longer sees them as the owner's friend.
    NotFriend,
}

pub(crate) fn read_authors(
    value: &Value,
    me: Option<&str>,
    friends: &[(String, String)],
) -> Option<Authors> {
    let named: HashMap<&str, &str> = friends
        .iter()
        .map(|(id, nick)| (id.as_str(), nick.as_str()))
        .collect();
    let person = |id: &str| -> Option<Author> {
        account_ok(id).then(|| Author {
            id: id.to_owned(),
            nick: named.get(id).map(|n| (*n).to_owned()),
            mine: me == Some(id),
        })
    };
    let role = match value["me"].as_str()? {
        "owner" => "owner",
        "author" => "author",
        _ => return None,
    };
    let owner = person(value["owner"].as_str()?)?;
    let mut seen = std::collections::HashSet::new();
    let authors = value["authors"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|a| a.as_str())
        .filter(|a| *a != owner.id && seen.insert(*a))
        .filter_map(person)
        .take(MAX_AUTHORS)
        .collect();
    Some(Authors {
        me: role,
        owner,
        authors,
        most: value["most"]
            .as_u64()
            .map_or(MAX_AUTHORS as u32, |n| n.min(MAX_AUTHORS as u64) as u32),
    })
}

impl Client {
    /// Who changes a code's pack, for its owner and co-authors.
    pub async fn authors<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        me: Option<&str>,
        friends: &[(String, String)],
    ) -> LauncherResult<Authors> {
        let code = read_code(code).ok_or_else(unknown)?;
        let value = self
            .with_token(
                app,
                self.http
                    .get(Self::url(&format!("/v1/shares/{code}/authors"))),
            )
            .await?;
        read_authors(&value, me, friends).ok_or_else(server)
    }

    /// The owner makes a friend who installed the pack a co-author.
    pub async fn add_author<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        code: &str,
        account: &str,
    ) -> LauncherResult<AuthorAdded> {
        let code = read_code(code).ok_or_else(unknown)?;
        if !account_ok(account) {
            return Err(not_found());
        }
        let token = self.token(app).await?;
        let (status, value) = Self::answer(
            self.http
                .put(Self::url(&format!("/v1/shares/{code}/authors/{account}")))
                .bearer_auth(token),
            MAX_ANSWER_BYTES,
        )
        .await?;
        match (status, value["error"].as_str().unwrap_or_default()) {
            (200..=299, _) => Ok(AuthorAdded::Added),
            (409, "not_installed") => Ok(AuthorAdded::NotInstalled),
            (429, "too_many_authors") => Ok(AuthorAdded::Full),
            (403, "not_a_friend") => Ok(AuthorAdded::NotFriend),
            _ => Err(super::problem_of(status, &value)),
        }
    }

    /// The owner takes a co-author's right to change the pack away.
    pub async fn remove_author<R: Runtime>(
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
                .delete(Self::url(&format!("/v1/shares/{code}/authors/{account}"))),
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

/// What pointing a code at a co-author's version did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Moved {
    Moved(Box<Share>),
    /// Someone updated the pack first: the version the code leads to now.
    Behind {
        version: String,
    },
}

/// A co-author's side of the share screen: who updated the pack
/// since this installation had it, when someone did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorSide {
    pub behind: Option<Step>,
    /// The number the co-author's update gets.
    pub next: String,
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
    /// Who it went to: friends or link.
    #[serde(default = "by_link")]
    pub who: String,
    /// Its version number, for the next one.
    #[serde(default)]
    pub version: String,
    /// A print of the installation's files then (`mine::print`), for
    /// "Changed" in "Mine".
    #[serde(default)]
    pub print: String,
    /// A co-author's installation: the pack is its owner's, and the
    /// code is the one the installation came by.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub author: bool,
    /// For a co-author, the version the code led to when this installation
    /// last had the pack: an update goes on top of it only while the code
    /// still leads there.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub base: String,
}

fn by_link() -> String {
    "link".to_owned()
}

impl Record {
    pub fn new(project: &str, code: &str, digest: &str, who: &str, version: &str) -> Self {
        Self {
            schema_version: crate::storage::document::SCHEMA_VERSION,
            project: project.to_owned(),
            code: read_code(code).unwrap_or_default(),
            digest: digest.to_owned(),
            who: if who == "friends" { "friends" } else { "link" }.to_owned(),
            version: line(version, 48),
            print: String::new(),
            author: false,
            base: String::new(),
        }
    }

    /// A co-author's record of the installation `pack` came to by `code`.
    pub fn author(project: &str, code: &str, version: &str, base: &str) -> Self {
        Self {
            author: true,
            base: if our_id(base) { base } else { "" }.to_owned(),
            ..Self::new(project, code, "", "link", version)
        }
    }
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

/// Forgets a co-author's record: they are no longer one.
pub fn forget_record(root: &DataRoot, id: InstanceId) {
    let _ = std::fs::remove_file(record_path(root, id));
}

pub fn save_record(root: &DataRoot, id: InstanceId, record: &Record) -> LauncherResult<()> {
    crate::storage::document::save(&record_path(root, id), record, None)
        .map_err(|e| LauncherError::from_io(&e, "Saving the installation's code"))
}

/// A pack's title from an installation's name: `Minecraft` when the name has
/// too few letters or digits for one.
pub fn title_of(name: &str) -> String {
    let title: String = line(name, MAX_TITLE);
    if title.chars().filter(|c| c.is_alphanumeric()).count() < 2 {
        "Minecraft".to_owned()
    } else {
        title
    }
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
    fn a_players_file_is_believed_only_as_the_catalog_serves_it() {
        let sha = "ab".repeat(32);
        let mut value = json!({
            "code": "K7QM3XRP",
            "version": "0190a000-0000-7000-8000-000000000001",
            "project": "0190a000-0000-7000-8000-000000000002",
            "title": "Fire Swords", "created": 5,
            "kind": "mod", "summary": "Hot\nswords", "checking": false,
            "icon": format!("https://{}/f/{sha}/icon.png", super::super::FILES_HOST),
            "file": {
                "name": "fire-swords-1.0.jar", "size": 48000, "sha256": sha,
                "url": format!("https://{}/f/{sha}/fire-swords-1.0.jar", super::super::FILES_HOST),
            },
        });
        let file = Share::from(&value).unwrap().file.unwrap();
        assert_eq!(file.kind, "mod");
        assert_eq!(file.summary, "Hot swords");
        assert!(!file.checking);
        assert_eq!(file.sha256.as_deref(), Some(sha.as_str()));
        assert!(file.url.is_some() && file.icon.is_some());

        // Still being checked: no address, whatever the answer says.
        value["checking"] = json!(true);
        let file = Share::from(&value).unwrap().file.unwrap();
        assert!(file.checking && file.url.is_none() && file.sha256.is_none());
        value["checking"] = json!(false);

        // An address elsewhere, or not named by the file's sum, is no file.
        let mut elsewhere = value.clone();
        elsewhere["file"]["url"] = json!(format!("https://evil.example/f/{sha}/x.jar"));
        assert!(Share::from(&elsewhere).is_none());
        let mut other_sum = value.clone();
        other_sum["file"]["sha256"] = json!("cd".repeat(32));
        assert!(Share::from(&other_sum).is_none());
        // A foreign icon is left out, not believed.
        let mut icon = value.clone();
        icon["icon"] = json!("https://evil.example/i.png");
        assert!(Share::from(&icon).unwrap().file.unwrap().icon.is_none());
        // A map is a zip.
        let mut map = value.clone();
        map["kind"] = json!("world");
        map["file"]["name"] = json!("Kira-Island.zip");
        map["file"]["url"] = json!(format!(
            "https://{}/f/{sha}/Kira-Island.zip",
            super::super::FILES_HOST
        ));
        assert_eq!(Share::from(&map).unwrap().file.unwrap().kind, "world");
        map["file"]["name"] = json!("Kira-Island.jar");
        assert!(Share::from(&map).is_none());
        for (key, bad) in [("kind", json!("datapack")), ("kind", json!("modpack"))] {
            let mut v = value.clone();
            v[key] = bad;
            assert!(Share::from(&v).is_none(), "{key}");
        }
        for (key, bad) in [
            ("name", json!("../mods/x.jar")),
            ("name", json!("x.exe")),
            ("name", json!(".jar")),
            ("size", json!(0)),
            ("size", json!(200_000_000u64)),
        ] {
            let mut v = value.clone();
            v["file"][key] = bad;
            assert!(Share::from(&v).is_none(), "{key}");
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
        assert_eq!(title_of("  Survival\u{7}  "), "Survival");
        assert_eq!(title_of("!"), "Minecraft");
        assert_eq!(title_of(&"a".repeat(200)).chars().count(), MAX_TITLE);
    }

    #[test]
    fn a_record_is_kept_and_junk_is_not_believed() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        std::fs::create_dir_all(root.instance_dir(id)).unwrap();
        assert_eq!(record(&root, id), None);
        let project = "0190a000-0000-7000-8000-000000000002";
        let saved = Record::new(project, "k7qm-3xrp", "d", "friends", "1.0.2");
        save_record(&root, id, &saved).unwrap();
        let kept = record(&root, id).unwrap();
        assert_eq!(
            (
                kept.project.as_str(),
                kept.code.as_str(),
                kept.who.as_str(),
                kept.version.as_str()
            ),
            (project, "K7QM3XRP", "friends", "1.0.2")
        );
        // Anything but friends is a link.
        assert_eq!(
            Record::new(project, "K7QM3XRP", "d", "all", "1").who,
            "link"
        );
        save_record(
            &root,
            id,
            &Record::new("../x", "K7QM3XRP", "d", "link", "1"),
        )
        .unwrap();
        assert_eq!(record(&root, id), None);
        // A co-author's record keeps the version it builds on; junk is not one.
        let version = "0190a000-0000-7000-8000-000000000010";
        save_record(
            &root,
            id,
            &Record::author(project, "K7QM3XRP", "1.6", version),
        )
        .unwrap();
        let kept = record(&root, id).unwrap();
        assert!(kept.author);
        assert_eq!(kept.base, version);
        assert_eq!(Record::author(project, "K7QM3XRP", "1.6", "../x").base, "");
        // An owner's record says nothing of either.
        let owner =
            serde_json::to_value(Record::new(project, "K7QM3XRP", "d", "link", "1")).unwrap();
        assert!(owner.get("author").is_none() && owner.get("base").is_none());
        forget_record(&root, id);
        assert_eq!(record(&root, id), None);
    }

    #[test]
    fn a_history_names_only_the_player_and_friends_and_is_bounded() {
        let me = "11111111-1111-1111-1111-111111111111";
        let friend = "22222222-2222-2222-2222-222222222222";
        let stranger = "33333333-3333-3333-3333-333333333333";
        let v = |n: u8| format!("{n:08}-0000-0000-0000-000000000000");
        let mut steps = vec![
            json!({"version": v(3), "number": "1.3", "account": friend, "at": 30, "restoredFrom": "1.1"}),
            json!({"version": v(2), "number": "1.2", "account": me, "at": 20}),
            json!({"version": v(1), "number": "1.1", "account": stranger, "at": -5}),
            json!({"version": "junk", "number": "1.0", "account": me, "at": 1}),
            json!({"version": v(9), "number": "", "account": me, "at": 1}),
            json!({"version": v(8), "number": "1\u{0}", "account": me, "at": 1}),
        ];
        steps.extend(
            (0..20).map(|n| json!({"version": v(50 + n), "number": "2", "account": me, "at": 1})),
        );
        let value = json!({ "version": v(3), "steps": steps });
        let friends = vec![(friend.to_owned(), "Max".to_owned())];
        let history = read_history(&value, Some(me), &friends).unwrap();
        assert_eq!(history.version, v(3));
        assert!(history.steps.len() <= MAX_STEPS);
        let first = &history.steps[0];
        assert!(first.current && !first.mine);
        assert_eq!(first.nick.as_deref(), Some("Max"));
        assert_eq!(first.restored_from.as_deref(), Some("1.1"));
        assert_eq!(history.next, "1.4");
        assert!(history.steps[1].mine && history.steps[1].nick.is_none());
        let third = &history.steps[2];
        assert!(!third.mine && third.nick.is_none() && third.at == 0 && !third.current);
        // A version, number or control character the catalog should not send is dropped.
        assert!(
            history
                .steps
                .iter()
                .all(|s| our_id(&s.version) && number_ok(&s.number))
        );
        // Signed out, no step is the player's.
        let history = read_history(&value, None, &[]).unwrap();
        assert!(history.steps.iter().all(|s| !s.mine && s.nick.is_none()));
        assert!(read_history(&json!({ "version": "x", "steps": [] }), None, &[]).is_none());
    }

    #[test]
    fn co_authors_are_named_only_from_this_computer_and_bounded() {
        let me = "11111111-1111-1111-1111-111111111111";
        let max = "22222222-2222-2222-2222-222222222222";
        let other = "33333333-3333-3333-3333-333333333333";
        let mut authors: Vec<Value> = vec![json!(max), json!(max), json!(me), json!("junk")];
        authors.extend((0..10).map(|n| json!(format!("4444444{n}-4444-4444-4444-444444444444"))));
        let value = json!({ "owner": other, "authors": authors, "me": "author", "most": 99 });
        let friends = vec![(max.to_owned(), "Max".to_owned())];
        let found = read_authors(&value, Some(me), &friends).unwrap();
        assert_eq!(found.me, "author");
        assert!(found.owner.nick.is_none() && !found.owner.mine);
        assert_eq!(found.authors.len(), MAX_AUTHORS);
        assert_eq!(found.authors[0].nick.as_deref(), Some("Max"));
        assert!(found.authors[1].mine);
        assert_eq!(found.most, MAX_AUTHORS as u32);
        assert!(
            read_authors(
                &json!({ "owner": other, "authors": [], "me": "boss" }),
                None,
                &[]
            )
            .is_none()
        );
        assert!(
            read_authors(
                &json!({ "owner": "x", "authors": [], "me": "owner" }),
                None,
                &[]
            )
            .is_none()
        );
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
