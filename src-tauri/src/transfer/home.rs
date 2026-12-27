//! A remembered phone and its computer at home (stage 7), over
//! [`super::HOME_ALPN`] on the home network only.
//!
//! - The phone opens the first stream and sends [`HomeHello`] with its token
//!   ([`super::pair`]). The computer answers a token it keeps, and nothing
//!   else; wrong tokens are counted and, past [`MAX_WRONG`], the computer
//!   stops listening for a while.
//! - [`Want::Files`]: the computer answers with its installation's list at
//!   once (the player gave it to this phone before) and serves files by sum
//!   as for a QR code. The phone takes only what changed ([`changes`]) or
//!   the worlds that waited for the home network.
//! - [`Want::Back`]: the computer asks its player; on "Take the world" it
//!   backs up its own world, the phone sends the world's list, and the
//!   computer takes the files it lacks by sum. The world is put together
//!   beside the old one and replaces it in one rename.
//! - Nothing here logs a token, a key, an address or a name.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::Duration;

use iroh::Endpoint;
use iroh::endpoint::Connection;
use serde::Serialize;
use tokio::time::timeout;

use super::HOME_ALPN;
use super::give::{self, Given, Giving, Phase, refuse};
use super::manifest::{FileEntry, Manifest, Offer, world_of};
use super::pair::{FromComputer, Phones, token_of, world_name};
use super::take::{self, CONNECT_DEADLINE, Problem, Session, Taken};
use super::wire::{
    Answer, HomeHello, MAX_ANSWER, MAX_PHONE_NAME, MAX_SMALL, Refusal, Want, clean_name,
    read_frame, write_frame,
};
use crate::download::CancelToken;
use crate::storage::paths::{InstanceId, is_within};

/// The version in [`HomeHello`].
pub const HOME_VERSION: u32 = 1;
/// Wrong tokens before the computer stops listening for [`WRONG_PAUSE`].
pub const MAX_WRONG: u32 = 10;
const WRONG_PAUSE: Duration = Duration::from_secs(60);
const HELLO_DEADLINE: Duration = Duration::from_secs(10);
/// Connections that have not yet shown a remembered phone's token; more are
/// refused.
pub const PENDING: usize = 16;
/// The computer sums its installation before it answers.
const ANSWER_DEADLINE: Duration = Duration::from_secs(150);
/// The player on the computer has this long for "Take the world from the phone?".
const ASK_DEADLINE: Duration = Duration::from_secs(120);

type BoxFuture<T> = Pin<Box<dyn Future<Output = T> + Send>>;

/// What the computer's player is asked when a phone gives a world back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asked {
    pub instance: InstanceId,
    pub phone: String,
    pub world: String,
    pub bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// The phone takes changes or a world from the computer.
    Giving,
    /// The computer takes a world from the phone.
    Back,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HomePhase {
    Running,
    Done,
    Failed,
}

/// The computer's bar for a remembered phone.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Told {
    pub instance: InstanceId,
    pub phone: String,
    pub role: Role,
    pub world: Option<String>,
    pub phase: HomePhase,
    pub bytes: u64,
    pub total_bytes: u64,
}

/// The computer's side, given by the app: the phones it remembers, its
/// installation's list, its player's answer, taking a world back, and the bar.
pub struct Computer {
    pub phones: Arc<dyn Fn() -> Phones + Send + Sync>,
    pub offer:
        Arc<dyn Fn(InstanceId) -> BoxFuture<crate::error::LauncherResult<Offer>> + Send + Sync>,
    pub ask: Arc<dyn Fn(Asked) -> BoxFuture<bool> + Send + Sync>,
    #[allow(clippy::type_complexity)]
    pub receive: Arc<
        dyn Fn(
                InstanceId,
                String,
                Session,
                CancelToken,
                take::Tell,
            ) -> BoxFuture<Result<(), Problem>>
            + Send
            + Sync,
    >,
    pub tell: Arc<dyn Fn(Told) + Send + Sync>,
}

/// Listens for remembered phones on `endpoint` (bound with [`HOME_ALPN`])
/// until `cancel`; one phone at a time, another hears "busy".
pub async fn serve_home(endpoint: &Endpoint, computer: Arc<Computer>, cancel: CancelToken) {
    let busy = Arc::new(AtomicBool::new(false));
    let wrong = Arc::new(AtomicU32::new(0));
    let pending = Arc::new(tokio::sync::Semaphore::new(PENDING));
    loop {
        if wrong.load(Ordering::Relaxed) >= MAX_WRONG {
            tokio::select! {
                () = cancel.cancelled() => return,
                () = tokio::time::sleep(WRONG_PAUSE) => wrong.store(0, Ordering::Relaxed),
            }
        }
        let incoming = tokio::select! {
            () = cancel.cancelled() => return,
            incoming = endpoint.accept() => match incoming {
                Some(incoming) => incoming,
                None => return,
            },
        };
        let Ok(permit) = Arc::clone(&pending).try_acquire_owned() else {
            incoming.refuse();
            continue;
        };
        let (computer, busy, wrong, cancel) = (
            Arc::clone(&computer),
            Arc::clone(&busy),
            Arc::clone(&wrong),
            cancel.clone(),
        );
        tokio::spawn(async move {
            let Ok(Ok(connection)) = timeout(HELLO_DEADLINE, incoming).await else {
                return;
            };
            handle(connection, &computer, &busy, &wrong, cancel, permit).await;
        });
    }
}

async fn handle(
    connection: Connection,
    computer: &Computer,
    busy: &AtomicBool,
    wrong: &AtomicU32,
    cancel: CancelToken,
    pending: tokio::sync::OwnedSemaphorePermit,
) {
    let Ok(Ok((mut send, mut recv))) = timeout(HELLO_DEADLINE, connection.accept_bi()).await else {
        connection.close(1u32.into(), b"no stream");
        return;
    };
    let hello = match timeout(
        HELLO_DEADLINE,
        read_frame::<HomeHello>(&mut recv, MAX_SMALL),
    )
    .await
    {
        Ok(Ok(hello)) if hello.protocol_version == HOME_VERSION => hello,
        _ => {
            refuse(&connection, send, Refusal::BadFrame).await;
            return;
        }
    };
    let phones = (computer.phones)();
    let Some(known) = token_of(&hello.token).and_then(|t| phones.find(&t).cloned()) else {
        wrong.fetch_add(1, Ordering::Relaxed);
        refuse(&connection, send, Refusal::Secret).await;
        return;
    };
    // Only refusals in a row pause the computer: a phone it knows ends the count.
    wrong.store(0, Ordering::Relaxed);
    drop(pending);
    if busy.swap(true, Ordering::AcqRel) {
        refuse(&connection, send, Refusal::Busy).await;
        return;
    }
    let _free = Free(busy);
    // The name it says now, else the one it had.
    let phone = clean_name(&hello.phone, MAX_PHONE_NAME).unwrap_or(known.phone);
    let instance = known.instance;
    let told = |role: Role, world: Option<String>| {
        let (tell, phone) = (Arc::clone(&computer.tell), phone.clone());
        move |phase: HomePhase, bytes: u64, total_bytes: u64| {
            tell(Told {
                instance,
                phone: phone.clone(),
                role,
                world: world.clone(),
                phase,
                bytes,
                total_bytes,
            });
        }
    };
    match hello.want {
        Want::Files => {
            // A phone that goes away while the files are summed stops the summing:
            // the offer's future is dropped, which stops its reading.
            let offer = tokio::select! {
                offer = (computer.offer)(instance) => offer,
                _ = connection.closed() => return,
            };
            let Ok(offer) = offer else {
                refuse(&connection, send, Refusal::BadFrame).await;
                return;
            };
            let ok = write_frame(
                &mut send,
                &Answer {
                    accepted: true,
                    refusal: None,
                    manifest: Some(offer.manifest.clone()),
                    pair: None,
                },
                MAX_ANSWER,
            )
            .await
            .is_ok();
            let say = Arc::new(told(Role::Giving, None));
            if !ok {
                return;
            }
            let bar: give::Tell = {
                let say = Arc::clone(&say);
                Arc::new(move |g: Giving| {
                    if g.phase == Phase::Sending && g.total_bytes > 0 {
                        say(HomePhase::Running, g.bytes, g.total_bytes);
                    }
                })
            };
            let given = give::session(connection, send, recv, Arc::new(offer), bar, cancel).await;
            let phase = if given == Given::Done {
                HomePhase::Done
            } else {
                HomePhase::Failed
            };
            say(phase, 0, 0);
        }
        Want::Back { world, bytes } => {
            if !world_name(&world) {
                refuse(&connection, send, Refusal::BadFrame).await;
                return;
            }
            let asked = Asked {
                instance,
                phone: phone.clone(),
                world: world.clone(),
                bytes,
            };
            let yes = tokio::select! {
                () = cancel.cancelled() => false,
                _ = connection.closed() => return,
                yes = timeout(ASK_DEADLINE, (computer.ask)(asked)) => yes.unwrap_or(false),
            };
            if !yes {
                refuse(&connection, send, Refusal::Declined).await;
                return;
            }
            let accepted = Answer {
                accepted: true,
                refusal: None,
                manifest: None,
                pair: None,
            };
            if write_frame(&mut send, &accepted, MAX_SMALL).await.is_err() {
                return;
            }
            let say = Arc::new(told(Role::Back, Some(world.clone())));
            let list = timeout(
                HELLO_DEADLINE * 3,
                read_frame::<Manifest>(&mut recv, MAX_ANSWER),
            )
            .await;
            let manifest = match list {
                Ok(Ok(list)) => list.check().ok().filter(|m| only_world(m, &world)),
                _ => None,
            };
            let Some(manifest) = manifest else {
                connection.close(1u32.into(), b"bad list");
                say(HomePhase::Failed, 0, 0);
                return;
            };
            drop(recv);
            let session = Session {
                connection,
                send,
                manifest,
                pair: None,
            };
            let bar: take::Tell = {
                let say = Arc::clone(&say);
                Arc::new(move |t: Taken| say(HomePhase::Running, t.bytes, t.total_bytes))
            };
            let result = (computer.receive)(instance, world, session, cancel, bar).await;
            say(
                if result.is_ok() {
                    HomePhase::Done
                } else {
                    HomePhase::Failed
                },
                0,
                0,
            );
        }
    }
}

/// Lets the next phone in when a request ends.
struct Free<'a>(&'a AtomicBool);

impl Drop for Free<'_> {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// A list of one world and nothing else: what a phone may give back.
fn only_world(manifest: &Manifest, world: &str) -> bool {
    let worlds = manifest.worlds();
    worlds.len() == 1
        && worlds[0].folder == world
        && manifest.icon.is_none()
        && manifest.lock.is_none()
        && manifest
            .files
            .iter()
            .all(|f| world_of(&f.path) == Some(world))
}

/// The phone dials its computer at home: the key it keeps, at the addresses
/// it keeps, never through a relay.
async fn dial(endpoint: &Endpoint, pair: &FromComputer) -> Result<Connection, Problem> {
    let addr = pair.endpoint_addr().ok_or(Problem::NoNetwork)?;
    let key = addr.id;
    let connection = match timeout(CONNECT_DEADLINE, endpoint.connect(addr, HOME_ALPN)).await {
        Ok(Ok(connection)) => connection,
        _ => return Err(Problem::NoNetwork),
    };
    if connection.remote_id() != key {
        connection.close(1u32.into(), b"wrong key");
        return Err(Problem::NoNetwork);
    }
    Ok(connection)
}

fn hello(pair: &FromComputer, phone: &str, want: Want) -> HomeHello {
    HomeHello {
        protocol_version: HOME_VERSION,
        token: pair.token.clone(),
        phone: phone.chars().take(MAX_PHONE_NAME).collect(),
        want,
    }
}

/// Asks the computer at home for its installation's list; files follow by
/// sum with [`take::fetch_wanted`].
pub async fn open_home(
    endpoint: &Endpoint,
    pair: &FromComputer,
    phone: &str,
) -> Result<Session, Problem> {
    let connection = dial(endpoint, pair).await?;
    let Ok((mut send, mut recv)) = connection.open_bi().await else {
        return Err(Problem::Dropped);
    };
    if write_frame(&mut send, &hello(pair, phone, Want::Files), MAX_SMALL)
        .await
        .is_err()
    {
        return Err(Problem::Dropped);
    }
    let answer = read_answer(&connection, &mut recv).await?;
    drop(recv);
    let manifest = answer
        .manifest
        .ok_or(Problem::BadList)?
        .check()
        .map_err(|_| Problem::BadList)?;
    Ok(Session {
        connection,
        send,
        manifest,
        pair: None,
    })
}

async fn read_answer(
    connection: &Connection,
    recv: &mut iroh::endpoint::RecvStream,
) -> Result<Answer, Problem> {
    let answer = match timeout(ANSWER_DEADLINE, read_frame::<Answer>(recv, MAX_ANSWER)).await {
        Ok(Ok(answer)) => answer,
        Ok(Err(super::wire::FrameError::Io)) | Err(_) => return Err(Problem::Dropped),
        Ok(Err(_)) => return Err(Problem::BadList),
    };
    if !answer.accepted {
        connection.close(0u32.into(), b"refused");
        return Err(Problem::Refused(
            answer.refusal.unwrap_or(Refusal::BadFrame),
        ));
    }
    Ok(answer)
}

/// Gives one world back to the computer at home: its player is asked, then
/// the computer takes the files it lacks by sum.
pub async fn give_back(
    endpoint: &Endpoint,
    pair: &FromComputer,
    phone: &str,
    offer: Arc<Offer>,
    cancel: CancelToken,
    tell: give::Tell,
) -> Result<(), Problem> {
    let worlds = offer.manifest.worlds();
    let [world] = worlds.as_slice() else {
        return Err(Problem::BadList);
    };
    let connection = dial(endpoint, pair).await?;
    let Ok((mut send, mut recv)) = connection.open_bi().await else {
        return Err(Problem::Dropped);
    };
    let want = Want::Back {
        world: world.folder.clone(),
        bytes: world.bytes,
    };
    if write_frame(&mut send, &hello(pair, phone, want), MAX_SMALL)
        .await
        .is_err()
    {
        return Err(Problem::Dropped);
    }
    let answered = tokio::select! {
        () = cancel.cancelled() => Err(Problem::Stopped),
        answer = read_answer(&connection, &mut recv) => answer,
    };
    if let Err(problem) = answered {
        connection.close(2u32.into(), b"stopped");
        return Err(problem);
    }
    if write_frame(&mut send, &offer.manifest, MAX_ANSWER)
        .await
        .is_err()
    {
        return Err(Problem::Dropped);
    }
    match give::session(connection, send, recv, offer, tell, cancel).await {
        Given::Done => Ok(()),
        Given::Stopped => Err(Problem::Stopped),
        _ => Err(Problem::Dropped),
    }
}

/// What "Update from the computer" brings: files to take by sum, where they
/// go, and what goes away. Worlds are never touched.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Update {
    pub wanted: BTreeMap<String, u64>,
    pub put: Vec<FileEntry>,
    pub remove: Vec<String>,
    pub mods: u32,
    pub configs: u32,
    pub others: u32,
    pub bytes: u64,
}

impl Update {
    pub fn nothing(&self) -> bool {
        self.put.is_empty() && self.remove.is_empty()
    }
}

/// The phone's file of a listed path: as listed, or turned off.
fn on_phone(game: &Path, path: &str) -> Option<(PathBuf, u64)> {
    let plain: PathBuf = path.split('/').fold(game.to_path_buf(), |p, s| p.join(s));
    let off = plain.with_file_name(format!("{}.disabled", plain.file_name()?.to_string_lossy()));
    [plain, off].into_iter().find_map(|p| {
        let meta = fs::symlink_metadata(&p).ok()?;
        meta.is_file().then_some((p, meta.len()))
    })
}

/// Compares the computer's list now with the one it gave last (`last`) and
/// the phone's game folder: a file the computer changed, or the phone lost,
/// comes; a file the computer dropped goes, if the phone still has it as it
/// came. Worlds stay as they are on the phone.
pub fn changes(last: &[FileEntry], now: &Manifest, game: &Path) -> Update {
    let before: HashMap<&str, &FileEntry> = last.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut update = Update::default();
    let mut listed = HashSet::new();
    for file in now.files.iter().filter(|f| !f.path.starts_with("saves/")) {
        listed.insert(file.path.as_str());
        let same = before
            .get(file.path.as_str())
            .is_some_and(|b| b.sha256 == file.sha256 && b.size == file.size);
        let here = on_phone(game, &file.path).is_some_and(|(_, size)| size == file.size);
        if same && here {
            continue;
        }
        update.wanted.insert(file.sha256.clone(), file.size);
        update.bytes += file.size;
        if file.path.starts_with("mods/") {
            update.mods += 1;
        } else if file.path.starts_with("config/") || file.path.starts_with("defaultconfigs/") {
            update.configs += 1;
        } else {
            update.others += 1;
        }
        update.put.push(file.clone());
    }
    for old in last {
        if listed.contains(old.path.as_str()) || old.path.starts_with("saves/") {
            continue;
        }
        if on_phone(game, &old.path).is_some_and(|(_, size)| size == old.size) {
            update.remove.push(old.path.clone());
            if old.path.starts_with("mods/") {
                update.mods += 1;
            }
        }
    }
    if let Some(lock) = &now.lock {
        update.wanted.insert(lock.sha256.clone(), lock.size);
    }
    update
}

fn disk() -> Problem {
    Problem::Disk
}

/// Puts a file of the store at `target`: a copy beside it first, then one
/// rename over the old file.
fn put_file(from: &Path, target: &Path) -> Result<(), Problem> {
    let parent = target.parent().ok_or_else(disk)?;
    fs::create_dir_all(parent).map_err(|_| disk())?;
    let name = target.file_name().ok_or_else(disk)?.to_string_lossy();
    let incoming = parent.join(format!(".incoming-{name}"));
    fs::copy(from, &incoming).map_err(|_| disk())?;
    if fs::symlink_metadata(target).is_ok_and(|m| m.is_file()) {
        // Windows renames over nothing only.
        let _ = fs::remove_file(target);
    }
    fs::rename(&incoming, target).map_err(|_| {
        let _ = fs::remove_file(&incoming);
        disk()
    })
}

/// Applies an [`Update`] whose files the store holds: each in place (a mod
/// turned off stays off, one the catalog calls harmful comes in off), the
/// dropped ones removed, and the content lock as it came.
pub fn apply_update(
    update: &Update,
    now: &Manifest,
    instance_dir: &Path,
    store: &Path,
    harmful: &HashSet<String>,
) -> Result<(), Problem> {
    let game = instance_dir.join("game");
    for file in &update.put {
        let plain: PathBuf = file.path.split('/').fold(game.clone(), |p, s| p.join(s));
        if !is_within(&game, &plain) {
            return Err(Problem::BadList);
        }
        let from = store.join(&file.sha256);
        let lower = file.path.to_ascii_lowercase();
        let jar =
            lower.starts_with("mods/") && (lower.ends_with(".jar") || lower.ends_with(".litemod"));
        let was_off = on_phone(&game, &file.path).is_some_and(|(p, _)| p != plain);
        let bad = jar
            && !harmful.is_empty()
            && take::sha1_of(&from).is_some_and(|h| harmful.contains(&h));
        let target = if was_off || bad {
            plain.with_file_name(format!(
                "{}.disabled",
                plain.file_name().ok_or_else(disk)?.to_string_lossy()
            ))
        } else {
            plain.clone()
        };
        put_file(&from, &target)?;
        if target != plain {
            let _ = fs::remove_file(&plain);
        }
    }
    for path in &update.remove {
        if let Some((file, _)) = on_phone(&game, path)
            && is_within(&game, &file)
        {
            let _ = fs::remove_file(file);
        }
    }
    if let Some(lock) = &now.lock {
        let read = crate::icons::read_small(&store.join(&lock.sha256), super::manifest::MAX_LOCK)
            .and_then(|b| serde_json::from_slice::<crate::mods::content::ContentLock>(&b).ok());
        if let Some(mut content) = read {
            take::clean_lock(&mut content, |path| on_phone(&game, path).is_some());
            crate::storage::document::save(&instance_dir.join("content.lock.json"), &content, None)
                .map_err(|_| disk())?;
        }
    }
    for sha in update.wanted.keys() {
        let _ = fs::remove_file(store.join(sha));
    }
    Ok(())
}

/// Puts a world of `manifest` together at `target` (which must not exist):
/// each file from `have` (files of the same sum already on this device) or
/// from the store, in a folder beside it renamed into place at the end.
pub fn place_world(
    manifest: &Manifest,
    world: &str,
    have: &HashMap<String, PathBuf>,
    store: &Path,
    target: &Path,
) -> Result<(), Problem> {
    let saves = target.parent().ok_or_else(disk)?;
    let staging = saves.join(format!(".taking-{}", uuid::Uuid::new_v4()));
    let made = (|| {
        fs::create_dir_all(&staging).map_err(|_| disk())?;
        let prefix = format!("saves/{world}/");
        for file in &manifest.files {
            let Some(inside) = file.path.strip_prefix(&prefix) else {
                continue;
            };
            let to: PathBuf = inside.split('/').fold(staging.clone(), |p, s| p.join(s));
            if !is_within(&staging, &to) {
                return Err(Problem::BadList);
            }
            if let Some(parent) = to.parent() {
                fs::create_dir_all(parent).map_err(|_| disk())?;
            }
            let from = have
                .get(&file.sha256)
                .cloned()
                .unwrap_or_else(|| store.join(&file.sha256));
            fs::copy(&from, &to).map_err(|_| disk())?;
        }
        Ok(())
    })();
    if let Err(problem) = made {
        let _ = fs::remove_dir_all(&staging);
        return Err(problem);
    }
    fs::rename(&staging, target).map_err(|_| {
        let _ = fs::remove_dir_all(&staging);
        disk()
    })
}

/// The files of a world folder on this device by sum: what need not come.
pub fn world_sums(dir: &Path, cancel: &CancelToken) -> HashMap<String, PathBuf> {
    let mut sums = HashMap::new();
    let mut stack = vec![(dir.to_path_buf(), 0usize)];
    let mut walked = 0usize;
    while let Some((at, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&at) else {
            continue;
        };
        for entry in entries.flatten() {
            walked += 1;
            if walked > 200_000 || cancel.is_cancelled() {
                return sums;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() && depth < 14 {
                stack.push((entry.path(), depth + 1));
            } else if kind.is_file()
                && let Ok((sha, _)) = super::manifest::sha256_file(&entry.path(), cancel)
            {
                sums.insert(sha, entry.path());
            }
        }
    }
    sums
}

/// The computer takes a world back from the phone: only the files it lacks
/// by sum come; the world is put together beside its own and replaces it
/// (the caller backed it up first).
pub async fn receive_world(
    session: Session,
    game: &Path,
    world: &str,
    store: &Path,
    cancel: &CancelToken,
    tell: take::Tell,
) -> Result<(), Problem> {
    if !world_name(world) {
        return Err(Problem::BadList);
    }
    // The game may leave a link for its saves or this world: nothing
    // is read, written or removed through one.
    if !plain_world(game, world) {
        return Err(disk());
    }
    let saves = game.join("saves");
    let current = saves.join(world);
    let have = {
        let (current, cancel) = (current.clone(), cancel.clone());
        tokio::task::spawn_blocking(move || world_sums(&current, &cancel))
            .await
            .map_err(|_| disk())?
    };
    let wanted: BTreeMap<String, u64> = session
        .manifest
        .files
        .iter()
        .filter(|f| !have.contains_key(&f.sha256))
        .map(|f| (f.sha256.clone(), f.size))
        .collect();
    let place = {
        let (store, world, wanted) = (store.to_path_buf(), world.to_owned(), wanted.clone());
        move |manifest: &Manifest| {
            let manifest = manifest.clone();
            Box::pin(async move {
                tokio::task::spawn_blocking(move || {
                    swap_world(&manifest, &world, &have, &store, &saves, &current, &wanted)
                })
                .await
                .map_err(|_| disk())?
            }) as Pin<Box<dyn Future<Output = Result<(), Problem>> + Send>>
        }
    };
    take::fetch_wanted_then(session, wanted, store, cancel, tell, None, place)
        .await
        .map(|_| ())
}

/// Whether `saves/<world>` in `game` is reached through no link and is a real
/// folder or not there.
pub(super) fn plain_world(game: &Path, world: &str) -> bool {
    let at = Path::new("saves").join(world);
    crate::sandbox::plain_way(game, &at.join("x"))
        && fs::symlink_metadata(game.join(&at)).map_or(true, |m| m.is_dir())
}

/// Puts the world together beside the old one and swaps them in two renames.
fn swap_world(
    manifest: &Manifest,
    world: &str,
    have: &HashMap<String, PathBuf>,
    store: &Path,
    saves: &Path,
    current: &Path,
    wanted: &BTreeMap<String, u64>,
) -> Result<(), Problem> {
    // Again before anything is made or moved.
    if !saves.parent().is_some_and(|game| plain_world(game, world)) {
        return Err(disk());
    }
    fs::create_dir_all(saves).map_err(|_| disk())?;
    let fresh = saves.join(format!(".taken-{}", uuid::Uuid::new_v4()));
    place_world(manifest, world, have, store, &fresh)?;
    let old = saves.join(format!(".replaced-{}", uuid::Uuid::new_v4()));
    let had = fs::symlink_metadata(current).is_ok();
    if had && fs::rename(current, &old).is_err() {
        let _ = fs::remove_dir_all(&fresh);
        return Err(disk());
    }
    if fs::rename(&fresh, current).is_err() {
        if had {
            let _ = fs::rename(&old, current);
        }
        let _ = fs::remove_dir_all(&fresh);
        return Err(disk());
    }
    if had {
        let _ = fs::remove_dir_all(&old);
    }
    for sha in wanted.keys() {
        let _ = fs::remove_file(store.join(sha));
    }
    Ok(())
}
