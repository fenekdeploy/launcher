//! Minecraft's own friends in the Friends panel.
//!
//! Since Minecraft 26.2 a Microsoft account has a friends list in the game:
//! friends, requests both ways, and each friend's status. The launcher shows
//! the same list on the "Minecraft" tab with the account's Minecraft token,
//! talking only to api.minecraftservices.com ([`api`]); nothing from it goes
//! to our servers, logs, crash reports or statistics.
//!
//! - It always says the player is offline ([`wire::presence_body`]), as the
//!   game does with "Share presence: None", and still gets the friends'
//!   statuses back. Friends never see the launcher as "Online".
//! - It asks no more often than the game ([`pace`]): once a minute while the
//!   tab is open, every five minutes while it is closed (and only once the
//!   tab was opened on this computer), with `ETag`s, and backs off on failures.
//! - A new request and a friend opening a world become a system notification
//!   ([`Note`]); the first list of an account never does.
//! - While a game starts or runs it asks nothing: the game does it itself.
//! - The "minecraftFriends" switch on our server ([`crate::switches`]) turns
//!   it all off for everyone.

pub mod api;
pub mod pace;
pub mod wire;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;
use tokio::sync::Notify;

use crate::install::service::BoxFuture;
use crate::secrets::SecretString;
use crate::sync::lock;
use api::{Answer, Api, Fault};
use pace::Pace;
use wire::{Action, Lists, Person, Prefs, Presence, Refusal, Status};

/// The view changed: a [`View`].
pub const STATE_EVENT: &str = "mc-friends://state";
/// How often a running game is looked at again, in seconds.
const PLAYING_CHECK: i64 = 30;
/// The longest the loop sleeps without looking, in seconds.
const MAX_SLEEP: i64 = 5 * 60;

/// Why no token came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenProblem {
    /// The account must sign in again.
    SignIn,
    Network,
}

impl TokenProblem {
    /// Why the sign-in service gave no token, from its error's code.
    pub fn of(code: crate::error::ErrorCode) -> Self {
        match code {
            crate::error::ErrorCode::NetworkError | crate::error::ErrorCode::AuthCancelled => {
                Self::Network
            }
            _ => Self::SignIn,
        }
    }
}

/// What the friends need from the rest of the launcher.
pub trait Host: Send + Sync {
    /// The Minecraft token of a saved account; `fresh` after a refusal.
    fn token(
        &self,
        profile_id: &str,
        fresh: bool,
    ) -> BoxFuture<'_, Result<SecretString, TokenProblem>>;
    /// The saved Microsoft accounts, in their order.
    fn accounts(&self) -> Vec<Person>;
    /// The account the launcher plays with, when one is chosen.
    fn selected(&self) -> Option<String>;
    /// True while a game starts or runs.
    fn playing(&self) -> bool;
    /// True while the switch on our server turns this off.
    fn switched_off(&self) -> bool;
    /// Asks our server for its switches when the answer is old.
    fn refresh_switches(&self) -> BoxFuture<'_, ()>;
    /// The time in seconds.
    fn now(&self) -> i64;
    fn emit(&self, view: &View);
    /// True when the tab was opened on this computer before, in any run.
    fn was_used(&self) -> bool {
        false
    }
    /// Keeps that the tab was opened, for the next runs.
    fn remember_used(&self) {}
    /// Tells the player about something new, when they want to be told.
    fn notify(&self, _note: &Note) {}
}

/// Something new in the list that is worth a system notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Note {
    /// A player asks to be friends.
    Request(String),
    /// A friend opened a world others can join.
    OpenedWorld(String),
}

/// What the tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Shown {
    /// Turned off on our server.
    Off,
    /// No Microsoft account is saved.
    NoAccount,
    /// The friend list is off in the game's settings: nothing is asked.
    ListOff,
    /// A game runs: the last list stays, statuses are in the game.
    Playing,
    Loading,
    Ready,
}

/// Why the list could not be brought up to date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Problem {
    /// The account must sign in again.
    SignIn,
    /// The service does not let this account have friends (403).
    NotAllowed,
    /// The service or the internet could not be reached, or it asked to wait.
    Unreachable,
}

/// One friend with their status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    pub id: String,
    pub name: String,
    pub status: Status,
    pub since: Option<i64>,
}

/// The `mc-friends://state` event and the answer of the commands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct View {
    pub shown: Shown,
    pub problem: Option<Problem>,
    /// The account the list is of.
    pub account: Option<Person>,
    pub accounts: Vec<Person>,
    pub friends: Vec<Friend>,
    pub incoming: Vec<Person>,
    pub outgoing: Vec<Person>,
    pub prefs: Option<Prefs>,
    /// When the list was last brought up to date, in seconds.
    pub updated: Option<i64>,
}

/// Why an action was not done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ActProblem {
    Off,
    Playing,
    NoAccount,
    /// The name is not a Minecraft name, or the id not one of the lists.
    BadTarget,
    UnknownPlayer,
    CannotAddSelf,
    /// The service said no for another reason.
    Refused,
    SignIn,
    NotAllowed,
    Unreachable,
}

/// What a player asks for on the tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ask {
    /// "Add by Minecraft name".
    Request(String),
    Accept(String),
    Decline(String),
    /// Take back an outgoing request.
    Cancel(String),
    Remove(String),
}

/// One account's lists and how often they are asked.
#[derive(Default)]
struct Book {
    lists: Option<Lists>,
    lists_etag: Option<String>,
    lists_pace: Pace,
    presence: HashMap<String, Presence>,
    presence_etag: Option<String>,
    presence_pace: Pace,
    /// Statuses came at least once: changes after that are news.
    presence_known: bool,
    prefs: Option<Prefs>,
    prefs_pace: Pace,
    /// The tab opened: the game's switches are asked again (at most every
    /// five intervals), as the player may have changed them in the game.
    prefs_check: bool,
    /// Set by a refusal that waits for the tab to open again.
    stopped: Option<Problem>,
    /// The last failure, shown until an answer comes.
    problem: Option<Problem>,
    updated: Option<i64>,
}

#[derive(Default)]
struct Inner {
    open: bool,
    /// The tab was opened on this computer: the list is kept up to date
    /// while it is closed too.
    used: bool,
    chosen: Option<String>,
    books: HashMap<String, Book>,
    last: Option<View>,
}

pub struct McFriends {
    api: Api,
    host: Arc<dyn Host>,
    inner: Mutex<Inner>,
    /// One request to the service at a time.
    turn: tokio::sync::Mutex<()>,
    wake: Notify,
}

fn problem_of(fault: Fault) -> Problem {
    match fault {
        Fault::Unauthorized => Problem::SignIn,
        Fault::Forbidden => Problem::NotAllowed,
        _ => Problem::Unreachable,
    }
}

impl McFriends {
    pub fn new(api: Api, host: Arc<dyn Host>) -> Self {
        let inner = Inner {
            used: host.was_used(),
            ..Inner::default()
        };
        Self {
            api,
            host,
            inner: Mutex::new(inner),
            turn: tokio::sync::Mutex::new(()),
            wake: Notify::new(),
        }
    }

    /// The account whose list is shown: the chosen one while it is saved,
    /// else the one the launcher plays with, else the first.
    fn account(&self, inner: &Inner) -> Option<Person> {
        let accounts = self.host.accounts();
        let pick = |id: &Option<String>| {
            id.as_ref()
                .and_then(|id| accounts.iter().find(|a| &a.id == id).cloned())
        };
        pick(&inner.chosen)
            .or_else(|| pick(&self.host.selected()))
            .or_else(|| accounts.first().cloned())
    }

    /// The tab opened or closed. Opening it clears a refusal so it is tried
    /// again.
    pub fn set_open(&self, open: bool) {
        let mut inner = lock(&self.inner);
        inner.open = open;
        if open {
            if !inner.used {
                self.host.remember_used();
            }
            inner.used = true;
            for book in inner.books.values_mut() {
                book.stopped = None;
                book.prefs_check = true;
            }
        }
        drop(inner);
        self.wake.notify_one();
    }

    /// Shows another saved account's list; `false` when it is not saved.
    pub fn choose(&self, profile_id: &str) -> bool {
        if !self.host.accounts().iter().any(|a| a.id == profile_id) {
            return false;
        }
        lock(&self.inner).chosen = Some(profile_id.to_owned());
        self.wake.notify_one();
        true
    }

    /// Looks again at once: the game ended, a switch or an account changed.
    pub fn wake(&self) {
        self.wake.notify_one();
    }

    pub fn view(&self) -> View {
        let inner = lock(&self.inner);
        self.view_of(&inner)
    }

    fn view_of(&self, inner: &Inner) -> View {
        let account = self.account(inner);
        let book = account.as_ref().and_then(|a| inner.books.get(&a.id));
        let shown = if self.host.switched_off() {
            Shown::Off
        } else if account.is_none() {
            Shown::NoAccount
        } else if self.host.playing() {
            Shown::Playing
        } else if book.and_then(|b| b.prefs).is_some_and(|p| !p.friends) {
            Shown::ListOff
        } else if book.and_then(|b| b.lists.as_ref()).is_some() {
            Shown::Ready
        } else {
            Shown::Loading
        };
        let off = shown == Shown::Off || shown == Shown::NoAccount;
        let lists = book
            .filter(|_| !off)
            .and_then(|b| b.lists.clone())
            .unwrap_or_default();
        let playing = shown == Shown::Playing;
        let friends = lists
            .friends
            .iter()
            .map(|p| {
                let presence = book.and_then(|b| b.presence.get(&p.id));
                Friend {
                    id: p.id.clone(),
                    name: p.name.clone(),
                    // While the game runs the launcher does not ask, so it
                    // does not claim to know.
                    status: presence
                        .filter(|_| !playing)
                        .map_or(Status::Offline, |s| s.status),
                    since: presence.and_then(|s| s.since),
                }
            })
            .collect();
        View {
            shown,
            problem: book.filter(|_| !off).and_then(|b| b.stopped.or(b.problem)),
            account,
            accounts: self.host.accounts(),
            friends,
            incoming: lists.incoming,
            outgoing: lists.outgoing,
            prefs: book.filter(|_| !off).and_then(|b| b.prefs),
            updated: book.filter(|_| !off).and_then(|b| b.updated),
        }
    }

    fn publish(&self) {
        let mut inner = lock(&self.inner);
        let view = self.view_of(&inner);
        if inner.last.as_ref() != Some(&view) {
            inner.last = Some(view.clone());
            drop(inner);
            self.host.emit(&view);
        }
    }

    /// A token, refreshed once after the service refused the cached one.
    async fn token(&self, id: &str, fresh: bool) -> Result<SecretString, Problem> {
        self.host.token(id, fresh).await.map_err(|p| match p {
            TokenProblem::SignIn => Problem::SignIn,
            TokenProblem::Network => Problem::Unreachable,
        })
    }

    /// Runs `call` with the account's token; on a 401 once more with a fresh
    /// token.
    async fn with_token<'s, T, F>(&'s self, id: &str, call: F) -> Result<T, Result<Fault, Problem>>
    where
        F: Fn(&'s Api, SecretString) -> BoxFuture<'s, Result<T, Fault>>,
    {
        let token = self.token(id, false).await.map_err(Err)?;
        match call(&self.api, token).await {
            Err(Fault::Unauthorized) => {
                let token = self.token(id, true).await.map_err(Err)?;
                call(&self.api, token).await.map_err(Ok)
            }
            other => other.map_err(Ok),
        }
    }

    /// One look: asks what is due and says when to look next, in seconds.
    pub async fn tick(&self) -> i64 {
        let next = self.tick_inner().await;
        self.publish();
        next
    }

    async fn tick_inner(&self) -> i64 {
        let now = self.host.now();
        let (open, used) = {
            let inner = lock(&self.inner);
            (inner.open, inner.used)
        };
        if used && !self.host.switched_off() {
            self.host.refresh_switches().await;
        }
        if self.host.switched_off() || !used {
            return now + MAX_SLEEP;
        }
        if self.host.playing() {
            return now + PLAYING_CHECK;
        }
        let Some(account) = self.account(&lock(&self.inner)) else {
            return now + MAX_SLEEP;
        };
        let _turn = self.turn.lock().await;
        let id = account.id;
        let due = |f: &dyn Fn(&Book) -> bool| {
            let inner = lock(&self.inner);
            inner
                .books
                .get(&id)
                .is_none_or(|b| b.stopped.is_none() && f(b))
        };

        // The game's switches first: with its friend list off nothing else is asked.
        if due(&|b| (b.prefs.is_none() || b.prefs_check) && b.prefs_pace.due(now, true)) {
            let got = self
                .with_token(&id, |api, token| {
                    Box::pin(async move { api.prefs(token.expose()).await })
                })
                .await;
            self.note(&id, now, |b| match got {
                Ok(prefs) => {
                    b.prefs = Some(prefs);
                    b.prefs_check = false;
                    // Asked again only when the tab opens, at most every 5 intervals.
                    b.prefs_pace
                        .done(now, Some(pace::INTERVAL * pace::CLOSED_TIMES));
                    Ok(())
                }
                Err(e) => Err((e, &mut b.prefs_pace)),
            });
        }
        if due(&|b| b.prefs.is_some_and(|p| !p.friends)) {
            return now + MAX_SLEEP.min(pace::INTERVAL as i64 * pace::CLOSED_TIMES as i64);
        }

        let mut notes = Vec::new();
        if due(&|b| b.lists_pace.due(now, open)) {
            let etag = lock(&self.inner)
                .books
                .get(&id)
                .and_then(|b| b.lists_etag.clone());
            let got = self
                .with_token(&id, |api, token| {
                    let etag = etag.clone();
                    Box::pin(async move { api.friends(token.expose(), etag.as_deref()).await })
                })
                .await;
            self.note(&id, now, |b| match got {
                Ok(Answer::Fresh {
                    value,
                    etag,
                    retry_after,
                }) => {
                    if let Some(old) = &b.lists {
                        notes.extend(
                            value
                                .incoming
                                .iter()
                                .filter(|p| !old.incoming.iter().any(|o| o.id == p.id))
                                .map(|p| Note::Request(p.name.clone())),
                        );
                    }
                    b.lists = Some(value);
                    b.lists_etag = etag;
                    b.lists_pace.done(now, retry_after);
                    Ok(())
                }
                Ok(Answer::Same { retry_after }) if b.lists.is_some() => {
                    b.lists_pace.done(now, retry_after);
                    Ok(())
                }
                // A 304 to a list the launcher no longer has: asked again without the tag.
                Ok(Answer::Same { .. }) => {
                    b.lists_etag = None;
                    Err((Ok(Fault::Junk), &mut b.lists_pace))
                }
                Err(e) => Err((e, &mut b.lists_pace)),
            });
        }

        let has_friends = lock(&self.inner)
            .books
            .get(&id)
            .and_then(|b| b.lists.as_ref())
            .is_some_and(|l| !l.friends.is_empty());
        if has_friends && due(&|b| b.presence_pace.due(now, open)) {
            let etag = lock(&self.inner)
                .books
                .get(&id)
                .and_then(|b| b.presence_etag.clone());
            let got = self
                .with_token(&id, |api, token| {
                    let etag = etag.clone();
                    Box::pin(
                        async move { api.presence(token.expose(), etag.as_deref(), now).await },
                    )
                })
                .await;
            self.note(&id, now, |b| match got {
                Ok(Answer::Fresh {
                    value,
                    etag,
                    retry_after,
                }) => {
                    let presence: HashMap<String, Presence> =
                        value.into_iter().map(|p| (p.id.clone(), p)).collect();
                    if b.presence_known {
                        let opened = |id: &str, map: &HashMap<String, Presence>| {
                            map.get(id)
                                .is_some_and(|p| p.status == Status::PlayingHostedServer)
                        };
                        if let Some(lists) = &b.lists {
                            notes.extend(
                                lists
                                    .friends
                                    .iter()
                                    .filter(|f| {
                                        opened(&f.id, &presence) && !opened(&f.id, &b.presence)
                                    })
                                    .map(|f| Note::OpenedWorld(f.name.clone())),
                            );
                        }
                    }
                    b.presence = presence;
                    b.presence_known = true;
                    b.presence_etag = etag;
                    b.presence_pace.done(now, retry_after);
                    Ok(())
                }
                Ok(Answer::Same { retry_after }) => {
                    b.presence_pace.done(now, retry_after);
                    Ok(())
                }
                Err(e) => Err((e, &mut b.presence_pace)),
            });
        }

        for note in &notes {
            self.host.notify(note);
        }
        let inner = lock(&self.inner);
        let Some(book) = inner.books.get(&id) else {
            return now + MAX_SLEEP;
        };
        if book.stopped.is_some() {
            return now + MAX_SLEEP;
        }
        let mut next = book.lists_pace.next(open);
        if has_friends {
            next = next.min(book.presence_pace.next(open));
        }
        next.clamp(now + 1, now + MAX_SLEEP)
    }

    /// Applies an answer to the account's book: an `Err` marks the failure
    /// on the pace it names.
    fn note<F>(&self, id: &str, now: i64, apply: F)
    where
        F: FnOnce(&mut Book) -> Result<(), (Result<Fault, Problem>, &mut Pace)>,
    {
        let mut inner = lock(&self.inner);
        let book = inner.books.entry(id.to_owned()).or_default();
        let problem = match apply(book) {
            Ok(()) => None,
            Err((error, pace)) => {
                let retry = match error {
                    Ok(Fault::RateLimited(seconds)) => seconds,
                    _ => None,
                };
                pace.failed(now, retry);
                Some(match error {
                    Ok(fault) => problem_of(fault),
                    Err(problem) => problem,
                })
            }
        };
        book.problem = problem;
        match problem {
            None => book.updated = Some(now),
            // Asked again only after the tab opens again.
            Some(p @ (Problem::SignIn | Problem::NotAllowed)) => book.stopped = Some(p),
            Some(Problem::Unreachable) => {}
        }
    }

    fn ready_for_action(&self) -> Result<String, ActProblem> {
        if self.host.switched_off() {
            return Err(ActProblem::Off);
        }
        if self.host.playing() {
            return Err(ActProblem::Playing);
        }
        self.account(&lock(&self.inner))
            .map(|a| a.id)
            .ok_or(ActProblem::NoAccount)
    }

    fn act_problem(error: Result<Fault, Problem>) -> ActProblem {
        match error {
            Ok(Fault::Refused(Refusal::UnknownProfile)) => ActProblem::UnknownPlayer,
            Ok(Fault::Refused(Refusal::CannotAddSelf)) => ActProblem::CannotAddSelf,
            Ok(Fault::Refused(Refusal::Other)) => ActProblem::Refused,
            Ok(Fault::Unauthorized) | Err(Problem::SignIn) => ActProblem::SignIn,
            Ok(Fault::Forbidden) | Err(Problem::NotAllowed) => ActProblem::NotAllowed,
            _ => ActProblem::Unreachable,
        }
    }

    /// Does what the player asked on the tab and answers the view after it.
    /// A name is checked before any request; an id must be in the lists the
    /// launcher has (an incoming request to accept, a friend to remove...).
    pub async fn act(&self, ask: Ask) -> Result<View, ActProblem> {
        let id = self.ready_for_action()?;
        let action = {
            let inner = lock(&self.inner);
            let lists = inner.books.get(&id).and_then(|b| b.lists.as_ref());
            let has = |list: fn(&Lists) -> &Vec<Person>, target: &str| {
                wire::profile_id(target)
                    .filter(|t| lists.is_some_and(|l| list(l).iter().any(|p| &p.id == t)))
            };
            match &ask {
                Ask::Request(name) if wire::name_ok(name) => Some(Action::Ask(name.clone())),
                Ask::Request(_) => None,
                Ask::Accept(t) => has(|l| &l.incoming, t).map(Action::Add),
                Ask::Decline(t) => has(|l| &l.incoming, t).map(Action::Remove),
                Ask::Cancel(t) => has(|l| &l.outgoing, t).map(Action::Remove),
                Ask::Remove(t) => has(|l| &l.friends, t).map(Action::Remove),
            }
        }
        .ok_or(ActProblem::BadTarget)?;
        let _turn = self.turn.lock().await;
        let got = self
            .with_token(&id, |api, token| {
                let action = action.clone();
                Box::pin(async move { api.act(token.expose(), &action).await })
            })
            .await;
        let now = self.host.now();
        let result = match got {
            Ok(lists) => {
                let mut inner = lock(&self.inner);
                let book = inner.books.entry(id).or_default();
                book.lists = Some(lists);
                // The tag was of the lists before the change.
                book.lists_etag = None;
                book.lists_pace.done(now, None);
                book.presence_pace.soon();
                book.problem = None;
                book.updated = Some(now);
                Ok(())
            }
            Err(e) => Err(Self::act_problem(e)),
        };
        self.publish();
        self.wake.notify_one();
        result.map(|()| self.view())
    }

    /// Sets the game's two switches, "Friend list" and "Accept friend
    /// requests".
    pub async fn set_prefs(&self, prefs: Prefs) -> Result<View, ActProblem> {
        let id = self.ready_for_action()?;
        let _turn = self.turn.lock().await;
        let got = self
            .with_token(&id, |api, token| {
                Box::pin(async move { api.set_prefs(token.expose(), prefs).await })
            })
            .await;
        let now = self.host.now();
        let result = match got {
            Ok(after) => {
                let mut inner = lock(&self.inner);
                let book = inner.books.entry(id).or_default();
                book.prefs = Some(after);
                book.prefs_pace
                    .done(now, Some(pace::INTERVAL * pace::CLOSED_TIMES));
                if after.friends {
                    // Turned on: the list is asked again at once.
                    book.lists_pace = Pace::default();
                    book.lists_etag = None;
                }
                Ok(())
            }
            Err(e) => Err(Self::act_problem(e)),
        };
        self.publish();
        self.wake.notify_one();
        result.map(|()| self.view())
    }

    /// Keeps the list up to date for as long as the launcher runs.
    pub async fn run(self: Arc<Self>) {
        loop {
            let next = self.tick().await;
            let wait = (next - self.host.now()).clamp(1, MAX_SLEEP) as u64;
            tokio::select! {
                () = tokio::time::sleep(Duration::from_secs(wait)) => {}
                () = self.wake.notified() => {}
            }
        }
    }
}
