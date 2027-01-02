//! What an install will do, decided before anything is written.
//!
//! The plan is pure: the computer is described by [`Env`] and [`Folders`], so every
//! rule is tested on any system.

use crate::admin::{self, Access};
use crate::args::Args;
use crate::choices;
use crate::winpath::{self, PathProblem};

/// The NSIS package's own folder name under `%LOCALAPPDATA%` (Tauri's product name).
pub const PRODUCT_DIR: &str = "Fenek Launcher";
/// Added inside a chosen folder that already holds other things, so that removing
/// the launcher never touches them.
/// No space: old game versions, Forge installers and some mods stumble on one in the
/// game's paths.
pub const SUBFOLDER: &str = "FenekLauncher";
/// The launcher's own folder under `%LOCALAPPDATA%` (the launcher's
/// `location::OWN_FOLDER`): its default data, the pointer and the choices.
pub const OWN_FOLDER: &str = "FenekData";
/// The launcher's program in its folder.
pub const LAUNCHER_EXE: &str = "launcher.exe";

/// What the installer knows of this computer.
#[derive(Debug, Clone, Default)]
pub struct Env {
    /// `%LOCALAPPDATA%`.
    pub local_appdata: String,
    /// `%APPDATA%` (roaming).
    pub appdata: String,
    /// The Windows folder; nothing inside it is taken.
    pub windir: String,
    /// Folders that must not become the launcher's folder themselves (Program Files,
    /// the profile, Desktop, Documents, Downloads…): a folder of ours goes inside.
    pub shared: Vec<String>,
    /// The Program Files folders: a new folder directly there under another name gets
    /// the launcher's subfolder (`admin::may_prepare`).
    pub program_files: Vec<String>,
    /// Where the launcher is installed now, if it is.
    pub installed_dir: Option<String>,
    /// The player's own data folder under ProgramData, when Java can't take the path of
    /// the one in `%LOCALAPPDATA%` (`data_place::default_place`): the launcher picks the same.
    pub java_place: Option<String>,
}

/// What a folder holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FolderState {
    Missing,
    Empty,
    /// The launcher's program (`launcher.exe`).
    Program,
    /// The launcher's data (`settings.json` with `instances` or `compatibility.json`).
    LauncherData,
    /// Something else.
    Other,
}

/// Looks at folders on the computer.
pub trait Folders {
    fn state(&self, path: &str) -> FolderState;
    fn exists(&self, path: &str) -> bool;
    /// The folder's own path as Windows resolves it (short 8.3 names spelled out,
    /// links followed), normalized; for a folder not made yet, its nearest existing
    /// parent's so, and its own names after that. `None` if it cannot be resolved.
    fn real(&self, path: &str) -> Option<String>;
    /// Whether the player can make the folder (or write in it, when it exists), or
    /// an administrator would have to.
    fn access(&self, _path: &str) -> Access {
        Access::Own
    }
    /// A small file's text, if it is a plain one that can be read.
    fn text(&self, _path: &str) -> Option<String> {
        None
    }
}

/// The data folder a pointer file names (`location::Pointer`: a schema and a full
/// path), normalized; `None` for anything else.
pub fn pointer_path(text: &str) -> Option<String> {
    let v: serde_json::Value = serde_json::from_str(text).ok()?;
    v.get("schemaVersion")?.as_u64()?;
    winpath::normalize_up_to(v.get("path")?.as_str()?, crate::remove::MAX_PATH_LEN).ok()
}

/// Why the install cannot go ahead as asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlanError {
    Program(PathProblem),
    Data(PathProblem),
    /// The chosen program folder holds other things, and so does our folder in it.
    ProgramNotEmpty,
    /// The launcher is installed in another folder (moving it is not offered).
    InstalledElsewhere,
    /// The chosen data folder holds other things, and so does our folder in it.
    DataNotEmpty,
    /// The launcher already has its data: its place is changed in Settings → General.
    DataAlreadyThere,
    /// The program and the data would be one inside the other.
    Overlap,
}

/// What the install does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    pub program_dir: String,
    /// The data folder to point the launcher to, when it is not the default one.
    pub data_dir: Option<String>,
    /// Portable: `portable.txt` goes beside the program, and the data into
    /// its `launcher-data` folder; no pointer is written.
    pub portable: bool,
    /// `%LOCALAPPDATA%\FenekData`: the choices and the pointer go here.
    pub config_dir: String,
    pub start_menu: bool,
    pub desktop_icon: bool,
    /// Start with Windows, into the tray: the player's `Run` value now,
    /// and the launcher's own setting at its first start (the choices file).
    pub autostart: bool,
    /// The language chosen by the user, if any.
    pub language: Option<crate::ui::text::Lang>,
    /// The choices file's text, if anything was chosen.
    pub choices: Option<String>,
    pub run: bool,
    /// What the launcher opens at once (`fenek://version/<id>`, `look.rs`).
    pub open_link: Option<String>,
    /// The folders only an administrator can make (`admin`), program's first.
    pub admin: Vec<String>,
}

impl Plan {
    /// The language picked in the window after the install began: the launcher opens
    /// in it, and the plan's other choices stay.
    pub fn choose_language(&mut self, lang: crate::ui::text::Lang) {
        self.language = Some(lang);
        if let Some(new) = choices::choices_json(Some(lang.tag()), false, false, None, None, None) {
            self.choices = Some(choices::merge(self.choices.as_deref(), &new));
        }
    }
}

impl Env {
    pub fn default_program_dir(&self) -> String {
        winpath::join(&self.local_appdata, PRODUCT_DIR)
    }

    /// The launcher's own folder (`%LOCALAPPDATA%\FenekData`): its configuration, and the
    /// default data unless Java can't take its path.
    pub fn own_dir(&self) -> String {
        winpath::join(&self.local_appdata, OWN_FOLDER)
    }

    /// Where the launcher keeps games by default: its own folder, or the player's own one
    /// under ProgramData when Java can't take that path ([`Env::java_place`]).
    pub fn default_data_dir(&self) -> String {
        self.java_place.clone().unwrap_or_else(|| self.own_dir())
    }

    pub fn config_dir(&self) -> String {
        self.own_dir()
    }

    fn is_shared(&self, path: &str) -> bool {
        self.shared.iter().any(|s| winpath::same(s, path))
    }
}

const GIB: u64 = 1024 * 1024 * 1024;
/// Below this much free space on the default drive, the fast path looks elsewhere.
pub const LOW_SPACE: u64 = 10 * GIB;
/// How much more free space another drive needs to be worth the games' move.
pub const ROOMIER_BY: u64 = 20 * GIB;

/// The drive the games go on instead of the default one (its letter and free bytes),
/// when the default drive has less than [`LOW_SPACE`] free: of the other drives that
/// suit the games (`others`: fixed, not removable, network or cloud), the one with the
/// most free space, if it has at least [`ROOMIER_BY`] more.
pub fn roomier_drive(default: (char, u64), others: &[(char, u64)]) -> Option<(char, u64)> {
    if default.1 >= LOW_SPACE {
        return None;
    }
    others
        .iter()
        .filter(|(letter, _)| !letter.eq_ignore_ascii_case(&default.0))
        .filter(|(_, free)| *free >= default.1.saturating_add(ROOMIER_BY))
        .max_by_key(|(_, free)| *free)
        .copied()
}

/// A folder the player typed: a drive root means our folder on that drive.
fn chosen(input: &str, wrap: fn(PathProblem) -> PlanError) -> Result<String, PlanError> {
    match winpath::normalize(input) {
        Ok(path) => Ok(path),
        Err(PathProblem::DriveRoot) => {
            let root = input.trim().replace('/', "\\");
            winpath::normalize(&winpath::join(&root[..2], SUBFOLDER)).map_err(wrap)
        }
        Err(problem) => Err(wrap(problem)),
    }
}

/// Whether `dir`, as written or as Windows resolves it (8.3 names, links), is inside
/// Windows' folder.
fn in_windows(env: &Env, dir: &str, folders: &dyn Folders) -> bool {
    let windows = [Some(env.windir.clone()), folders.real(&env.windir)];
    let forms = [Some(dir.to_owned()), folders.real(dir)];
    windows
        .iter()
        .flatten()
        .any(|w| forms.iter().flatten().any(|f| winpath::within(f, w)))
}

/// Whether a folder is a shared one itself, as typed or where its links lead.
fn is_shared(env: &Env, dir: &str, folders: &dyn Folders) -> bool {
    env.is_shared(dir) || folders.real(dir).is_some_and(|r| env.is_shared(&r))
}

/// Whether a folder of ours would go in its place: a shared folder itself, or a new
/// folder directly in Program Files under a name that is not the launcher's (only our
/// own names are made there for the player, `admin::may_prepare`).
fn goes_inside(env: &Env, dir: &str, folders: &dyn Folders) -> bool {
    let new_in_program_files = |d: &str| {
        d.rsplit_once('\\').is_some_and(|(parent, name)| {
            env.program_files.iter().any(|p| winpath::same(p, parent)) && !admin::own_name(name)
        })
    };
    is_shared(env, dir, folders)
        || folders.state(dir) == FolderState::Missing
            && (new_in_program_files(dir)
                || folders.real(dir).is_some_and(|r| new_in_program_files(&r)))
}

fn program_dir(args: &Args, env: &Env, folders: &dyn Folders) -> Result<String, PlanError> {
    // The registry's word is the player's own to change: a folder of Windows, a shared
    // folder itself or one holding it is never taken as the launcher's.
    let installed = env
        .installed_dir
        .as_deref()
        .and_then(|d| winpath::normalize(d).ok())
        .filter(|d| {
            let forms = [Some(d.clone()), folders.real(d)];
            !in_windows(env, d, folders)
                && !env
                    .shared
                    .iter()
                    .chain([&env.local_appdata])
                    .any(|s| forms.iter().flatten().any(|f| winpath::within(s, f)))
        });
    let Some(asked) = &args.dir else {
        return match installed {
            Some(dir) => Ok(dir),
            None => winpath::normalize(&env.default_program_dir()).map_err(PlanError::Program),
        };
    };
    let mut dir = chosen(asked, PlanError::Program)?;
    if in_windows(env, &dir, folders) {
        return Err(PlanError::Program(PathProblem::SystemFolder));
    }
    let usable = |s: FolderState| {
        matches!(
            s,
            FolderState::Missing | FolderState::Empty | FolderState::Program
        )
    };
    if goes_inside(env, &dir, folders) || !usable(folders.state(&dir)) {
        dir = winpath::normalize(&winpath::join(&dir, SUBFOLDER)).map_err(PlanError::Program)?;
        if !usable(folders.state(&dir)) {
            return Err(PlanError::ProgramNotEmpty);
        }
        // The subfolder may be a link of its own.
        if in_windows(env, &dir, folders) {
            return Err(PlanError::Program(PathProblem::SystemFolder));
        }
    }
    if let Some(installed) = installed
        && !winpath::same(&installed, &dir)
    {
        return Err(PlanError::InstalledElsewhere);
    }
    Ok(dir)
}

/// Whether Java can't take `dir`'s path: games would not start from there.
fn java_cannot(dir: &str) -> bool {
    data_place::java_text_problem(dir, data_place::ansi_holds).is_some()
}

fn data_dir(
    args: &Args,
    env: &Env,
    program: &str,
    portable: bool,
    folders: &dyn Folders,
) -> Result<Option<String>, PlanError> {
    let default = env.default_data_dir();
    let apart = |dir: &str| !(winpath::within(dir, program) || winpath::within(program, dir));
    let Some(asked) = &args.data_dir else {
        // The default folder, unless the data goes beside the program.
        return if portable || apart(&default) {
            Ok(None)
        } else {
            Err(PlanError::Overlap)
        };
    };
    let mut dir = chosen(asked, PlanError::Data)?;
    if java_cannot(&dir) {
        return Err(PlanError::Data(PathProblem::JavaLetters));
    }
    if in_windows(env, &dir, folders) {
        return Err(PlanError::Data(PathProblem::SystemFolder));
    }
    if winpath::same(&dir, &default) {
        // No pointer for the default folder, but never the program's own either.
        return if apart(&dir) {
            Ok(None)
        } else {
            Err(PlanError::Overlap)
        };
    }
    let usable = |s: FolderState| {
        matches!(
            s,
            FolderState::Missing | FolderState::Empty | FolderState::LauncherData
        )
    };
    if goes_inside(env, &dir, folders) || !usable(folders.state(&dir)) {
        dir = winpath::normalize(&winpath::join(&dir, SUBFOLDER)).map_err(PlanError::Data)?;
        if !usable(folders.state(&dir)) {
            return Err(PlanError::DataNotEmpty);
        }
        if in_windows(env, &dir, folders) {
            return Err(PlanError::Data(PathProblem::SystemFolder));
        }
    }
    // The launcher has its data already: its place is changed in its Settings. A
    // pointer to this very folder is an earlier try's (one stopped after writing it),
    // and the try goes on.
    let pointer = winpath::join(&env.config_dir(), choices::POINTER_FILE);
    let ours = folders
        .text(&pointer)
        .as_deref()
        .and_then(pointer_path)
        .is_some_and(|p| winpath::same(&p, &dir));
    if (folders.exists(&pointer) && !ours) || folders.state(&default) == FolderState::LauncherData {
        return Err(PlanError::DataAlreadyThere);
    }
    if !apart(&dir) {
        return Err(PlanError::Overlap);
    }
    Ok(Some(dir))
}

/// Portable from now on: refused while the launcher keeps games elsewhere already
/// (they would stay behind). A launcher that is portable already stays so, asked or
/// not: its choices go beside it, where it reads them.
fn portable(
    args: &Args,
    env: &Env,
    program: &str,
    folders: &dyn Folders,
) -> Result<bool, PlanError> {
    if folders.exists(&winpath::join(program, crate::remove::PORTABLE_MARKER)) {
        // Its games are beside it: another data folder is not taken.
        return if args.data_dir.is_some() {
            Err(PlanError::DataAlreadyThere)
        } else {
            Ok(true)
        };
    }
    if !args.portable {
        return Ok(false);
    }
    if java_cannot(&winpath::join(program, crate::remove::PORTABLE_DATA)) {
        return Err(PlanError::Data(PathProblem::JavaLetters));
    }
    let pointer = winpath::join(&env.config_dir(), choices::POINTER_FILE);
    if folders.exists(&pointer)
        || folders.state(&env.default_data_dir()) == FolderState::LauncherData
    {
        return Err(PlanError::DataAlreadyThere);
    }
    Ok(true)
}

/// Decides the install from the command line (or the window's choices).
pub fn plan(args: &Args, env: &Env, folders: &dyn Folders) -> Result<Plan, PlanError> {
    let program = program_dir(args, env, folders)?;
    let portable = portable(args, env, &program, folders)?;
    let data = data_dir(args, env, &program, portable, folders)?;
    let mut admin = Vec::new();
    for (dir, is_data) in std::iter::once((&program, false)).chain(data.iter().map(|d| (d, true))) {
        match folders.access(dir) {
            Access::Own => {}
            Access::Admin => admin.push(dir.clone()),
            Access::Locked if is_data => return Err(PlanError::Data(PathProblem::Locked)),
            Access::Locked => return Err(PlanError::Program(PathProblem::Locked)),
        }
    }
    Ok(Plan {
        admin,
        data_dir: data,
        portable,
        config_dir: env.config_dir(),
        start_menu: args.shortcuts,
        desktop_icon: args.desktop_icon,
        autostart: args.autostart,
        language: args.language.and_then(crate::ui::text::Lang::from_tag),
        choices: choices::choices_json(
            args.language,
            args.no_stats,
            args.autostart,
            args.creator.as_deref(),
            args.link.as_deref(),
            args.invite.as_deref(),
        ),
        run: args.run || !args.silent,
        open_link: args.look.as_ref().and_then(crate::look::Look::link),
        program_dir: program,
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[derive(Default)]
    struct Disk(HashMap<String, FolderState>, HashMap<String, String>);

    impl Disk {
        fn with(mut self, path: &str, state: FolderState) -> Self {
            self.0.insert(path.to_lowercase(), state);
            self
        }

        fn file(mut self, path: &str, text: &str) -> Self {
            self.1.insert(path.to_lowercase(), text.to_owned());
            self.with(path, FolderState::Other)
        }
    }

    /// Folders only an administrator can make: everything under `C:\Program Files`.
    struct Locked(Disk);

    impl Folders for Locked {
        fn state(&self, path: &str) -> FolderState {
            self.0.state(path)
        }
        fn exists(&self, path: &str) -> bool {
            self.0.exists(path)
        }
        fn real(&self, path: &str) -> Option<String> {
            self.0.real(path)
        }
        fn access(&self, path: &str) -> Access {
            if path.to_lowercase().starts_with(r"d:\locked") {
                Access::Locked
            } else if path.to_lowercase().starts_with(r"c:\program files") {
                Access::Admin
            } else {
                Access::Own
            }
        }
    }

    #[test]
    fn folders_only_an_administrator_makes_are_listed_program_first() {
        let locked = Locked(Disk::default().with(r"C:\Program Files", FolderState::Other));
        let p = plan(&args(Some(r"C:\Program Files"), None), &env(), &locked).unwrap();
        assert_eq!(p.admin, vec![r"C:\Program Files\FenekLauncher".to_owned()]);
        let p = plan(
            &args(
                Some(r"C:\Program Files\FenekLauncher"),
                Some(r"C:\Program Files\Games"),
            ),
            &env(),
            &locked,
        )
        .unwrap();
        assert_eq!(
            p.admin,
            vec![
                r"C:\Program Files\FenekLauncher".to_owned(),
                r"C:\Program Files\Games\FenekLauncher".to_owned()
            ]
        );
        // A new folder there under another name gets the launcher's subfolder; one
        // already there is taken as it is (its own rights decide).
        let p = plan(
            &args(Some(r"C:\Program Files\Tool2"), None),
            &env(),
            &locked,
        )
        .unwrap();
        assert_eq!(p.program_dir, r"C:\Program Files\Tool2\FenekLauncher");
        assert_eq!(p.admin, vec![p.program_dir.clone()]);
        let p = plan(
            &args(Some(r"C:\Program Files\fenek launcher"), None),
            &env(),
            &locked,
        )
        .unwrap();
        assert_eq!(p.program_dir, r"C:\Program Files\fenek launcher");
        let there = Locked(Disk::default().with(r"C:\Program Files\Tool2", FolderState::Empty));
        let p = plan(&args(Some(r"C:\Program Files\Tool2"), None), &env(), &there).unwrap();
        assert_eq!(p.program_dir, r"C:\Program Files\Tool2");
        assert!(
            plan(&Args::default(), &env(), &locked)
                .unwrap()
                .admin
                .is_empty()
        );
        assert_eq!(
            plan(&args(Some(r"D:\Locked\L"), None), &env(), &locked),
            Err(PlanError::Program(PathProblem::Locked))
        );
        assert_eq!(
            plan(&args(None, Some(r"D:\Locked\G")), &env(), &locked),
            Err(PlanError::Data(PathProblem::Locked))
        );
    }

    impl Folders for Disk {
        fn state(&self, path: &str) -> FolderState {
            self.0
                .get(&path.to_lowercase())
                .copied()
                .unwrap_or(FolderState::Missing)
        }
        fn text(&self, path: &str) -> Option<String> {
            self.1.get(&path.to_lowercase()).cloned()
        }
        fn exists(&self, path: &str) -> bool {
            self.0.contains_key(&path.to_lowercase())
        }
        fn real(&self, path: &str) -> Option<String> {
            self.exists(path).then(|| path.to_owned())
        }
    }

    fn env() -> Env {
        Env {
            local_appdata: r"C:\Users\Alex\AppData\Local".into(),
            appdata: r"C:\Users\Alex\AppData\Roaming".into(),
            windir: r"C:\Windows".into(),
            shared: vec![
                r"C:\Program Files".into(),
                r"C:\Users\Alex".into(),
                r"C:\Users\Alex\Desktop".into(),
            ],
            program_files: vec![r"C:\Program Files".into()],
            installed_dir: None,
            java_place: None,
        }
    }

    #[test]
    fn a_user_folder_java_cannot_take_keeps_the_data_in_programdata() {
        let place = r"C:\ProgramData\FenekData-0123456789abcdef";
        let env = Env {
            local_appdata: r"C:\Users\Cool!Kid\AppData\Local".into(),
            java_place: Some(place.into()),
            ..env()
        };
        assert_eq!(env.default_data_dir(), place);
        assert_eq!(
            env.config_dir(),
            r"C:\Users\Cool!Kid\AppData\Local\FenekData"
        );
        // The default needs no pointer: the launcher picks the same folder itself.
        let plan = plan(&Args::default(), &env, &Disk::default()).unwrap();
        assert_eq!(plan.data_dir, None);
        // A chosen folder or portable data Java can't take is refused.
        assert!(matches!(
            plan_of(&args(None, Some(r"D:\Games!"))),
            Err(PlanError::Data(PathProblem::JavaLetters))
        ));
        let portable = Args {
            dir: Some(r"D:\Fun!\Fenek".into()),
            portable: true,
            ..Args::default()
        };
        assert!(matches!(
            plan_of(&portable),
            Err(PlanError::Data(PathProblem::JavaLetters))
        ));
    }

    fn plan_of(a: &Args) -> Result<Plan, PlanError> {
        plan(a, &env(), &Disk::default())
    }

    fn args(dir: Option<&str>, data: Option<&str>) -> Args {
        Args {
            dir: dir.map(Into::into),
            data_dir: data.map(Into::into),
            ..Args::default()
        }
    }

    #[test]
    fn defaults_match_the_nsis_package() {
        let plan = plan(&Args::default(), &env(), &Disk::default()).unwrap();
        assert_eq!(
            plan.program_dir,
            r"C:\Users\Alex\AppData\Local\Fenek Launcher"
        );
        assert_eq!(plan.data_dir, None);
        assert_eq!(plan.config_dir, r"C:\Users\Alex\AppData\Local\FenekData");
        assert!(plan.start_menu && plan.desktop_icon && plan.run);
        assert_eq!(plan.choices, None);
    }

    #[test]
    fn a_silent_install_does_not_open_the_launcher_unless_asked() {
        let quiet = Args {
            silent: true,
            ..Args::default()
        };
        assert!(!plan(&quiet, &env(), &Disk::default()).unwrap().run);
        let run = Args {
            silent: true,
            run: true,
            ..Args::default()
        };
        assert!(plan(&run, &env(), &Disk::default()).unwrap().run);
    }

    #[test]
    fn choices_go_into_the_plan() {
        let a = Args {
            no_stats: true,
            language: Some("ru"),
            ..Args::default()
        };
        let plan = plan(&a, &env(), &Disk::default()).unwrap();
        assert_eq!(
            plan.choices.unwrap(),
            r#"{"language":"ru","schemaVersion":1,"stats":false}"#
        );
        let start = Args {
            autostart: true,
            ..Args::default()
        };
        let plan = super::plan(&start, &env(), &Disk::default()).unwrap();
        assert!(plan.autostart);
        assert_eq!(
            plan.choices.unwrap(),
            r#"{"autostart":true,"schemaVersion":1}"#
        );
        let default = super::plan(&Args::default(), &env(), &Disk::default()).unwrap();
        assert!(!default.autostart, "off unless the player asks");
    }

    #[test]
    fn a_language_picked_during_the_install_replaces_only_the_language() {
        use crate::ui::text::Lang;
        let a = Args {
            no_stats: true,
            autostart: true,
            language: Some("ru"),
            creator: Some("abc2345".into()),
            link: Some("tt2".into()),
            ..Args::default()
        };
        let mut chosen = plan(&a, &env(), &Disk::default()).unwrap();
        chosen.choose_language(Lang::Ar);
        assert_eq!(chosen.language, Some(Lang::Ar));
        let v: serde_json::Value = serde_json::from_str(&chosen.choices.unwrap()).unwrap();
        assert_eq!(
            v,
            serde_json::json!({
                "schemaVersion": 1,
                "language": "ar",
                "stats": false,
                "autostart": true,
                "creator": "abc2345",
                "link": "tt2",
            })
        );
        // Nothing chosen before the install began.
        let mut plain = plan(&Args::default(), &env(), &Disk::default()).unwrap();
        plain.choose_language(Lang::Ru);
        assert_eq!(
            plain.choices.unwrap(),
            r#"{"language":"ru","schemaVersion":1}"#
        );
    }

    #[test]
    fn a_folder_with_other_things_gets_our_folder_inside() {
        let disk = Disk::default().with(r"D:\Apps", FolderState::Other);
        let p = plan(&args(Some(r"D:\Apps"), None), &env(), &disk).unwrap();
        assert_eq!(p.program_dir, r"D:\Apps\FenekLauncher");
        let p = plan(
            &args(Some(r"C:\Program Files"), None),
            &env(),
            &Disk::default(),
        )
        .unwrap();
        assert_eq!(
            p.program_dir, r"C:\Program Files\FenekLauncher",
            "shared folders always"
        );
        let p = plan(&args(Some(r"D:\"), None), &env(), &Disk::default()).unwrap();
        assert_eq!(p.program_dir, r"D:\FenekLauncher", "a drive root");
        let p = plan(
            &args(Some(r"D:\Empty"), None),
            &env(),
            &Disk::default().with(r"D:\Empty", FolderState::Empty),
        )
        .unwrap();
        assert_eq!(p.program_dir, r"D:\Empty");
        let full = Disk::default()
            .with(r"D:\Apps", FolderState::Other)
            .with(r"D:\Apps\FenekLauncher", FolderState::Other);
        assert_eq!(
            plan(&args(Some(r"D:\Apps"), None), &env(), &full),
            Err(PlanError::ProgramNotEmpty)
        );
    }

    #[test]
    fn windows_folders_and_bad_paths_are_refused() {
        assert_eq!(
            plan(
                &args(Some(r"C:\Windows\System32\x"), None),
                &env(),
                &Disk::default()
            ),
            Err(PlanError::Program(PathProblem::SystemFolder))
        );
        assert_eq!(
            plan(
                &args(Some(r"\\server\share"), None),
                &env(),
                &Disk::default()
            ),
            Err(PlanError::Program(PathProblem::Network))
        );
        assert_eq!(
            plan(
                &args(None, Some(r"C:\Windows\Temp\g")),
                &env(),
                &Disk::default()
            ),
            Err(PlanError::Data(PathProblem::SystemFolder))
        );
    }

    /// A folder whose real path is another (an 8.3 name, a junction).
    struct Aliased(Disk, &'static str, &'static str);

    impl Folders for Aliased {
        fn state(&self, path: &str) -> FolderState {
            self.0.state(path)
        }
        fn exists(&self, path: &str) -> bool {
            self.0.exists(path)
        }
        fn real(&self, path: &str) -> Option<String> {
            if path.eq_ignore_ascii_case(self.1) {
                Some(self.2.to_owned())
            } else {
                self.0.real(path)
            }
        }
    }

    #[test]
    fn the_registrys_folder_is_never_windows_or_a_shared_one() {
        let default = plan(&Args::default(), &env(), &Disk::default())
            .unwrap()
            .program_dir;
        for bad in [
            r"C:\Windows\System32",
            r"C:\Program Files",
            r"C:\Users\Alex",
            r"C:\",
        ] {
            let mut e = env();
            e.installed_dir = Some(bad.into());
            assert_eq!(
                plan(&Args::default(), &e, &Disk::default())
                    .unwrap()
                    .program_dir,
                default,
                "{bad}"
            );
        }
        // Another spelling of Windows' folder: as Windows resolves it.
        let mut e = env();
        e.installed_dir = Some(r"D:\junction\sub".into());
        let disk = Aliased(Disk::default(), r"D:\junction\sub", r"C:\Windows\System32");
        assert_eq!(
            plan(&Args::default(), &e, &disk).unwrap().program_dir,
            default
        );
        assert_eq!(
            plan(&args(Some(r"D:\junction\sub"), None), &env(), &disk),
            Err(PlanError::Program(PathProblem::SystemFolder))
        );
        // A link to a shared folder is no more the launcher's than the folder itself.
        let mut e = env();
        e.installed_dir = Some(r"D:\to-home".into());
        let disk = Aliased(Disk::default(), r"D:\to-home", r"C:\Users\Alex");
        assert_eq!(
            plan(&Args::default(), &e, &disk).unwrap().program_dir,
            default
        );
    }

    #[test]
    fn a_games_folder_or_a_subfolder_through_a_link_is_never_windows_or_shared() {
        // The games' folder typed as a link into Windows.
        let disk = Aliased(Disk::default(), r"D:\junction\sub", r"C:\Windows\System32");
        assert_eq!(
            plan(&args(None, Some(r"D:\junction\sub")), &env(), &disk),
            Err(PlanError::Data(PathProblem::SystemFolder))
        );
        // A link to a shared folder takes our subfolder, as the shared folder would.
        let disk = Aliased(Disk::default(), r"D:\to-home", r"C:\Users\Alex");
        assert_eq!(
            plan(&args(Some(r"D:\to-home"), None), &env(), &disk)
                .unwrap()
                .program_dir,
            r"D:\to-home\FenekLauncher"
        );
        // The subfolder of a shared folder, itself a link into Windows.
        let disk = Aliased(
            Disk::default(),
            r"C:\Users\Alex\Desktop\FenekLauncher",
            r"C:\Windows\Temp",
        );
        assert_eq!(
            plan(&args(Some(r"C:\Users\Alex\Desktop"), None), &env(), &disk),
            Err(PlanError::Program(PathProblem::SystemFolder))
        );
        assert_eq!(
            plan(&args(None, Some(r"C:\Users\Alex\Desktop")), &env(), &disk),
            Err(PlanError::Data(PathProblem::SystemFolder))
        );
    }

    #[test]
    fn an_installed_launcher_stays_where_it_is() {
        let mut e = env();
        e.installed_dir = Some(r"D:\Old\Launcher".into());
        assert_eq!(
            plan(&Args::default(), &e, &Disk::default())
                .unwrap()
                .program_dir,
            r"D:\Old\Launcher"
        );
        let disk = Disk::default().with(r"D:\Old\Launcher", FolderState::Program);
        assert_eq!(
            plan(&args(Some(r"d:\old\launcher"), None), &e, &disk)
                .unwrap()
                .program_dir,
            r"D:\old\launcher"
        );
        assert_eq!(
            plan(&args(Some(r"E:\New"), None), &e, &Disk::default()),
            Err(PlanError::InstalledElsewhere)
        );
    }

    #[test]
    fn the_data_folder_is_pointed_to_only_on_a_first_install() {
        let p = plan(&args(None, Some(r"D:\Games")), &env(), &Disk::default()).unwrap();
        assert_eq!(p.data_dir.as_deref(), Some(r"D:\Games"));
        let same = plan(
            &args(None, Some(r"c:\users\alex\appdata\local\fenekdata")),
            &env(),
            &Disk::default(),
        )
        .unwrap();
        assert_eq!(same.data_dir, None, "the default folder needs no pointer");
        let had = Disk::default().with(
            r"C:\Users\Alex\AppData\Local\FenekData",
            FolderState::LauncherData,
        );
        assert_eq!(
            plan(&args(None, Some(r"D:\Games")), &env(), &had),
            Err(PlanError::DataAlreadyThere)
        );
        let pointed = Disk::default().with(
            r"C:\Users\Alex\AppData\Local\FenekData\data-location.json",
            FolderState::Other,
        );
        assert_eq!(
            plan(&args(None, Some(r"D:\Games")), &env(), &pointed),
            Err(PlanError::DataAlreadyThere)
        );
    }

    #[test]
    fn the_data_folder_takes_our_folder_inside_a_full_one() {
        let disk = Disk::default().with(r"D:\Games", FolderState::Other);
        let p = plan(&args(None, Some(r"D:\Games")), &env(), &disk).unwrap();
        assert_eq!(p.data_dir.as_deref(), Some(r"D:\Games\FenekLauncher"));
        let old = Disk::default().with(r"D:\Old data", FolderState::LauncherData);
        let p = plan(&args(None, Some(r"D:\Old data")), &env(), &old).unwrap();
        assert_eq!(
            p.data_dir.as_deref(),
            Some(r"D:\Old data"),
            "earlier launcher data is reused"
        );
        let full = disk.with(r"D:\Games\FenekLauncher", FolderState::Program);
        assert_eq!(
            plan(&args(None, Some(r"D:\Games")), &env(), &full),
            Err(PlanError::DataNotEmpty)
        );
    }

    #[test]
    fn portable_keeps_the_data_beside_the_program() {
        let a = Args {
            portable: true,
            ..args(Some(r"E:\"), None)
        };
        let p = plan(&a, &env(), &Disk::default()).unwrap();
        assert!(p.portable);
        assert_eq!(p.program_dir, r"E:\FenekLauncher");
        assert_eq!(
            p.data_dir, None,
            "no pointer: the data goes beside the program"
        );
        assert!(
            !plan(&args(None, None), &env(), &Disk::default())
                .unwrap()
                .portable
        );
        // Games kept elsewhere already would stay behind.
        let had = Disk::default().with(
            r"C:\Users\Alex\AppData\Local\FenekData",
            FolderState::LauncherData,
        );
        assert_eq!(plan(&a, &env(), &had), Err(PlanError::DataAlreadyThere));
        let pointed = Disk::default().with(
            r"C:\Users\Alex\AppData\Local\FenekData\data-location.json",
            FolderState::Other,
        );
        assert_eq!(plan(&a, &env(), &pointed), Err(PlanError::DataAlreadyThere));
        // A launcher that is portable already stays so, whatever else is there.
        let mut e = env();
        e.installed_dir = Some(r"E:\FenekLauncher".into());
        let portable = had
            .with(r"E:\FenekLauncher", FolderState::Program)
            .with(r"E:\FenekLauncher\portable.txt", FolderState::Other);
        let again = Args {
            portable: true,
            ..Args::default()
        };
        assert!(plan(&again, &e, &portable).unwrap().portable);
        // Updated without asking again: still portable, its choices beside it.
        assert!(plan(&Args::default(), &e, &portable).unwrap().portable);
        assert_eq!(
            plan(&args(None, Some(r"D:\Games")), &e, &portable),
            Err(PlanError::DataAlreadyThere)
        );
    }

    #[test]
    fn a_try_stopped_after_its_pointer_goes_on() {
        let pointer = r"C:\Users\Alex\AppData\Local\FenekData\data-location.json";
        let ours = Disk::default()
            .file(pointer, r#"{"schemaVersion":1,"path":"D:\\Games"}"#)
            .with(r"D:\Games", FolderState::Empty);
        let p = plan(&args(None, Some(r"D:\Games")), &env(), &ours).unwrap();
        assert_eq!(p.data_dir.as_deref(), Some(r"D:\Games"));
        // Another folder's pointer still stops it.
        let other = Disk::default().file(pointer, r#"{"schemaVersion":1,"path":"E:\\Old"}"#);
        assert_eq!(
            plan(&args(None, Some(r"D:\Games")), &env(), &other),
            Err(PlanError::DataAlreadyThere)
        );
        let odd = Disk::default().file(pointer, r#"{"path":"D:\\Games"}"#);
        assert_eq!(
            plan(&args(None, Some(r"D:\Games")), &env(), &odd),
            Err(PlanError::DataAlreadyThere)
        );
    }

    #[test]
    fn the_program_never_goes_into_the_default_data_folder() {
        let own = r"C:\Users\Alex\AppData\Local\FenekData";
        assert_eq!(
            plan(&args(Some(own), None), &env(), &Disk::default()),
            Err(PlanError::Overlap)
        );
        assert_eq!(
            plan(&args(Some(own), Some(own)), &env(), &Disk::default()),
            Err(PlanError::Overlap)
        );
        let portable = Args {
            portable: true,
            ..args(Some(r"E:\L"), None)
        };
        assert!(plan(&portable, &env(), &Disk::default()).is_ok());
    }

    #[test]
    fn program_and_data_stay_apart() {
        assert_eq!(
            plan(
                &args(Some(r"D:\L"), Some(r"D:\L\data")),
                &env(),
                &Disk::default()
            ),
            Err(PlanError::Overlap)
        );
        assert_eq!(
            plan(
                &args(Some(r"D:\L\app"), Some(r"D:\L")),
                &env(),
                &Disk::default()
            ),
            Err(PlanError::Overlap)
        );
        assert!(
            plan(
                &args(Some(r"D:\L\app"), Some(r"D:\L\data")),
                &env(),
                &Disk::default()
            )
            .is_ok()
        );
    }

    #[test]
    fn a_nearly_full_drive_sends_the_games_to_the_roomiest_other() {
        const G: u64 = 1024 * 1024 * 1024;
        let others = [('D', 380 * G), ('E', 900 * G), ('F', 30 * G)];
        assert_eq!(roomier_drive(('C', 4 * G), &others), Some(('E', 900 * G)));
        // Enough on the default drive: nothing moves.
        assert_eq!(roomier_drive(('C', 10 * G), &others), None);
        // Another drive must have at least 20 GB more.
        assert_eq!(roomier_drive(('C', 9 * G), &[('D', 28 * G)]), None);
        assert_eq!(
            roomier_drive(('C', 9 * G), &[('D', 29 * G)]),
            Some(('D', 29 * G))
        );
        // The default drive itself is never "another".
        assert_eq!(roomier_drive(('C', G), &[('c', 500 * G)]), None);
        assert_eq!(roomier_drive(('C', G), &[]), None);
    }
}
