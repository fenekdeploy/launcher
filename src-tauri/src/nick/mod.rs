//! The nick in Minecraft: made in the launcher for
//! a sign-in that owns Minecraft but has no Minecraft profile yet, and changed
//! for a saved Microsoft account, in one window.
//!
//! - While the player types, Minecraft is asked whether the nick is free; only
//!   a nick that fits Minecraft's rule is asked about or put in a path ([`api`]).
//! - "Suggest" makes nicks of the signed words ([`words`], kind `nick-words`)
//!   and offers the free ones.
//! - Making the nick saves the sign-in that waited for it (the auth service
//!   checks it again); a change keeps the nick it had ([`history`]).
//! - Only api.minecraftservices.com is asked, with the account's own Minecraft
//!   token. Nothing about the nick goes to our servers or a log: the statistics
//! count only what happened.

pub mod api;
pub mod history;
pub mod words;

#[cfg(test)]
mod tests;

use std::path::PathBuf;

use serde::Serialize;

use crate::install::service::BoxFuture;
use crate::mc_friends::TokenProblem;
use crate::secrets::SecretString;
use api::{Api, Fault, Status};

/// Days Minecraft waits between two changes of a nick.
pub const CHANGE_DAYS: i64 = 30;
/// Free nicks "Suggest" offers, and how many it asks Minecraft about at most.
const SUGGESTED: usize = 3;
const ASKED: usize = 6;

/// What the nick needs from the rest of the launcher.
pub trait Host: Send + Sync {
    /// A Minecraft token: of the sign-in waiting for its nick (`None`), or of a
    /// saved account; `fresh` after a refusal.
    fn token(
        &self,
        profile_id: Option<&str>,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>>;
    /// A sign-in waits for its nick.
    fn waiting(&self) -> bool;
    /// The saved Microsoft accounts: id and nick.
    fn accounts(&self) -> Vec<(String, String)>;
    /// The nick was made: the waiting sign-in is checked again and saved.
    fn created(&self) -> BoxFuture<'_, Result<(), TokenProblem>>;
    /// A saved account's nick changed.
    fn renamed(&self, profile_id: &str, name: &str);
    /// The launcher's data folder, when it has one.
    fn root(&self) -> Option<PathBuf>;
    /// One of the statistics' words ([`crate::stats::usage::NICK`]).
    fn count(&self, word: &'static str);
    fn now(&self) -> i64;
}

/// Why a nick could not be checked, made or changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Problem {
    /// No sign-in waits for a nick, or the account is not saved.
    NoAccount,
    SignIn,
    Network,
    RateLimited,
    Taken,
    NotAllowed,
    TooSoon,
    /// Minecraft did not allow it for this account (a child account).
    Refused,
    Server,
}

impl Problem {
    /// The statistics' word for a failure.
    fn word(self) -> &'static str {
        match self {
            Self::Taken => "taken",
            Self::NotAllowed => "not_allowed",
            Self::TooSoon => "too_soon",
            Self::Refused => "refused",
            Self::RateLimited => "rate_limited",
            Self::NoAccount | Self::SignIn | Self::Network | Self::Server => "failed",
        }
    }
}

fn problem_of(fault: Fault) -> Problem {
    match fault {
        Fault::Unauthorized => Problem::SignIn,
        Fault::Taken => Problem::Taken,
        Fault::NotAllowed => Problem::NotAllowed,
        Fault::TooSoon => Problem::TooSoon,
        Fault::Refused => Problem::Refused,
        Fault::NoProfile => Problem::NoAccount,
        Fault::RateLimited => Problem::RateLimited,
        Fault::Network => Problem::Network,
        Fault::Unavailable | Fault::Junk => Problem::Server,
    }
}

fn token_problem(problem: TokenProblem) -> Problem {
    match problem {
        TokenProblem::SignIn => Problem::SignIn,
        TokenProblem::Network => Problem::Network,
    }
}

/// The nick window's account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    /// None: the sign-in waiting for its nick.
    pub profile_id: Option<String>,
    pub current: Option<String>,
    pub change_allowed: bool,
    /// When it may change again (RFC 3339), while it may not now.
    pub next_change: Option<String>,
    /// Earlier nicks kept on this device, newest first.
    pub earlier: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckStatus {
    Available,
    Taken,
    NotAllowed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub name: String,
    pub status: CheckStatus,
    pub personal: bool,
}

pub struct Nick {
    api: Api,
    host: Box<dyn Host>,
    /// One make or change at a time: a second press sends nothing.
    sending: tokio::sync::Mutex<()>,
}

impl Nick {
    pub fn new(api: Api, host: Box<dyn Host>) -> Self {
        Self {
            api,
            host,
            sending: tokio::sync::Mutex::new(()),
        }
    }

    /// The account asked for: `None` while a sign-in waits for its nick, or a
    /// saved account's id and nick.
    fn account(&self, profile_id: Option<&str>) -> Result<Option<(String, String)>, Problem> {
        match profile_id {
            None if self.host.waiting() => Ok(None),
            None => Err(Problem::NoAccount),
            Some(id) => self
                .host
                .accounts()
                .into_iter()
                .find(|(saved, _)| saved == id)
                .map(Some)
                .ok_or(Problem::NoAccount),
        }
    }

    /// Runs a request with the account's token, once more with a fresh token
    /// after a 401.
    async fn with_token<T, F>(&self, profile_id: Option<&str>, ask: F) -> Result<T, Problem>
    where
        F: for<'a> Fn(&'a Api, SecretString) -> BoxFuture<'a, Result<T, Fault>>,
    {
        let token = self
            .host
            .token(profile_id, false)
            .await
            .map_err(token_problem)?;
        match ask(&self.api, token).await {
            Err(Fault::Unauthorized) => {
                let token = self
                    .host
                    .token(profile_id, true)
                    .await
                    .map_err(token_problem)?;
                ask(&self.api, token).await.map_err(problem_of)
            }
            other => other.map_err(problem_of),
        }
    }

    fn earlier(&self, profile_id: &str) -> Vec<String> {
        self.host
            .root()
            .and_then(|root| history::file(&root, profile_id))
            .map(|file| history::load(&file))
            .unwrap_or_default()
    }

    /// The window's account; an opening counts once.
    pub async fn view(&self, profile_id: Option<&str>) -> Result<View, Problem> {
        let account = self.account(profile_id)?;
        self.host.count("opened");
        self.view_of(account).await
    }

    async fn view_of(&self, account: Option<(String, String)>) -> Result<View, Problem> {
        let Some((id, name)) = account else {
            return Ok(View {
                profile_id: None,
                current: None,
                change_allowed: true,
                next_change: None,
                earlier: Vec::new(),
            });
        };
        let change = self
            .with_token(Some(&id), |api, token| {
                Box::pin(async move { api.change_info(token.expose()).await })
            })
            .await?;
        let next = change
            .changed_at
            .map(|at| at + CHANGE_DAYS * 24 * 60 * 60)
            .filter(|next| !change.allowed && *next > self.host.now())
            .and_then(|next| chrono::DateTime::from_timestamp(next, 0))
            .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
        Ok(View {
            earlier: self.earlier(&id),
            profile_id: Some(id),
            current: Some(name),
            change_allowed: change.allowed,
            next_change: next,
        })
    }

    /// Whether Minecraft has the nick free. A nick off the rule is not asked about.
    pub async fn check(&self, profile_id: Option<&str>, name: &str) -> Result<Check, Problem> {
        self.account(profile_id)?;
        let words = words::current();
        let status = if api::is_nick(name) {
            let asked = name.to_owned();
            self.with_token(profile_id, move |api, token| {
                let asked = asked.clone();
                Box::pin(async move { api.available(token.expose(), &asked).await })
            })
            .await?
        } else {
            Status::NotAllowed
        };
        Ok(Check {
            name: name.to_owned(),
            status: match status {
                Status::Available => CheckStatus::Available,
                Status::Taken => CheckStatus::Taken,
                Status::NotAllowed => CheckStatus::NotAllowed,
            },
            personal: api::is_nick(name) && words.personal(name),
        })
    }

    /// Up to three free nicks made of the words. A refusal before any is found
    /// is the answer; after one, what was found.
    pub async fn suggest(&self, profile_id: Option<&str>) -> Result<Vec<String>, Problem> {
        self.account(profile_id)?;
        let words = words::current();
        let mut free = Vec::new();
        for nick in words.candidates(ASKED) {
            if free.len() == SUGGESTED {
                break;
            }
            let asked = nick.clone();
            let got = self
                .with_token(profile_id, move |api, token| {
                    let asked = asked.clone();
                    Box::pin(async move { api.available(token.expose(), &asked).await })
                })
                .await;
            match got {
                Ok(Status::Available) => free.push(nick),
                Ok(_) => {}
                Err(problem) if free.is_empty() => return Err(problem),
                Err(_) => break,
            }
        }
        Ok(free)
    }

    /// Makes the nick of the sign-in that waits for one, which saves it.
    pub async fn create(&self, name: &str, suggested: bool) -> Result<View, Problem> {
        let Ok(_one) = self.sending.try_lock() else {
            return Err(Problem::Server);
        };
        self.account(None)?;
        if !api::is_nick(name) {
            return Err(Problem::NotAllowed);
        }
        let asked = name.to_owned();
        let made = self
            .with_token(None, move |api, token| {
                let asked = asked.clone();
                Box::pin(async move { api.create(token.expose(), &asked).await })
            })
            .await;
        let profile = match made {
            Ok(profile) => profile,
            Err(problem) => {
                self.host.count(problem.word());
                return Err(problem);
            }
        };
        self.host.count("created");
        if suggested {
            self.host.count("suggested");
        }
        // The profile is there: the sign-in is checked again and saved. When
        // that check fails now, the next check (the window, a sign-in) finds it.
        if let Err(problem) = self.host.created().await {
            return Err(token_problem(problem));
        }
        Ok(View {
            profile_id: Some(profile.id),
            current: Some(profile.name),
            change_allowed: false,
            next_change: None,
            earlier: Vec::new(),
        })
    }

    /// Changes a saved account's nick and keeps the one it had.
    pub async fn change(
        &self,
        profile_id: &str,
        name: &str,
        suggested: bool,
    ) -> Result<View, Problem> {
        let Ok(_one) = self.sending.try_lock() else {
            return Err(Problem::Server);
        };
        let Some((id, was)) = self.account(Some(profile_id))? else {
            return Err(Problem::NoAccount);
        };
        if !api::is_nick(name) {
            return Err(Problem::NotAllowed);
        }
        let asked = name.to_owned();
        let changed = self
            .with_token(Some(&id), move |api, token| {
                let asked = asked.clone();
                Box::pin(async move { api.change(token.expose(), &asked).await })
            })
            .await;
        let profile = match changed {
            Ok(profile) if profile.id == id => profile,
            Ok(_) => return Err(Problem::Server),
            Err(problem) => {
                self.host.count(problem.word());
                return Err(problem);
            }
        };
        self.host.count("changed");
        if suggested {
            self.host.count("suggested");
        }
        if let Some(file) = self.host.root().and_then(|r| history::file(&r, &id)) {
            let _ = history::remember(&file, &was, &profile.name);
        }
        self.host.renamed(&id, &profile.name);
        let now = self.host.now();
        Ok(View {
            earlier: self.earlier(&id),
            profile_id: Some(id),
            current: Some(profile.name),
            change_allowed: false,
            next_change: chrono::DateTime::from_timestamp(now + CHANGE_DAYS * 24 * 60 * 60, 0)
                .map(|t| t.to_rfc3339_opts(chrono::SecondsFormat::Secs, true)),
        })
    }
}
