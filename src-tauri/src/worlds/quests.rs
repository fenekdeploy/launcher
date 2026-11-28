//! The FTB Quests of a world shared with friends, read on the computer that
//! keeps it. A world the launcher hosts keeps its save in the
//! server's folder and its book in the server's `config/` (a pack's settings
//! go there with it), else in the host's room installation; a single-player
//! world opened for friends is a save of one of the player's own
//! installations. Each member is found by the UUIDs the world may know them
//! by: the offline one of their nick (the world servers run in offline mode,
//! as does the second listener of a single-player game), or a profile of
//! this launcher with that name.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde::Deserialize;

use super::identity::Nick;
use super::service::{Problem, QuestProgress, WorldsClient};
use super::{safety, solo, world};
use crate::error::{LauncherError, LauncherResult};
use crate::quests::{self, MAX_PLAYERS, SharedQuests, outline};
use crate::state::AppState;
use crate::storage::paths::{DataRoot, InstanceId, WorldId};
use crate::sync::lock;

/// Saves of one installation looked through for a single-player room's.
const MAX_SAVES: usize = 1_000;

/// Which world a room plays, as its page knows it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct QuestsOf {
    /// The room, for the host's room installation of a hosted world.
    pub room: String,
    /// The room's world on this computer.
    pub world: String,
    /// The room is a single-player world opened for friends.
    #[serde(default)]
    pub single: bool,
}

/// Where a room's quests are read: the book, the jars that name its items
/// and the save.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub book: PathBuf,
    pub instance: InstanceId,
    pub save: PathBuf,
}

fn canonical_uuid(text: &str) -> Option<uuid::Uuid> {
    uuid::Uuid::parse_str(text)
        .ok()
        .filter(|u| u.hyphenated().to_string() == text)
}

fn has_book(game_dir: &Path) -> bool {
    fs::symlink_metadata(game_dir.join("config/ftbquests/quests/data.snbt"))
        .is_ok_and(|m| m.is_file())
}

/// Where the quests of `of` are on this computer; none when this computer
/// does not keep its world or has no installation for it.
pub fn place(root: &DataRoot, state: &AppState, of: &QuestsOf) -> LauncherResult<Option<Place>> {
    let room = canonical_uuid(&of.room)
        .ok_or_else(|| LauncherError::invalid_input("This is not a room."))?
        .hyphenated()
        .to_string();
    if of.single {
        canonical_uuid(&of.world)
            .ok_or_else(|| LauncherError::invalid_input("This is not a world."))?;
        return Ok(single_save(root, state, &of.world));
    }
    let id: WorldId = of
        .world
        .parse()
        .map_err(|_| LauncherError::invalid_input("This is not a world."))?;
    world::load(root, id)?;
    let Some(instance) = state
        .instance_ids()
        .into_iter()
        .filter_map(|i| state.instance(i))
        .find(|i| i.world_room.as_deref() == Some(room.as_str()))
    else {
        return Ok(None);
    };
    let server = root.world_server_dir(id);
    Ok(Some(Place {
        book: if has_book(&server) {
            server
        } else {
            root.game_dir(instance.id)
        },
        instance: instance.id,
        save: safety::save_dir(root, id),
    }))
}

/// The save of one of the player's installations a single-player room was
/// made for: its world ID is the hash of the installation and the folder.
fn single_save(root: &DataRoot, state: &AppState, world: &str) -> Option<Place> {
    state
        .instance_ids()
        .into_iter()
        .filter_map(|i| state.instance(i))
        .filter(|i| i.world_room.is_none())
        .find_map(|instance| {
            let game_dir = root.game_dir(instance.id);
            let folder = fs::read_dir(game_dir.join("saves"))
                .ok()?
                .flatten()
                .take(MAX_SAVES)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .filter_map(|e| e.file_name().into_string().ok())
                .find(|name| solo::world_id(instance.id, name) == world)?;
            Some(Place {
                save: game_dir.join("saves").join(folder),
                book: game_dir,
                instance: instance.id,
            })
        })
}

/// Everyone this launcher plays as, by the UUID their worlds know them by:
/// the Microsoft profiles, the nicks without an account, the launcher
/// account's nick and the built-in player.
pub fn known_players(state: &AppState) -> Vec<(uuid::Uuid, String)> {
    use crate::launch::notoken::NoTokenProfile;
    let accounts = state.accounts_file();
    let offline = |name: &str| {
        NoTokenProfile::new(name)
            .ok()
            .and_then(|p| uuid::Uuid::parse_str(&p.uuid()).ok())
            .map(|uuid| (uuid, name.to_owned()))
    };
    let mut known: Vec<(uuid::Uuid, String)> = accounts
        .accounts
        .iter()
        .filter_map(|a| {
            uuid::Uuid::parse_str(&a.profile_id)
                .ok()
                .map(|uuid| (uuid, a.profile_name.clone()))
        })
        .collect();
    known.extend(
        accounts
            .notoken_profiles
            .iter()
            .filter_map(|p| offline(&p.name)),
    );
    known.extend(
        accounts
            .launcher_account
            .iter()
            .filter_map(|a| offline(&a.nick)),
    );
    known.extend(offline(NoTokenProfile::default().name()));
    known.dedup_by(|a, b| a.0 == b.0);
    known
}

/// The members as the world may know them: each valid nick with its offline
/// UUID and the UUIDs of this launcher's profiles of that name. Nicks that
/// are no nicks, and repeats, are left out.
pub fn players(nicks: &[String], known: &[(uuid::Uuid, String)]) -> Vec<(String, Vec<uuid::Uuid>)> {
    let mut out: Vec<(String, Vec<uuid::Uuid>)> = Vec::new();
    for text in nicks.iter().take(MAX_PLAYERS) {
        let Ok(nick) = Nick::parse(text) else {
            continue;
        };
        if out
            .iter()
            .any(|(n, _)| n.eq_ignore_ascii_case(nick.as_str()))
        {
            continue;
        }
        let mut uuids = vec![nick.offline_uuid()];
        for (uuid, name) in known {
            if name.eq_ignore_ascii_case(nick.as_str()) && !uuids.contains(uuid) {
                uuids.push(*uuid);
            }
        }
        out.push((nick.as_str().to_owned(), uuids));
    }
    out
}

/// The quests of a room's world for its members, and the book for `chosen`.
pub fn read(
    root: &DataRoot,
    place: &Place,
    players: &[(String, Vec<uuid::Uuid>)],
    chosen: &str,
    language: &str,
) -> Option<SharedQuests> {
    let inputs = crate::advancements::inputs_for(root, place.instance, &place.save, language)?;
    quests::shared(&place.book, &inputs, &place.save, players, chosen)
}

/// How often a host sends its room's quests.
pub const SEND_EVERY: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 60 });

/// What a host read of its room's quests to send: the book and each member's
/// progress.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Read {
    pub book: Vec<u8>,
    pub sha256: String,
    /// The quests' titles in the book's order, for the player's own quests done.
    pub titles: Vec<Option<String>>,
    /// The nicks this launcher plays as, lower case: their quests done show
    /// in Discord.
    pub own: Vec<String>,
    pub members: Vec<(String, Option<String>, outline::Bits)>,
}

/// How often a host whose room's owner keeps the quests to it asks again
/// whether they are shown.
const OFF_ASKED_EVERY: Duration = Duration::from_secs(if cfg!(test) { 0 } else { 600 });

/// What the service was last told, across the room's sessions.
#[derive(Debug, Default)]
struct Told {
    /// Whether the service was asked which book it keeps.
    asked: bool,
    /// When the service said the owner keeps the quests to the host's launcher.
    off: Option<Instant>,
    /// The book the service keeps, as it named it.
    book: Option<String>,
    /// Each member's progress the service took last.
    members: HashMap<String, (Option<String>, outline::Bits)>,
    last: Option<Instant>,
}

/// Where a host reads its room's quests to send.
struct Source {
    root: DataRoot,
    place: Place,
    room: String,
    language: String,
    known: Vec<(uuid::Uuid, String)>,
}

impl Source {
    /// The room's book and the progress of `members` in it; none when the
    /// world has no book, or none fits the service.
    fn read(&self, members: &[Nick]) -> Option<Read> {
        let inputs = crate::advancements::inputs_for(
            &self.root,
            self.place.instance,
            &self.place.save,
            &self.language,
        )?;
        let book = quests::book_of(&self.place.book, &inputs)?;
        let (bytes, sha256) = outline::body(&book)?;
        let nicks: Vec<String> = members.iter().map(|n| n.as_str().to_owned()).collect();
        let players = players(&nicks, &self.known);
        let members = quests::teams_of(&self.place.save, &players)
            .into_iter()
            .map(|(nick, team, progress)| {
                (
                    nick,
                    Some(outline::team_token(&self.room, &team)),
                    outline::bits(&book, &progress),
                )
            })
            .collect();
        Some(Read {
            book: bytes,
            sha256,
            titles: outline::titles(&book),
            own: self.known.iter().map(|(_, n)| n.to_lowercase()).collect(),
            members,
        })
    }
}

/// A host's sending of its room's quests: once a minute, the book
/// when the service has another, and each member's progress that changed.
pub struct Sender {
    source: Arc<Source>,
    told: tokio::sync::Mutex<Told>,
}

impl Sender {
    /// The sending of room `room`'s quests from this computer, which keeps
    /// its world; none when it has no installation for it.
    pub fn for_room(
        root: &DataRoot,
        state: &AppState,
        of: &QuestsOf,
        language: &str,
    ) -> Option<Self> {
        let place = place(root, state, of).ok()??;
        Some(Self::new(
            root.clone(),
            place,
            &of.room,
            language,
            known_players(state),
        ))
    }

    pub fn new(
        root: DataRoot,
        place: Place,
        room: &str,
        language: &str,
        known: Vec<(uuid::Uuid, String)>,
    ) -> Self {
        Self {
            source: Arc::new(Source {
                root,
                place,
                room: room.to_owned(),
                language: language.to_owned(),
                known,
            }),
            told: tokio::sync::Mutex::new(Told::default()),
        }
    }

    /// Sends what changed of the room's quests in `session`, when a minute
    /// passed since the last time. A round still running is not doubled.
    pub async fn send(&self, client: &WorldsClient, session: &str, members: Vec<Nick>) {
        let Ok(mut told) = self.told.try_lock() else {
            return;
        };
        if told.last.is_some_and(|at| at.elapsed() < SEND_EVERY) {
            return;
        }
        told.last = Some(Instant::now());
        if told.off.is_some_and(|at| at.elapsed() < OFF_ASKED_EVERY)
            || !ask(client, &self.source.room, &mut told).await
        {
            return;
        }
        let source = Arc::clone(&self.source);
        let read = tokio::task::spawn_blocking(move || source.read(&members)).await;
        if let Ok(Some(read)) = read {
            tell(client, &self.source.room, session, read, &mut told).await;
        }
    }
}

/// Tells the service what changed since `told`: the book when it keeps
/// another, then each member's progress it did not take yet.
async fn tell(client: &WorldsClient, room: &str, session: &str, read: Read, told: &mut Told) {
    if !ask(client, room, told).await {
        return;
    }
    if told.book.as_deref() != Some(read.sha256.as_str()) {
        let Ok(value) = serde_json::from_slice(&read.book) else {
            return;
        };
        match client.quest_book(session, value).await {
            Ok(sha) => {
                told.off = None;
                told.book = Some(sha);
                told.members.clear();
                crate::stats::room_quests(crate::stats::RoomQuestsStep::Book);
            }
            // `quests_off`: the owner keeps them now; asked again.
            Err(Problem::Refused) => {
                told.asked = false;
                return;
            }
            Err(_) => return,
        }
    }
    let Some(book) = told.book.clone() else {
        return;
    };
    for (nick, team, bits) in read.members {
        let now = (team.clone(), bits.clone());
        let before = told.members.get(&nick).map(|(_, b)| b.done.clone());
        if told.members.get(&nick) == Some(&now) {
            continue;
        }
        let sent = QuestProgress {
            nick: nick.clone(),
            book: book.clone(),
            team,
            done: bits.done,
            started: bits.started,
            tasks: bits.tasks,
        };
        match client.quest_progress(session, &sent).await {
            Ok(true) => {
                if read.own.contains(&nick.to_lowercase())
                    && let Some(title) =
                        before.and_then(|b| first_done(&b, &sent.done, &read.titles))
                {
                    crate::discord::quest_done(&title);
                }
                told.members.insert(nick, now);
                crate::stats::room_quests(crate::stats::RoomQuestsStep::Progress);
            }
            Ok(false) => {}
            // `book_missing`: the service lost the book, which goes again;
            // or `quests_off`: the owner keeps them now. Asked again.
            Err(Problem::Refused) => {
                told.asked = false;
                told.book = None;
                return;
            }
            Err(_) => return,
        }
    }
}

/// The title of the first quest done in `after` that was not in `before`,
/// both bitmaps of one book; none when none is, or it has no title.
fn first_done(before: &str, after: &str, titles: &[Option<String>]) -> Option<String> {
    use base64::Engine as _;
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let (before, after) = (b64.decode(before).ok()?, b64.decode(after).ok()?);
    if before.len() != after.len() {
        return None;
    }
    titles.iter().enumerate().find_map(|(i, title)| {
        let bit = 1u8 << (i % 8);
        let new = after.get(i / 8)? & bit != 0 && before.get(i / 8)? & bit == 0;
        new.then(|| title.clone()).flatten()
    })
}

/// Asks the service, once a hosting and again after a refusal, which book it
/// keeps and whether the room's quests are shown; false when they are not or
/// the service could not tell.
async fn ask(client: &WorldsClient, room: &str, told: &mut Told) -> bool {
    if told.asked {
        return told.off.is_none();
    }
    let Ok(kept) = client.room_quests(room).await else {
        return false;
    };
    told.asked = true;
    if !kept.shared {
        told.off = Some(Instant::now());
        told.book = None;
        told.members.clear();
        // Asked again once [`OFF_ASKED_EVERY`] passed.
        told.asked = false;
        return false;
    }
    told.off = None;
    told.book = kept.book.map(|b| b.sha256);
    true
}

/// Books read back from the service, by room and SHA-256, at most.
const BOOKS_KEPT: usize = 4;

static BOOKS: std::sync::Mutex<Vec<(String, String, quests::book::Book)>> =
    std::sync::Mutex::new(Vec::new());

/// What a member's launcher needs to show a room's quests that its host sent:
/// the room installation here, if any, for the items' names and icons, and
/// the game version for an installation of it otherwise.
pub struct Looks {
    pub root: DataRoot,
    pub instance: Option<InstanceId>,
    pub minecraft: String,
    pub language: String,
}

/// A room's quests as its host last sent them: every member of
/// `members` with their count, and the book with `chosen`'s progress; none
/// when the host sent no book.
pub async fn kept(
    client: &WorldsClient,
    room: &str,
    members: &[String],
    chosen: &str,
    looks: Looks,
) -> Result<Option<SharedQuests>, Problem> {
    let kept = client.room_quests(room).await?;
    let Some(meta) = kept.book else {
        return Ok(None);
    };
    let remembered = lock(&BOOKS)
        .iter()
        .find(|(r, sha, _)| r == room && *sha == meta.sha256)
        .map(|(_, _, book)| book.clone());
    let book = match remembered {
        Some(book) => book,
        None => {
            let body = client.room_quest_book(room).await?;
            let bytes = serde_json::to_vec(&body).map_err(|_| Problem::Server)?;
            let Some(book) = outline::read(&bytes) else {
                return Ok(None);
            };
            let mut books = lock(&BOOKS);
            books.retain(|(r, _, _)| r != room);
            books.push((room.to_owned(), meta.sha256.clone(), book.clone()));
            while books.len() > BOOKS_KEPT {
                books.remove(0);
            }
            book
        }
    };
    let row = |nick: &str| {
        kept.players
            .iter()
            .find(|p| p.nick.eq_ignore_ascii_case(nick))
    };
    let players: Vec<quests::PlayerQuests> = members
        .iter()
        .take(MAX_PLAYERS)
        .map(|nick| {
            let found = row(nick);
            quests::PlayerQuests {
                nick: nick.clone(),
                done: found.map(|p| p.count as usize),
                team: found.and_then(|p| p.team.clone()),
                shown: nick.eq_ignore_ascii_case(chosen),
            }
        })
        .collect();
    let theirs = row(chosen);
    let progress = theirs.and_then(|p| {
        outline::progress(
            &book,
            &outline::Bits {
                done: p.done.clone(),
                started: p.started.clone(),
                tasks: p.tasks.clone(),
            },
        )
    });
    let updated = theirs.filter(|_| progress.is_some()).map(|p| p.at);
    // Each member's quests done, for the heads on the map.
    let done: Vec<(String, std::collections::HashSet<String>)> = members
        .iter()
        .take(MAX_PLAYERS)
        .filter_map(|nick| {
            let p = row(nick)?;
            let bits = outline::Bits {
                done: p.done.clone(),
                started: p.started.clone(),
                tasks: Default::default(),
            };
            Some((nick.clone(), outline::progress(&book, &bits)?.completed))
        })
        .collect();
    let sha = meta.sha256.clone();
    let quests = tokio::task::spawn_blocking(move || {
        let (game_dir, inputs) = looks_of(&looks);
        quests::from_host(&game_dir, &inputs, &sha, book, progress.as_ref())
    })
    .await
    .map_err(|_| Problem::Server)?;
    Ok(quests.map(|quests| SharedQuests {
        players,
        done_by: quests::done_by(&quests, done.iter().map(|(n, d)| (n.as_str(), d))),
        quests,
        updated,
    }))
}

/// The game folder and jars that name a room's items here: the room
/// installation's, else an installation of the room's game version, else
/// none (the book shows without icons).
fn looks_of(looks: &Looks) -> (PathBuf, crate::advancements::Inputs) {
    if let Some(id) = looks.instance {
        let game_dir = looks.root.game_dir(id);
        if let Some(mut inputs) =
            crate::advancements::inputs_for(&looks.root, id, &game_dir, &looks.language)
        {
            inputs.datapacks.clear();
            return (game_dir, inputs);
        }
    }
    let inputs = crate::advancements::version_inputs(
        &looks.root,
        Some(looks.minecraft.as_str()),
        None,
        None,
        &looks.language,
    )
    .unwrap_or_else(|| crate::advancements::Inputs {
        game_jar: PathBuf::new(),
        assets: None,
        mod_jars: Vec::new(),
        datapacks: Vec::new(),
        language: looks.language.clone(),
    });
    // No kubejs/ of a pack here: FTB Quests' own look from the jars only.
    (looks.root.path().join("nonexistent-game-folder"), inputs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::vault::MemoryStore;
    use crate::install::service::BoxFuture;
    use crate::secrets::SecretString;
    use crate::sync::lock;
    use crate::worlds::fake_service::{self, ROOM};
    use crate::worlds::service::Token;

    const HOST: &str = "11111111-1111-4111-8111-111111111111";
    const SESSION: &str = "00000000-0000-4000-8000-000000000099";

    struct Fixed(String);

    impl Token for Fixed {
        fn token(&self) -> BoxFuture<'_, Result<SecretString, Problem>> {
            let token = self.0.clone();
            Box::pin(async move { Ok(SecretString::new(token)) })
        }
    }

    fn bits(done: u8) -> outline::Bits {
        use base64::Engine as _;
        let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        outline::Bits {
            done: b64.encode([done]),
            started: b64.encode([0u8]),
            tasks: std::collections::BTreeMap::new(),
        }
    }

    #[tokio::test]
    async fn the_host_sends_the_book_once_and_progress_that_changed() {
        let fake = fake_service::start(&[(HOST, "Host_Player", true)]).await;
        lock(&fake.world).session = Some((SESSION.to_owned(), 1, "e".repeat(64), false));
        let client = WorldsClient::new(
            "test",
            &fake.base,
            Arc::new(MemoryStore::default()),
            Arc::new(Fixed(fake_service::token(HOST))),
            "Test computer",
        )
        .unwrap();
        // Written as a JSON value writes it, as `outline::body` does.
        let book: serde_json::Value =
            serde_json::from_str(r#"{"version":1,"shape":null,"chapters":[]}"#).unwrap();
        let book = serde_json::to_vec(&book).unwrap();
        let read = |done: u8| Read {
            book: book.clone(),
            sha256: hex::encode(sha2::Sha256::digest(&book)),
            titles: Vec::new(),
            own: vec!["host_player".to_owned()],
            members: vec![
                ("Host_Player".to_owned(), Some("0a".to_owned()), bits(done)),
                ("Tim".to_owned(), None, bits(0)),
            ],
        };
        use sha2::Digest as _;
        let mut told = Told::default();
        tell(&client, ROOM, SESSION, read(1), &mut told).await;
        let puts = |fake: &fake_service::Fake| {
            lock(&fake.world)
                .calls
                .iter()
                .filter(|c| c.starts_with("PUT"))
                .cloned()
                .collect::<Vec<_>>()
        };
        assert_eq!(
            puts(&fake),
            [
                format!("PUT /v1/sessions/{SESSION}/quests/book"),
                format!("PUT /v1/sessions/{SESSION}/quests/progress"),
                format!("PUT /v1/sessions/{SESSION}/quests/progress"),
            ]
        );
        assert_eq!(
            lock(&fake.world).quest_progress["Host_Player"]["team"],
            "0a"
        );

        // Nothing changed: nothing goes. The host's own progress changed: it goes alone.
        tell(&client, ROOM, SESSION, read(1), &mut told).await;
        assert_eq!(puts(&fake).len(), 3);
        tell(&client, ROOM, SESSION, read(3), &mut told).await;
        assert_eq!(puts(&fake).len(), 4);

        // A new hosting asks the service which book it keeps and sends none.
        let mut fresh = Told::default();
        tell(&client, ROOM, SESSION, read(3), &mut fresh).await;
        let calls = lock(&fake.world).calls.clone();
        assert!(calls.contains(&format!("GET /v1/rooms/{ROOM}/quests")));
        assert_eq!(
            puts(&fake).iter().filter(|c| c.ends_with("/book")).count(),
            1
        );

        // The service lost the book: it goes again next time.
        lock(&fake.world).quest_book = None;
        tell(&client, ROOM, SESSION, read(7), &mut told).await;
        assert_eq!(told.book, None);
        tell(&client, ROOM, SESSION, read(7), &mut told).await;
        {
            let world = lock(&fake.world);
            assert!(world.quest_book.is_some());
            assert_eq!(world.quest_progress.len(), 2);
        }

        // The owner keeps them to the host: refused, asked again, nothing goes.
        lock(&fake.world).quests_off = true;
        let sent = puts(&fake).len();
        tell(&client, ROOM, SESSION, read(15), &mut told).await;
        assert!(!told.asked);
        tell(&client, ROOM, SESSION, read(15), &mut told).await;
        assert!(told.off.is_some());
        tell(&client, ROOM, SESSION, read(31), &mut told).await;
        assert_eq!(puts(&fake).len(), sent + 1, "only the refused progress");
        // Shown again: asked once more, the book goes anew.
        lock(&fake.world).quests_off = false;
        tell(&client, ROOM, SESSION, read(31), &mut told).await;
        assert_eq!(told.off, None);
        assert!(lock(&fake.world).quest_book.is_some());
    }

    #[test]
    fn the_players_own_quest_done_is_named_by_its_title() {
        use base64::Engine as _;
        let b64 = |bytes: &[u8]| base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let titles = vec![
            Some("Wood".to_owned()),
            None,
            Some("Stone".to_owned()),
            Some("Iron".to_owned()),
        ];
        assert_eq!(
            first_done(&b64(&[0b0001]), &b64(&[0b1101]), &titles).as_deref(),
            Some("Stone")
        );
        // Without a title, none; nothing new, none; another book's bitmaps, none.
        assert_eq!(first_done(&b64(&[0b0001]), &b64(&[0b0011]), &titles), None);
        assert_eq!(first_done(&b64(&[0b0101]), &b64(&[0b0101]), &titles), None);
        assert_eq!(first_done(&b64(&[1]), &b64(&[1, 1]), &titles), None);
        assert_eq!(first_done("%%", &b64(&[1]), &titles), None);
    }

    #[test]
    fn members_are_known_by_their_offline_uuid_and_own_profiles() {
        let profile = uuid::Uuid::parse_str("4f0b2c3e-5a1d-4c7e-9f00-1234567890ab").unwrap();
        let known = vec![(profile, "Kira_Mine".to_owned())];
        let nicks = [
            "kira_mine",
            "Tim",
            "../x",
            "Kira_Mine",
            "a-very-long-nickname-indeed",
        ]
        .map(str::to_owned);
        let found = players(&nicks, &known);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].0, "kira_mine");
        assert_eq!(
            found[0].1,
            [Nick::parse("kira_mine").unwrap().offline_uuid(), profile]
        );
        assert_eq!(found[1].1, [Nick::parse("Tim").unwrap().offline_uuid()]);
        let many: Vec<String> = (0..200).map(|i| format!("p{i:03}")).collect();
        assert_eq!(players(&many, &[]).len(), MAX_PLAYERS);
    }

    #[test]
    fn junk_rooms_and_worlds_are_refused() {
        assert!(canonical_uuid("4F0B2C3E-5A1D-4C7E-9F00-1234567890AB").is_none());
        assert!(canonical_uuid("../../etc").is_none());
        assert!(canonical_uuid("4f0b2c3e-5a1d-4c7e-9f00-1234567890ab").is_some());
    }
}
