//! New worlds that wait for mods the catalog is still looking for.
//!
//! A world with mods takes them only from the catalog. When the installation has mods the
//! catalog lacks, it is asked to look for them ([`crate::mods::look_for`]) and the world
//! waits here instead of being refused: it is made by itself once every mod is there. When
//! one is nowhere to be found, it stops waiting and says which.
//!
//! The list lives as long as the launcher runs and is never written to disk.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::app::Worlds;
use super::pack::{self, MissingMod, MissingState, Unbuilt};
use super::properties::WorldSettings;
use super::service::Room;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::storage::paths::InstanceId;
use crate::sync::lock;

/// How long until mods on their way are looked at again. The lookup is one small request;
/// the catalog's own search is asked less often ([`crate::mods::FindState`]).
pub const LOOK_AGAIN: Duration = Duration::from_secs(20);
/// A wait this long is said to be slow, and its mods are asked about less often: a file
/// held for a person's look can take hours.
const SLOW_AFTER: Duration = Duration::from_secs(10 * 60);
const LOOK_AGAIN_SLOW: Duration = Duration::from_secs(5 * 60);
/// Worlds waiting at once.
const MAX_WAITING: usize = 5;

/// What the player asked for in "Create a world" or "Import a world".
#[derive(Debug, Clone)]
pub enum NewWorld {
    Create {
        name: String,
        description: String,
        minecraft: String,
        settings: WorldSettings,
        /// The installation whose mods the world takes.
        from: Option<InstanceId>,
    },
    Import {
        instance: InstanceId,
        save: String,
        name: String,
        description: String,
    },
}

impl NewWorld {
    fn name(&self) -> &str {
        match self {
            Self::Create { name, .. } | Self::Import { name, .. } => name,
        }
    }

    fn instance(&self) -> Option<InstanceId> {
        match self {
            Self::Create { from, .. } => *from,
            Self::Import { instance, .. } => Some(*instance),
        }
    }
}

/// A waiting world, for the interface.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WaitingView {
    pub id: String,
    pub name: String,
    pub instance_id: InstanceId,
    pub mods: Vec<MissingMod>,
    /// The mods are there; the installation's game or another change holds its files.
    pub blocked: bool,
    /// The mods' check takes long.
    pub slow: bool,
    /// Why it was not made though the mods are there.
    pub failed: Option<LauncherError>,
}

struct Entry {
    view: WaitingView,
    /// The launcher account it is made for: another one signed in here neither sees it
    /// nor gets it.
    owner: Option<String>,
    request: NewWorld,
    since: Instant,
    next: Instant,
    /// A look or the making itself runs.
    busy: bool,
}

impl Entry {
    /// Nothing more will happen by itself.
    fn stopped(&self) -> bool {
        self.view.failed.is_some() || self.view.mods.iter().any(MissingMod::stopped)
    }

    /// What a look at the mods found, and when the next one is due.
    fn looked(&mut self, mut mods: Vec<MissingMod>, now: Instant) {
        pack::remember(&self.view.mods, &mut mods);
        self.view.slow = mods.iter().any(MissingMod::on_the_way)
            && now.saturating_duration_since(self.since) >= SLOW_AFTER;
        self.view.mods = mods;
        self.next = now
            + if self.view.slow {
                LOOK_AGAIN_SLOW
            } else {
                LOOK_AGAIN
            };
    }
}

#[derive(Default)]
struct List {
    /// The launcher account signed in now.
    account: Option<String>,
    entries: Vec<Entry>,
}

impl List {
    fn own(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.owner == self.account)
    }
}

#[derive(Default)]
pub struct Waiting {
    list: Mutex<List>,
}

impl Waiting {
    pub fn view(&self) -> Vec<WaitingView> {
        lock(&self.list).own().map(|e| e.view.clone()).collect()
    }

    /// The launcher account signed in now; whether its list is another one.
    fn signed_in(&self, account: Option<String>) -> bool {
        let mut list = lock(&self.list);
        if list.account == account {
            return false;
        }
        let shown = list.own().count();
        list.account = account;
        shown + list.own().count() > 0
    }

    fn add(&self, request: NewWorld, mods: Vec<MissingMod>, now: Instant) -> LauncherResult<()> {
        let Some(instance_id) = request.instance() else {
            return Err(LauncherError::instance_not_found());
        };
        let mut list = lock(&self.list);
        let owner = list.account.clone();
        if list.own().count() >= MAX_WAITING {
            // One that stopped makes room before a new one is refused.
            let stopped = list
                .entries
                .iter()
                .position(|e| e.owner == owner && !e.busy && e.stopped());
            match stopped {
                Some(at) => drop(list.entries.remove(at)),
                None => return Err(Unbuilt::Missing(mods).into()),
            }
        }
        list.entries.push(Entry {
            owner,
            view: WaitingView {
                id: uuid::Uuid::new_v4().to_string(),
                name: request.name().trim().to_owned(),
                instance_id,
                mods,
                blocked: false,
                slow: false,
                failed: None,
            },
            request,
            since: now,
            next: now + LOOK_AGAIN,
            busy: false,
        });
        Ok(())
    }

    /// The installation of a world that stopped and its mods to pass to friends, now
    /// marked as being passed.
    pub(super) fn pass(&self, id: &str) -> Option<(InstanceId, Vec<super::pass::Meant>)> {
        let mut list = lock(&self.list);
        let List { account, entries } = &mut *list;
        let entry = entries
            .iter_mut()
            .find(|e| e.view.id == id && e.owner == *account && !e.busy)?;
        if entry.view.failed.is_some() {
            return None;
        }
        let names = super::pass::start(&mut entry.view.mods)?;
        entry.busy = true;
        Some((entry.view.instance_id, names))
    }

    /// What became of the mods passed; a world still on its way is looked at right now.
    pub(super) fn passed(&self, id: &str, files: &[super::pass::Meant], done: &super::pass::Done) {
        self.change(id, |e| {
            e.busy = false;
            super::pass::finish(&mut e.view.mods, files, done);
            e.since = Instant::now();
            e.next = e.since;
        });
    }

    fn remove(&self, id: &str) {
        lock(&self.list).entries.retain(|e| e.view.id != id);
    }

    /// Whether the world is still to be made: not called off, and its player signed in.
    fn wanted(&self, id: &str) -> bool {
        lock(&self.list).own().any(|e| e.view.id == id)
    }

    /// The worlds due another look, now marked as looked at.
    fn due(&self, now: Instant) -> Vec<(String, NewWorld, Vec<MissingMod>)> {
        let mut list = lock(&self.list);
        let List { account, entries } = &mut *list;
        entries
            .iter_mut()
            .filter(|e| e.owner == *account)
            .filter(|e| !e.busy && now >= e.next && !e.stopped())
            .map(|e| {
                e.busy = true;
                (e.view.id.clone(), e.request.clone(), e.view.mods.clone())
            })
            .collect()
    }

    /// Keeps what a look at the mods found; whether the world is to be made now, `None` when
    /// it was called off meanwhile. One whose player signed out during the look waits on.
    fn looked(
        &self,
        id: &str,
        mods: Vec<MissingMod>,
        harmful: Option<LauncherError>,
        now: Instant,
    ) -> Option<bool> {
        let mut list = lock(&self.list);
        let List { account, entries } = &mut *list;
        let entry = entries.iter_mut().find(|e| e.view.id == id)?;
        entry.busy = harmful.is_none()
            && entry.owner == *account
            && mods.iter().all(|m| m.state == MissingState::Ready);
        entry.looked(mods, now);
        entry.view.failed = harmful;
        Some(entry.busy)
    }

    /// Changes one that still waits; false when it was called off meanwhile.
    fn change(&self, id: &str, how: impl FnOnce(&mut Entry)) -> bool {
        let mut list = lock(&self.list);
        let Some(entry) = list.entries.iter_mut().find(|e| e.view.id == id) else {
            return false;
        };
        how(entry);
        true
    }
}

/// The launcher account signed in now.
pub(super) fn account_of(state: &AppState) -> Option<String> {
    state.accounts_file().launcher_account.map(|a| a.id)
}

/// Whether the installation is only in use now: the world is made once it is free.
fn in_use(error: &LauncherError) -> bool {
    matches!(error.code, ErrorCode::InstanceBusy | ErrorCode::AppBusy)
}

impl Worlds {
    /// Makes the world, or keeps it waiting (`None`) when the catalog lacks some of its mods.
    pub async fn make(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        request: NewWorld,
    ) -> LauncherResult<Option<Room>> {
        let asked = account_of(state);
        let wanted = || account_of(state) == asked;
        match self.make_now(state, mods, request.clone(), &wanted).await {
            Ok(room) => Ok(Some(room)),
            Err(Unbuilt::Missing(_)) if !wanted() => Err(super::app::called_off()),
            Err(Unbuilt::Missing(missing)) => {
                self.account_now(state);
                self.waiting.add(request, missing, Instant::now())?;
                self.tell();
                Ok(None)
            }
            Err(Unbuilt::Failed(error)) => Err(error),
        }
    }

    async fn make_now(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        request: NewWorld,
        wanted: &(dyn Fn() -> bool + Sync),
    ) -> Result<Room, Unbuilt> {
        match request {
            NewWorld::Create {
                name,
                description,
                minecraft,
                settings,
                from,
            } => {
                self.create(
                    state,
                    mods,
                    &name,
                    &description,
                    &minecraft,
                    settings,
                    from,
                    wanted,
                )
                .await
            }
            NewWorld::Import {
                instance,
                save,
                name,
                description,
            } => {
                self.import(state, mods, instance, save, name, &description, wanted)
                    .await
            }
        }
    }

    /// Calls a waiting world off, or puts away one that was not made.
    pub fn forget_waiting(&self, id: &str) {
        self.waiting.remove(id);
        self.tell();
    }

    /// The list follows the launcher account: a world waits on, unseen, for the player who
    /// asked for it.
    pub fn account_now(&self, state: &AppState) {
        if self.waiting.signed_in(account_of(state)) {
            self.tell();
        }
    }

    /// Whether a waiting world is still to be made, by the account signed in at this moment
    /// and not by the one the list last heard of: another player may have just signed in.
    fn wanted_now(&self, state: &AppState, id: &str) -> bool {
        self.account_now(state);
        self.waiting.wanted(id)
    }

    /// Looks at the waiting worlds whose time has come, each on its own.
    pub(super) fn look_at_waiting<R: tauri::Runtime>(
        self: &Arc<Self>,
        app: &tauri::AppHandle<R>,
        mods: &Arc<crate::mods::Mods>,
    ) {
        {
            use tauri::Manager as _;
            self.account_now(&app.state::<AppState>());
        }
        for (id, request, missing) in self.waiting.due(Instant::now()) {
            let (worlds, app, mods) = (Arc::clone(self), app.clone(), Arc::clone(mods));
            tauri::async_runtime::spawn(async move {
                use tauri::Manager as _;
                let state = app.state::<AppState>();
                worlds.wait_on(&state, &mods, &id, request, missing).await;
            });
        }
    }

    async fn wait_on(
        &self,
        state: &AppState,
        mods: &crate::mods::Mods,
        id: &str,
        request: NewWorld,
        mut missing: Vec<MissingMod>,
    ) {
        let catalog = self.client.catalog(&mods.client).await;
        pack::look_again(&catalog, &mut missing).await;
        // One held back as harmful would stay "being checked" for ever.
        let harmful = pack::found_harmful(&missing, &*mods.harmful_best_effort(state).await);
        self.account_now(state);
        match self.waiting.looked(id, missing, harmful, Instant::now()) {
            // Called off while the catalog answered: nothing is made.
            None => return,
            Some(false) => {
                self.tell();
                return;
            }
            Some(true) => {}
        }
        let created = matches!(request, NewWorld::Create { .. });
        let wanted = || self.wanted_now(state, id);
        match self.make_now(state, mods, request, &wanted).await {
            Ok(room) => {
                // The dialog makes a world only once the EULA is accepted there.
                if let Some(world) = self.local_world_of(&room) {
                    let _ = self.accept_eula(world.id);
                }
                if created {
                    crate::stats::event(state, crate::stats::Area::World, "created");
                }
                self.waiting.remove(id);
            }
            Err(why) => {
                let here = wanted();
                self.waiting.change(id, |e| {
                    e.busy = false;
                    let now = Instant::now();
                    e.next = now + LOOK_AGAIN;
                    match why {
                        // The installation got other mods meanwhile.
                        Unbuilt::Missing(missing) => {
                            e.since = now;
                            e.looked(missing, now);
                            e.view.blocked = false;
                        }
                        Unbuilt::Failed(error) if in_use(&error) => e.view.blocked = true,
                        // Its player signed out, whatever that broke: it waits for them.
                        Unbuilt::Failed(error)
                            if !here || error.code == ErrorCode::OperationCancelled => {}
                        Unbuilt::Failed(error) => e.view.failed = Some(error),
                    }
                });
            }
        }
        self.tell();
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn request(name: &str) -> NewWorld {
        NewWorld::Create {
            name: name.to_owned(),
            description: String::new(),
            minecraft: "1.21.1".to_owned(),
            settings: WorldSettings::default(),
            from: Some(InstanceId::generate()),
        }
    }

    fn missing(state: MissingState) -> Vec<MissingMod> {
        vec![MissingMod::of("handmade.jar", state)]
    }

    #[test]
    fn a_waiting_world_is_looked_at_once_at_a_time() {
        let waiting = Waiting::default();
        let now = Instant::now();
        waiting
            .add(request(" Island "), missing(MissingState::Searching), now)
            .unwrap();
        assert_eq!(waiting.view()[0].name, "Island");
        assert!(waiting.due(now).is_empty(), "just looked at");
        let later = now + LOOK_AGAIN;
        assert_eq!(waiting.due(later).len(), 1);
        assert!(waiting.due(later).is_empty(), "a look runs");
    }

    #[test]
    fn one_whose_mod_is_nowhere_or_that_failed_waits_no_more() {
        let waiting = Waiting::default();
        let now = Instant::now();
        waiting
            .add(request("A"), missing(MissingState::NotFound), now)
            .unwrap();
        waiting
            .add(request("B"), missing(MissingState::Checking), now)
            .unwrap();
        let later = now + LOOK_AGAIN;
        let b = waiting.view()[1].id.clone();
        waiting.change(&b, |e| {
            e.view.failed = Some(LauncherError::instance_not_found());
        });
        assert!(waiting.due(later).is_empty());
        waiting.remove(&b);
        assert_eq!(waiting.view().len(), 1);
        assert!(!waiting.change(&b, |_| ()), "called off");
    }

    #[test]
    fn a_long_check_is_said_to_be_slow_and_asked_about_less_often() {
        let waiting = Waiting::default();
        let now = Instant::now();
        waiting
            .add(request("A"), missing(MissingState::Checking), now)
            .unwrap();
        let id = waiting.view()[0].id.clone();
        waiting.change(&id, |e| {
            e.looked(missing(MissingState::Checking), now + LOOK_AGAIN)
        });
        assert!(!waiting.view()[0].slow);
        let late = now + SLOW_AFTER;
        waiting.change(&id, |e| e.looked(missing(MissingState::Checking), late));
        assert!(waiting.view()[0].slow);
        assert!(waiting.due(late + LOOK_AGAIN).is_empty());
        assert_eq!(waiting.due(late + LOOK_AGAIN_SLOW).len(), 1);
        waiting.change(&id, |e| e.looked(missing(MissingState::Ready), late));
        assert!(!waiting.view()[0].slow, "its mods came");
    }

    #[test]
    fn a_mod_found_harmful_is_named() {
        let mods = missing(MissingState::Checking);
        let none = std::collections::HashSet::new();
        assert!(pack::found_harmful(&mods, &none).is_none());
        let harmful = std::iter::once("0".repeat(40)).collect();
        let error = pack::found_harmful(&mods, &harmful).unwrap();
        assert!(error.message.contains("handmade.jar"));
    }

    #[test]
    fn a_world_waits_for_its_own_player_only() {
        let waiting = Waiting::default();
        let now = Instant::now();
        let later = now + LOOK_AGAIN;
        waiting.signed_in(Some("a".to_owned()));
        waiting
            .add(request("A"), missing(MissingState::Checking), now)
            .unwrap();
        let id = waiting.view()[0].id.clone();
        assert!(waiting.wanted(&id));
        assert!(!waiting.signed_in(Some("a".to_owned())), "nothing changed");
        for other in [None, Some("b".to_owned())] {
            waiting.signed_in(other);
            assert!(waiting.view().is_empty());
            assert!(waiting.due(later).is_empty());
            assert!(!waiting.wanted(&id), "never made for another");
        }
        // Another player's own worlds are counted apart.
        for n in 0..MAX_WAITING {
            waiting
                .add(
                    request(&n.to_string()),
                    missing(MissingState::Searching),
                    now,
                )
                .unwrap();
        }
        assert!(waiting.signed_in(Some("a".to_owned())), "back");
        assert_eq!(waiting.view().len(), 1);
        assert_eq!(waiting.due(later).len(), 1);
        waiting.remove(&id);
        assert!(!waiting.wanted(&id), "called off while it is made");
    }

    #[test]
    fn a_world_whose_player_left_during_the_look_waits_on() {
        let waiting = Waiting::default();
        let now = Instant::now();
        waiting.signed_in(Some("a".to_owned()));
        waiting
            .add(request("A"), missing(MissingState::Checking), now)
            .unwrap();
        let id = waiting.view()[0].id.clone();
        let later = now + LOOK_AGAIN;
        let look = |mods, harmful| waiting.looked(&id, mods, harmful, later);
        assert_eq!(waiting.due(later).len(), 1);
        waiting.signed_in(None);
        assert_eq!(look(missing(MissingState::Ready), None), Some(false));
        waiting.signed_in(Some("a".to_owned()));
        assert_eq!(waiting.due(later + LOOK_AGAIN).len(), 1, "looked at again");
        assert_eq!(look(missing(MissingState::Checking), None), Some(false));
        assert_eq!(look(missing(MissingState::Ready), None), Some(true));
        let bad = Some(LauncherError::instance_not_found());
        assert_eq!(look(missing(MissingState::Ready), bad), Some(false));
        waiting.remove(&id);
        assert_eq!(look(missing(MissingState::Ready), None), None);
    }

    /// Before anyone told the list of the new sign-in.
    #[test]
    fn a_player_just_signed_in_never_gets_the_world_of_the_one_before() {
        use crate::storage::models::LauncherAccountRecord;

        struct NoToken;
        impl super::super::service::Token for NoToken {
            fn token(
                &self,
            ) -> crate::install::service::BoxFuture<
                '_,
                Result<crate::secrets::SecretString, super::super::service::Problem>,
            > {
                unreachable!("nothing is asked of the service")
            }
        }
        let dir = tempfile::tempdir().unwrap();
        let state = AppState::initialize(
            crate::storage::paths::DataRoot::new(dir.path().to_path_buf()),
            "test",
            crate::validation::MemoryPolicy::from_physical_bytes(16 << 30),
            Box::new(crate::state::NoopSink),
        );
        let sign_in = |id: &str| {
            let record = LauncherAccountRecord {
                id: id.to_owned(),
                nick: "Steve".to_owned(),
                email_verified: true,
            };
            state
                .update_accounts_file(Box::new(move |file| file.launcher_account = Some(record)))
                .unwrap();
        };
        let worlds = Worlds::new(
            "test",
            None,
            None,
            None,
            Arc::new(NoToken),
            Box::new(|_| {}),
        )
        .unwrap();
        sign_in("a");
        worlds.account_now(&state);
        worlds
            .waiting
            .add(
                request("A"),
                missing(MissingState::Checking),
                Instant::now(),
            )
            .unwrap();
        let id = worlds.waiting.view()[0].id.clone();
        assert!(worlds.wanted_now(&state, &id));
        sign_in("b");
        assert!(!worlds.wanted_now(&state, &id));
        assert!(worlds.waiting.view().is_empty());
        sign_in("a");
        assert!(worlds.wanted_now(&state, &id), "goes on for its owner");
    }

    #[test]
    fn past_the_bound_only_a_stopped_one_makes_room() {
        let waiting = Waiting::default();
        let now = Instant::now();
        for n in 0..MAX_WAITING {
            waiting
                .add(
                    request(&n.to_string()),
                    missing(MissingState::Searching),
                    now,
                )
                .unwrap();
        }
        let refused = waiting
            .add(request("more"), missing(MissingState::Searching), now)
            .unwrap_err();
        assert!(refused.message.contains("handmade.jar"));
        let first = waiting.view()[0].id.clone();
        waiting.change(&first, |e| e.view.mods = missing(MissingState::NotFound));
        waiting
            .add(request("more"), missing(MissingState::Searching), now)
            .unwrap();
        assert_eq!(waiting.view().len(), MAX_WAITING);
        assert!(waiting.view().iter().all(|w| w.id != first));
    }
}
