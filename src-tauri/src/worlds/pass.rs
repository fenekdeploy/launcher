//! "Pass the mod": a mod that is in no catalog, such as one the player made, goes
//! to friends together with the world. It is shared as the player's own file for friends
//! ([`own_file::share_as_is`], the same way a published pack's own mods go), and the
//! world's search then finds it by its hash like any other.

use tauri::{AppHandle, Manager as _, Runtime};

use super::app::Worlds;
use super::pack::{MissingMod, MissingState};
use crate::error::LauncherResult;
use crate::mods::own_file::{self, Shared, Uploaded};
use crate::state::AppState;

/// What became of each mod by its file name, in the order they were sent. One not named
/// here was not sent.
pub type Done = Vec<(String, Answer)>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    /// The catalog has it now, or checks it.
    Taken,
    /// The check of the file itself refused it.
    Refused,
    /// The catalog does not take it, for instance another build of a mod it has: friends
    /// have to install it themselves.
    NotTaken,
    /// Another file lies under its name now, and it was not sent: the installation is read
    /// anew.
    Replaced,
}

impl Answer {
    fn of(uploaded: &Uploaded) -> Self {
        match uploaded {
            Uploaded::New { .. }
            | Uploaded::Answered(Shared::Shared { .. } | Shared::InCatalog { .. }) => Self::Taken,
            Uploaded::Answered(Shared::Refused { code, .. }) if code == "refused_by_scanner" => {
                Self::Refused
            }
            Uploaded::Answered(Shared::Refused { .. }) => Self::NotTaken,
        }
    }
}

/// A file to pass: its name, and the hash of what the player was asked about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Meant {
    pub name: String,
    pub sha256: String,
}

/// Marks the mods that can be passed as being checked: these files, `None` without any.
pub(super) fn start(mods: &mut [MissingMod]) -> Option<Vec<Meant>> {
    let files: Vec<Meant> = mods
        .iter_mut()
        .filter(|m| m.to_pass())
        .map(|m| {
            m.passed = true;
            m.state = MissingState::Checking;
            Meant {
                name: m.name.clone(),
                sha256: m.sha256.clone(),
            }
        })
        .collect();
    (!files.is_empty()).then_some(files)
}

/// Puts down what became of the `files` of one pass; those that were not sent can be passed
/// again. A file read anew meanwhile, as not found, takes its answer too.
pub(super) fn finish(mods: &mut [MissingMod], files: &[Meant], done: &Done) {
    let sent = |m: &MissingMod| {
        files
            .iter()
            .any(|f| f.name == m.name && f.sha256 == m.sha256)
    };
    for one in mods.iter_mut().filter(|m| {
        m.passed && matches!(m.state, MissingState::Checking | MissingState::NotFound) && sent(m)
    }) {
        match done.iter().find(|(name, _)| *name == one.name) {
            Some((_, Answer::Taken)) => one.state = MissingState::Checking,
            Some((_, Answer::Refused)) => one.state = MissingState::Refused,
            Some((_, Answer::NotTaken)) => one.state = MissingState::NotFound,
            // Nothing holds the world by the old file: its next step reads the mods anew.
            Some((_, Answer::Replaced)) => {
                one.state = MissingState::Ready;
                one.passed = false;
            }
            None => {
                one.state = MissingState::NotFound;
                one.passed = false;
            }
        }
    }
}

impl Worlds {
    /// Passes the mods nobody has to friends: those of the waiting world `waiting`, or of
    /// the game that runs now.
    pub async fn pass_mods<R: Runtime>(
        &self,
        app: &AppHandle<R>,
        mods: &crate::mods::Mods,
        waiting: Option<&str>,
    ) -> LauncherResult<()> {
        crate::mods::online(&app.state::<AppState>())?;
        let to_send = match waiting {
            Some(id) => self
                .waiting
                .pass(id)
                .map(|(instance, files)| (None, instance, files)),
            None => self
                .solo
                .pass()
                .map(|(run, instance, files)| (Some(run), instance, files)),
        };
        // Pressed twice, or they came meanwhile: nothing is left to send.
        let Some((run, instance, files)) = to_send else {
            return Ok(());
        };
        self.tell();
        let mut done = Done::new();
        let sent = send(app, mods, instance, &files, &mut done).await;
        match (run, waiting) {
            (Some(run), _) => self.solo.passed(&run, &files, &done),
            (None, Some(id)) => self.waiting.passed(id, &files, &done),
            (None, None) => {}
        }
        self.tell();
        sent
    }
}

async fn send<R: Runtime>(
    app: &AppHandle<R>,
    mods: &crate::mods::Mods,
    instance: crate::storage::paths::InstanceId,
    files: &[Meant],
    done: &mut Done,
) -> LauncherResult<()> {
    let state = app.state::<AppState>();
    let (root, file) = crate::mods::content::instance_of(&state, instance)?;
    // The files go under the account signed in when they were asked for: one shared for
    // friends under another account is no use to this one's world.
    let asked = super::waiting::account_of(&state);
    let from = own_file::For {
        dir: root.instance_dir(instance),
        game_dir: root.game_dir(instance),
        game: file.version_id.clone(),
        loader: file.loader.as_ref().map(|l| l.kind.as_str()),
    };
    let same_account = || super::waiting::account_of(&state) == asked;
    for Meant { name, sha256 } in files {
        let path = format!("mods/{name}");
        let shared = own_file::share_as_is(
            app,
            &mods.client,
            &from,
            &path,
            "friends",
            Some(sha256.as_str()),
            &same_account,
        )
        .await;
        let shared = match shared {
            // Those not sent can be passed again.
            Err(error) if error.code == crate::error::ErrorCode::OperationCancelled => break,
            shared => shared?.1,
        };
        let answer = shared.as_ref().map_or(Answer::Replaced, Answer::of);
        done.push((name.clone(), answer));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    fn lost(names: &[&str]) -> Vec<MissingMod> {
        names
            .iter()
            .map(|n| MissingMod::of(n, MissingState::NotFound))
            .collect()
    }

    fn names(files: Option<Vec<Meant>>) -> Vec<String> {
        files.unwrap().into_iter().map(|f| f.name).collect()
    }

    #[test]
    fn a_replaced_file_is_read_anew() {
        let mut mods = lost(&["a.jar"]);
        let files = start(&mut mods).unwrap();
        finish(
            &mut mods,
            &files,
            &vec![("a.jar".to_owned(), Answer::Replaced)],
        );
        assert_eq!(
            (mods[0].state, mods[0].passed),
            (MissingState::Ready, false)
        );
    }

    #[test]
    fn each_mod_is_passed_once_and_keeps_its_answer() {
        let mut mods = lost(&["a.jar", "b.jar", "c.jar", "d.jar"]);
        mods.push(MissingMod::of("ready.jar", MissingState::Ready));
        let files = start(&mut mods);
        assert_eq!(names(files.clone()), ["a.jar", "b.jar", "c.jar", "d.jar"]);
        assert!(mods[..4].iter().all(MissingMod::on_the_way));
        assert!(start(&mut mods).is_none(), "a second press sends nothing");
        // The line broke before the last one.
        finish(
            &mut mods,
            &files.unwrap(),
            &vec![
                ("a.jar".to_owned(), Answer::Taken),
                ("b.jar".to_owned(), Answer::Refused),
                ("c.jar".to_owned(), Answer::NotTaken),
            ],
        );
        let states: Vec<_> = mods.iter().map(|m| (m.state, m.to_pass())).collect();
        assert_eq!(
            states,
            [
                (MissingState::Checking, false),
                (MissingState::Refused, false),
                (MissingState::NotFound, false),
                (MissingState::NotFound, true),
                (MissingState::Ready, false),
            ]
        );
        assert_eq!(names(start(&mut mods)), ["d.jar"]);
    }

    #[test]
    fn a_new_look_at_the_same_file_keeps_what_was_done() {
        let mut before = lost(&["a.jar"]);
        let files = start(&mut before).unwrap();
        finish(
            &mut before,
            &files,
            &vec![("a.jar".to_owned(), Answer::Refused)],
        );
        let mut now = lost(&["a.jar"]);
        super::super::pack::remember(&before, &mut now);
        assert_eq!(now, before);
    }

    #[test]
    fn a_new_look_while_passing_still_takes_the_answer() {
        let mut before = lost(&["a.jar", "b.jar", "c.jar"]);
        let files = start(&mut before).unwrap();
        // The world is opened meanwhile: the installation is read anew, and a new read
        // never makes a file look checked by itself.
        let mut now = lost(&["a.jar", "b.jar", "c.jar"]);
        super::super::pack::remember(&before, &mut now);
        assert!(
            now.iter()
                .all(|m| m.state == MissingState::NotFound && m.passed)
        );
        finish(
            &mut now,
            &files,
            &vec![
                ("a.jar".to_owned(), Answer::Taken),
                ("b.jar".to_owned(), Answer::Replaced),
            ],
        );
        let states: Vec<_> = now.iter().map(|m| (m.state, m.to_pass())).collect();
        assert_eq!(
            states,
            [
                (MissingState::Checking, false),
                (MissingState::Ready, false),
                (MissingState::NotFound, true),
            ]
        );
    }

    #[test]
    fn a_file_the_catalog_lost_stays_not_found() {
        let mut before = lost(&["a.jar"]);
        let files = start(&mut before).unwrap();
        finish(
            &mut before,
            &files,
            &vec![("a.jar".to_owned(), Answer::Taken)],
        );
        // A later look finds it nowhere: that answer stays.
        let mut now = lost(&["a.jar"]);
        super::super::pack::remember(&before, &mut now);
        assert_eq!(
            (now[0].state, now[0].to_pass()),
            (MissingState::NotFound, false)
        );
    }

    #[test]
    fn only_the_scanner_says_the_check_refused_it() {
        let refused = |code: &str| {
            Uploaded::Answered(Shared::Refused {
                code: code.to_owned(),
                paths: Vec::new(),
            })
        };
        assert_eq!(Answer::of(&refused("refused_by_scanner")), Answer::Refused);
        assert_eq!(Answer::of(&refused("taken_id")), Answer::NotTaken);
        // Taken as a new version: no code is made, friends get it by the room.
        let new = Uploaded::New {
            project_id: "p".into(),
            version_id: "v".into(),
            checking: true,
        };
        assert_eq!(Answer::of(&new), Answer::Taken);
    }
}
