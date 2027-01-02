//! The game on a phone: what the launcher hands
//! the app's game process instead of a `java` command line.
//!
//! The core compiles the launch as on a computer; on a phone the game runs inside the
//! app's `:game` process, which starts the app's own Java with the engine's LWJGL. This
//! module turns the compiled launch into the launch the game process reads: Mojang's LWJGL
//! jars and the natives folder leave the classpath and the options (the engine brings its
//! own), and options that would load code or change what the game process controls never
//! reach it. It is plain data and is tested on every computer; `android.rs` hands it over.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::compile::CompiledLaunch;
use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::install::plan::PlannedArtifact;

/// What the game process takes; `GameActivity.kt` reads exactly this.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PhoneLaunch {
    /// The format; the game process refuses another.
    pub version: u32,
    /// The run's own folder: the game process writes its pid, output and exit code there.
    pub run: PathBuf,
    /// The game's working folder.
    pub dir: PathBuf,
    /// JVM options, without the classpath and library paths the game process sets.
    pub jvm: Vec<String>,
    /// The game's own jars, without Mojang's LWJGL.
    pub classpath: Vec<String>,
    /// The jars of a loader's module layer (Forge, NeoForge: `-p`), which the game
    /// process passes as `--module-path` (stage 13).
    pub module_path: Vec<String>,
    /// Whether the game is an LWJGL 2 one (1.6 to 1.12): only then does the game process
    /// add the engine's LWJGL 2 layer (lwjglx), whose `org.lwjgl` packages would clash
    /// with LWJGL 3's in a loader's module layer (`lwjgl2` in `GameActivity.kt`).
    pub lwjgl2: bool,
    /// For a loader that makes a module of every jar on the classpath, the only LWJGL
    /// modules the game process adds ([`own_lwjgl`]); every one of the engine's otherwise.
    pub lwjgl_modules: Option<Vec<String>>,
    pub main: String,
    /// The game's arguments; they carry the access token.
    pub args: Vec<String>,
    /// Which OpenGL the game gets.
    pub renderer: Renderer,
    /// The touch controls editor's words, in the launcher's language (`TouchLayout.kt`,
    /// `TouchWords`); the game screen keeps its source ones for any it finds not right.
    pub touch: Box<TouchWords>,
    /// The words of the windows the game screen shows over the game for a link or a
    /// folder the game opens (`GameLinkSheet.kt`, `LinkWords`), by their catalog key.
    pub links: LinkWords,
    /// Whether this phone may keep its world for friends (stage 15,
    /// `worlds::solo::guest_limit`): the game screen shows "Invite friends" in its menus
    /// only then.
    pub hosts: bool,
    /// Whether web links from the game stay closed (parental safe chat): the
    /// game screen still takes folders.
    pub safe_links: bool,
    /// The Java the game runs on: 25, the APK's own, or 8, 17 or 21 from the
    /// launcher's runtimes folder, whose folder is `java_home`.
    pub java: u16,
    pub java_home: Option<PathBuf>,
    /// Our Mesa's folder for [`Renderer::Zink`] (stage 8, `crate::phone_mesa`),
    /// checked file by file for this game: `runtimes/app-mesa/<archive sum>`.
    pub mesa_home: Option<PathBuf>,
    /// The native patch the game takes (`crate::phone_natives`), checked file by
    /// file for this game: `runtimes/app-natives/<key>`. The game process finds its
    /// libraries before the APK's own.
    pub natives_home: Option<PathBuf>,
    /// The fix of the engine the game takes (`crate::phone_engine`), checked file by
    /// file for this game: `runtimes/app-natives/<key>`. The game process takes its files
    /// in place of the APK's of the same names.
    pub engine_home: Option<PathBuf>,
    /// Files of mods the game process loads our Android builds for
    /// (`crate::phone_mod_libraries::have`), each checked for this game in
    /// `runtimes/app-natives/<key>/`.
    pub mod_libraries: Vec<crate::phone_mod_libraries::Swap>,
    /// The buttons for the keys of this game's mods (`crate::mod_keys`).
    pub mod_keys: Vec<crate::mod_keys::Button>,
    /// The game's resolution, percent of each side: the game screen draws a frame
    /// this much of the screen and stretches it over the whole screen. 50 to 100 in steps
    /// of 5; the game screen takes 100 for anything else.
    pub resolution: u8,
    /// The screen's refresh rate and steady frames (`crate::phone_pace`).
    pub pace: crate::phone_pace::PhonePace,
    /// What the game screen shows while the game starts: the installation's name, its
    /// line of facts ("Minecraft 1.21.4 · Fabric 0.16.14") and its picture, a PNG the
    /// interface drew (`crate::icons::cover`).
    pub title: String,
    pub facts: String,
    pub cover: Option<PathBuf>,
    /// The tips it shows meanwhile (`crate::start_tips`).
    pub tips: Vec<crate::start_tips::Tip>,
    /// The launcher's chosen theme for the start screen (`Some(true)` dark, `Some(false)`
    /// light, `None` to follow the phone's system theme).
    pub dark: Option<bool>,
    /// Whether the launcher's own screen closes while this game plays, to leave the game
    /// its web view's memory, and opens again when the game ends
    /// (`crate::phone_pace::leave_launcher`, `MainActivity.kt`, `GameActivity.kt`).
    pub leave_launcher: bool,
    /// How MobileGlues sends the game's texture updates
    /// (`crate::phone_pace::uploads`, `LAUNCHER_UPLOADS` in `GameActivity.kt`).
    pub uploads: crate::phone_pace::Uploads,
    /// Whether MobileGlues gives the driver's work a thread of its own
    /// (`crate::phone_pace::gl_thread`, `LAUNCHER_GL_THREAD` in `GameActivity.kt`).
    pub gl_thread: bool,
    /// Whether launchwrapper opens the game as an applet ([`applet`]): its Java 8 must
    /// carry Caciocavallo. The game process gives every Java 8 game that AWT, so it is
    /// not sent.
    #[serde(skip)]
    pub applet: bool,
}

/// `dir` when it is a folder of `runtimes/app-natives/` named by a sum.
fn natives_dir(dir: PathBuf, runtimes: &Path) -> LauncherResult<PathBuf> {
    let shaped = dir.parent() == Some(&runtimes.join(crate::phone_natives::DIR))
        && dir
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| crate::storage::paths::Sha256::parse(n).is_ok());
    shaped.then_some(dir).ok_or_else(invalid)
}

impl PhoneLaunch {
    /// The game draws with zink from our Mesa in `mesa` (`crate::phone_mesa::have`), a
    /// folder of this data root's `runtimes/app-mesa/`.
    pub fn with_zink(mut self, mesa: PathBuf, runtimes: &Path) -> LauncherResult<Self> {
        let shaped = mesa.parent() == Some(&runtimes.join(crate::phone_mesa::DIR))
            && mesa
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| crate::storage::paths::Sha256::parse(n).is_ok());
        if !shaped || self.java > 21 {
            return Err(invalid());
        }
        self.renderer = Renderer::Zink;
        self.mesa_home = Some(mesa);
        Ok(self)
    }

    /// The game takes the native patch in `dir` (`crate::phone_natives::have`), a folder
    /// of this data root's `runtimes/app-natives/`.
    pub fn with_natives(mut self, dir: PathBuf, runtimes: &Path) -> LauncherResult<Self> {
        self.natives_home = Some(natives_dir(dir, runtimes)?);
        Ok(self)
    }

    /// The game takes the engine's fix in `dir` ([`Self::with_natives`]).
    pub fn with_engine(mut self, dir: PathBuf, runtimes: &Path) -> LauncherResult<Self> {
        self.engine_home = Some(natives_dir(dir, runtimes)?);
        Ok(self)
    }

    /// The launch on the Java `java` names ([`crate::runtime::app::is_app_java`]): Java 8
    /// knows no modules, so a version that brings a module layer or module options cannot
    /// run there. A downloaded Java must be in this data root's `runtimes` (`runtimes`):
    /// a folder of the same shape elsewhere, such as in a game folder, is not ours.
    pub fn on_java(mut self, java: &Path, runtimes: &Path) -> LauncherResult<Self> {
        let major = crate::runtime::app::major_of(java).ok_or_else(invalid)?;
        let home = crate::runtime::app::home(java);
        if (major == crate::runtime::app::MAJOR) != home.is_none() {
            return Err(invalid());
        }
        if home
            .as_ref()
            .is_some_and(|home| !home.starts_with(runtimes.join(crate::runtime::app::DIR)))
        {
            return Err(invalid());
        }
        // Forge 1.16.5 brings module options for the newer Javas it runs on too, and has
        // Java 8 pass over what it does not know: there they are left out.
        if major == 8 && self.jvm.iter().any(|o| o == IGNORE_UNKNOWN) {
            self.jvm.retain(|o| !o.starts_with("--"));
        }
        if major == 8
            && (!self.module_path.is_empty() || self.jvm.iter().any(|o| o.starts_with("--")))
        {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedPlatform,
                "This installation needs Java 9 or newer. Choose another Java for it, or Auto.",
            )
            .with_detail("java", "8".to_owned()));
        }
        if self.applet
            && major == 8
            && !home
                .as_ref()
                .is_some_and(|home| home.join(CACIO_JAR).is_file())
        {
            return Err(LauncherError::new(
                ErrorCode::UnsupportedPlatform,
                "Minecraft versions before 1.6 need a newer Java 8 on your phone. It’ll arrive in an app update.",
            )
            .with_detail("java", "8".to_owned()));
        }
        self.java = major;
        self.java_home = home;
        Ok(self)
    }
}

/// The words of the touch controls editor on the game screen (stage 12).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchWords {
    pub done: &'static str,
    pub show: &'static str,
    /// The chosen control's card in the editor: taking
    /// it off the screen, its size and how well it is seen.
    pub remove: &'static str,
    pub size: &'static str,
    pub seen: &'static str,
    /// The editor's key that opens the library of buttons.
    pub add: &'static str,
    /// Said while a control is dragged where it would cover the hotbar, the crosshair or
    /// another control; let go there, it goes back.
    pub blocked: &'static str,
    /// Back with changes: the question and its two answers; and what is said when the
    /// layout could not be written.
    pub leave: &'static str,
    pub leave_drop: &'static str,
    pub leave_keep: &'static str,
    pub not_kept: &'static str,
    pub library_hint: &'static str,
    pub add_key: &'static str,
    /// «Add a key»: its groups, the mouse's buttons and wheel in the order of
    /// `TouchLayout.MOUSE`, and Space; a key's card: how it works, in the order of
    /// `TouchLayout.MODES`, and the player's own word for it.
    pub keys_mouse: &'static str,
    pub keys_keys: &'static str,
    pub mouse_keys: [&'static str; 5],
    pub key_space: &'static str,
    pub key_mode: &'static str,
    pub key_modes: [&'static str; 3],
    pub key_label: &'static str,
    /// Where a button of the player's own is, in the order of `TouchLayout.WHERES`, and the
    /// keys it presses together.
    pub key_where: &'static str,
    pub key_wheres: [&'static str; 3],
    pub key_together: &'static str,
    pub layouts: &'static str,
    pub reset: &'static str,
    pub hint: &'static str,
    /// The ready layouts, in the order of `TouchLayout.preset` (stage 3).
    pub presets: [&'static str; 7],
    /// «Layouts» keeps the layout for every installation without its own.
    pub for_all: &'static str,
    pub kept_for_all: &'static str,
    pub copy_code: &'static str,
    pub paste_code: &'static str,
    pub copied: &'static str,
    pub not_code: &'static str,
    /// What each control does, shown beside it the first few times and in the editor
    /// by the control's id in `TouchControls.kt`.
    pub names: TouchNames,
    /// The settings in the editor (stage 2): the schemes, in the order of
    /// `TouchLayout.SCHEMES` (the cross, a joystick with taps, a joystick with the
    /// crosshair), and the rest.
    pub settings: &'static str,
    pub schemes: [&'static str; 3],
    pub sensitivity: &'static str,
    pub hold_time: &'static str,
    /// All the controls' opacity, in the settings since stage 3.
    pub opacity: &'static str,
    pub invert_look: &'static str,
    pub vibration: &'static str,
    pub sneak_hold: &'static str,
    pub left_handed: &'static str,
    /// The game's frame, percent of the screen on each side (stage 6).
    pub resolution: &'static str,
    /// The screen's refresh rate: its caption, the choices in the order of
    /// `PaceRules.CHOICES` (`GamePace.kt`), and the line under them: "Now", the unit, and
    /// why the screen is held at 60 Hz.
    pub screen_rate: &'static str,
    pub screen_rates: [&'static str; 3],
    pub rate_now: &'static str,
    pub hertz: &'static str,
    pub rate_hot: &'static str,
    pub rate_saver: &'static str,
    /// The phone kept the screen lower than asked: after "Now 60 Hz", why; the
    /// button and window title before "120 Hz"; the window's lead with `{asked}` and
    /// `{now}`; its steps with `{setting}` and `{choice}`; the names the phone's settings
    /// use (`phone_pace::HINT_SETTINGS`, `HINT_CHOICES`); and the button to them.
    pub rate_phone: &'static str,
    pub rate_how: &'static str,
    pub rate_how_lead: &'static str,
    pub rate_how_steps: [&'static str; 3],
    pub rate_settings: [&'static str; 2],
    pub rate_choices: [&'static str; 2],
    pub rate_open: &'static str,
    /// The editor's undo and its library of buttons.
    pub undo: &'static str,
    pub library: &'static str,
    /// The gyroscope (stage 2): its block in the settings, in the order of
    /// `GyroSettings.MODES` and `STEERS` (`GyroMath.kt`), the calibration and what its
    /// button does.
    pub gyro_when: &'static str,
    pub gyro_modes: [&'static str; 3],
    pub gyro_sensitivity: &'static str,
    pub gyro_steer: &'static str,
    pub gyro_steers: [&'static str; 2],
    pub gyro_invert: &'static str,
    pub gyro_steady: &'static str,
    pub gyro_help: &'static str,
    /// The gamepad's settings (stage 5); the actions in the order of
    /// `GamepadSettings.ACTIONS` (`GamepadSettings.kt`).
    pub gamepad_title: &'static str,
    pub gamepad_look: &'static str,
    pub gamepad_pointer: &'static str,
    pub gamepad_dead: &'static str,
    pub gamepad_invert: &'static str,
    pub gamepad_left_handed: &'static str,
    pub gamepad_nintendo: &'static str,
    pub gamepad_buttons: &'static str,
    pub gamepad_press: &'static str,
    /// Stage 9: the installation's own gamepad settings, and their code.
    pub gamepad_own: &'static str,
    pub gamepad_copy: &'static str,
    pub gamepad_paste: &'static str,
    pub gamepad_not_code: &'static str,
    pub gamepad_not_kept: &'static str,
    pub gamepad_actions: [&'static str; 10],
    pub calibrate: &'static str,
    pub calibration: &'static str,
    pub calibrate_hint: &'static str,
    pub calibrated: &'static str,
    pub calibrate_moved: &'static str,
    pub calibrate_few: &'static str,
    pub calibrate_again: &'static str,
    /// The first-run questions: what to walk with, for which
    /// hand, how large the buttons (small, usual, large).
    pub wizard_move: &'static str,
    pub wizard_hand: &'static str,
    pub right_handed: &'static str,
    pub wizard_size: &'static str,
    pub sizes: [&'static str; 3],
    pub skip: &'static str,
    pub next: &'static str,
    pub back: &'static str,
    pub play: &'static str,
    /// The FPS counter over the game: its switch in the settings, the memory's
    /// unit and decimal mark, why the game lags (the phone is hot, short of memory, or
    /// the game is too heavy for it) and the key that lowers the game's resolution.
    pub show_fps: &'static str,
    /// The switch that keeps every control's name under it in the world; on by itself in
    /// the first games.
    pub captions: &'static str,
    pub gigabytes: &'static str,
    pub decimal: &'static str,
    pub fps_hot: &'static str,
    pub fps_memory: &'static str,
    pub fps_heavy: &'static str,
    pub lower_resolution: &'static str,
    /// The arrow in the menus: its block in the settings, the finger or the arrow,
    /// its sizes in the order of `PointerSettings.SIZES` (`PointerMath.kt`), its speed, and
    /// what is said as it is turned on.
    pub in_menus: &'static str,
    pub pointer_finger: &'static str,
    pub pointer_arrow: &'static str,
    pub pointer_size: &'static str,
    pub pointer_sizes: [&'static str; 3],
    pub pointer_speed: &'static str,
    /// The arrow stops in a container slot's middle.
    pub pointer_snap: &'static str,
    pub pointer_hint: &'static str,
    /// The game screen while the game starts, before its first frame: what it waits for,
    /// what it says once the game has written nothing for a long while, and the button
    /// that ends the start.
    pub starting: &'static str,
    pub stuck: &'static str,
    pub stop: &'static str,
    /// Localized error text when the APK's bundled game files are damaged or missing.
    pub files_damaged: &'static str,
    /// Localized error text when Java fails to start in the game process.
    pub java_start_failed: &'static str,
}

/// The names of the touch controls (`TouchWords.NAMES` in `TouchLayout.kt`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TouchNames {
    pub pause: &'static str,
    pub chat: &'static str,
    pub view: &'static str,
    pub more: &'static str,
    pub pad: &'static str,
    pub sneak: &'static str,
    pub attack: &'static str,
    pub r#use: &'static str,
    pub jump: &'static str,
    pub sprint: &'static str,
    pub inventory: &'static str,
    pub drop: &'static str,
    pub swap: &'static str,
    pub players: &'static str,
    pub pick: &'static str,
    pub screenshot: &'static str,
    pub hide_hud: &'static str,
    pub keyboard: &'static str,
    pub edit: &'static str,
    /// The menus' key to the controls' settings window.
    pub controls: &'static str,
    pub right_click: &'static str,
    pub shift_click: &'static str,
    pub invite: &'static str,
    pub gyro: &'static str,
    /// The menus' key that turns the arrow on and off.
    pub pointer: &'static str,
    /// The buttons by the player's state (stage 4).
    pub swim_down: &'static str,
    pub fly_down: &'static str,
    pub dismount: &'static str,
    /// The button that opens the row of mods' keys.
    pub mods: &'static str,
}

/// The keys of `ui.native.phoneLinks` the game screen's link windows take
/// (`LinkWords.NAMES` in `GameLinkSheet.kt`).
pub const LINK_WORDS: [&str; 40] = [
    "packs",
    "shaders",
    "mods",
    "datapacks",
    "own",
    "ownNone",
    "catalog",
    "fromPhone",
    "inLauncher",
    "added",
    "helpCatalog",
    "helpPhone",
    "helpAppears",
    "helpOldGame",
    "helpRestart",
    "helpModsCatalog",
    "saveCopy",
    "copySaved",
    "sendFriend",
    "worldFacts",
    "helpSaveCopy",
    "helpSend",
    "copies",
    "copiesFacts",
    "copiesNone",
    "restore",
    "restored",
    "allCopies",
    "helpRestore",
    "screenshot",
    "share",
    "allShots",
    "safeTitle",
    "safeText",
    "ok",
    "qr",
    "qrText",
    "noBrowser",
    "help",
    "close",
];

/// The launcher's screens the game screen may ask for (`GamePlugin.SCREENS`): "Invite
/// friends" (stage 15) and the link windows' buttons,
/// for the game that runs.
pub const SCREENS: [&str; 11] = [
    "worlds",
    "gallery",
    "catalog-resourcepacks",
    "catalog-shaderpacks",
    "catalog-mods",
    "add-resourcepacks",
    "add-shaderpacks",
    "add-mods",
    "files-resourcepacks",
    "files-shaderpacks",
    "files-mods",
];

/// The link windows' words in the launcher's language, by key;
/// the game screen keeps its own source-language ones for any it finds not
/// right.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LinkWords(pub std::collections::BTreeMap<&'static str, &'static str>);

impl LinkWords {
    pub fn for_language(language: &str) -> Self {
        Self(
            LINK_WORDS
                .iter()
                .map(|key| {
                    let full = format!("phoneLinks.{key}");
                    (*key, crate::i18n::t(language, &full))
                })
                .collect(),
        )
    }
}

impl TouchWords {
    /// In the launcher's language, falling back to the default catalog.
    pub fn for_language(language: &str) -> Self {
        let t = |key| crate::i18n::t(language, key);
        Self {
            done: t("phoneEditor.done"),
            show: t("phoneEditor.show"),
            remove: t("phoneEditor.remove"),
            size: t("phoneEditor.size"),
            seen: t("phoneEditor.seen"),
            add: t("phoneEditor.add"),
            blocked: t("phoneEditor.blocked"),
            leave: t("phoneEditor.leave"),
            leave_drop: t("phoneEditor.leaveDrop"),
            leave_keep: t("phoneEditor.leaveKeep"),
            not_kept: t("phoneEditor.notKept"),
            library_hint: t("phoneEditor.libraryHint"),
            add_key: t("phoneEditor.addKey"),
            keys_mouse: t("phoneEditor.keysMouse"),
            keys_keys: t("phoneEditor.keysKeys"),
            mouse_keys: [
                t("phoneEditor.mouseLeft"),
                t("phoneEditor.mouseRight"),
                t("phoneEditor.mouseMiddle"),
                t("phoneEditor.wheelUp"),
                t("phoneEditor.wheelDown"),
            ],
            key_space: t("phoneEditor.keySpace"),
            key_mode: t("phoneEditor.keyMode"),
            key_modes: [
                t("phoneEditor.modeHold"),
                t("phoneEditor.modeToggle"),
                t("phoneEditor.modeOnce"),
            ],
            key_label: t("phoneEditor.keyLabel"),
            key_where: t("phoneEditor.keyWhere"),
            key_wheres: [
                t("phoneEditor.whereGame"),
                t("phoneEditor.whereMenus"),
                t("phoneEditor.whereBoth"),
            ],
            key_together: t("phoneEditor.keyTogether"),
            layouts: t("phoneEditor.layouts"),
            reset: t("phoneEditor.reset"),
            hint: t("phoneEditor.hint"),
            presets: [
                t("phoneEditor.presetUsual"),
                t("phoneEditor.presetBedrock"),
                t("phoneEditor.presetFights"),
                t("phoneEditor.presetBuilding"),
                t("phoneEditor.presetLarge"),
                t("phoneEditor.presetMinimal"),
                t("phoneEditor.presetLeft"),
            ],
            for_all: t("phoneEditor.forAll"),
            kept_for_all: t("phoneEditor.keptForAll"),
            copy_code: t("phoneEditor.copyCode"),
            paste_code: t("phoneEditor.pasteCode"),
            copied: t("phoneEditor.copied"),
            not_code: t("phoneEditor.notCode"),
            names: TouchNames {
                pause: t("phoneControls.pause"),
                chat: t("phoneControls.chat"),
                view: t("phoneControls.view"),
                more: t("phoneControls.more"),
                pad: t("phoneControls.pad"),
                sneak: t("phoneControls.sneak"),
                attack: t("phoneControls.attack"),
                r#use: t("phoneControls.use"),
                jump: t("phoneControls.jump"),
                sprint: t("phoneControls.sprint"),
                inventory: t("phoneControls.inventory"),
                drop: t("phoneControls.drop"),
                swap: t("phoneControls.swap"),
                players: t("phoneControls.players"),
                pick: t("phoneControls.pick"),
                screenshot: t("phoneControls.screenshot"),
                hide_hud: t("phoneControls.hideHud"),
                keyboard: t("phoneControls.keyboard"),
                edit: t("phoneControls.edit"),
                controls: t("phoneControls.controls"),
                right_click: t("phoneControls.rightClick"),
                shift_click: t("phoneControls.shiftClick"),
                invite: t("phoneControls.invite"),
                gyro: t("phoneControls.gyro"),
                pointer: t("phoneControls.pointer"),
                swim_down: t("phoneControls.swimDown"),
                fly_down: t("phoneControls.flyDown"),
                dismount: t("phoneControls.dismount"),
                mods: t("phoneControls.mods"),
            },
            settings: t("phoneSettings.settings"),
            schemes: [
                t("phoneSettings.schemeDpad"),
                t("phoneSettings.schemeJoystickTap"),
                t("phoneSettings.schemeJoystickCrosshair"),
            ],
            sensitivity: t("phoneSettings.sensitivity"),
            hold_time: t("phoneSettings.holdTime"),
            opacity: t("phoneSettings.opacity"),
            invert_look: t("phoneSettings.invertLook"),
            vibration: t("phoneSettings.vibration"),
            sneak_hold: t("phoneSettings.sneakHold"),
            left_handed: t("phoneSettings.leftHanded"),
            resolution: t("phoneSettings.resolution"),
            screen_rate: t("phoneSettings.screenRate"),
            screen_rates: [
                t("phoneSettings.screenRateAuto"),
                t("phoneSettings.screenRate60"),
                t("phoneSettings.screenRateMax"),
            ],
            rate_now: t("phoneSettings.rateNow"),
            hertz: t("phoneSettings.hertz"),
            rate_hot: t("phoneSettings.rateHot"),
            rate_saver: t("phoneSettings.rateSaver"),
            rate_phone: t("phoneSettings.ratePhone"),
            rate_how: t("phoneSettings.rateHow"),
            rate_how_lead: t("phoneSettings.rateHowLead"),
            rate_how_steps: [
                t("phoneSettings.rateHowStepOpen"),
                t("phoneSettings.rateHowStepFind"),
                t("phoneSettings.rateHowStepChoose"),
            ],
            rate_settings: [
                t("phoneSettings.rateSettingRefresh"),
                t("phoneSettings.rateSettingSmoothness"),
            ],
            rate_choices: [
                t("phoneSettings.rateChoiceHigh"),
                t("phoneSettings.rateChoiceAdaptive"),
            ],
            rate_open: t("phoneSettings.rateOpen"),
            undo: t("phoneEditor.undo"),
            library: t("phoneEditor.library"),
            gyro_when: t("phoneSettings.gyroWhen"),
            gyro_modes: [
                t("phoneSettings.gyroModeAlways"),
                t("phoneSettings.gyroModeTouch"),
                t("phoneSettings.gyroModeAiming"),
            ],
            gyro_sensitivity: t("phoneSettings.gyroSensitivity"),
            gyro_steer: t("phoneSettings.gyroSteer"),
            gyro_steers: [
                t("phoneSettings.gyroSteerTurn"),
                t("phoneSettings.gyroSteerTilt"),
            ],
            gyro_invert: t("phoneSettings.gyroInvert"),
            gyro_steady: t("phoneSettings.gyroSteady"),
            gyro_help: t("phoneSettings.gyroHelp"),
            gamepad_title: t("phoneGamepad.title"),
            gamepad_look: t("phoneGamepad.look"),
            gamepad_pointer: t("phoneGamepad.pointer"),
            gamepad_dead: t("phoneGamepad.dead"),
            gamepad_invert: t("phoneGamepad.invert"),
            gamepad_left_handed: t("phoneGamepad.leftHanded"),
            gamepad_nintendo: t("phoneGamepad.nintendo"),
            gamepad_buttons: t("phoneGamepad.buttons"),
            gamepad_press: t("phoneGamepad.press"),
            gamepad_own: t("phoneGamepad.own"),
            gamepad_copy: t("phoneGamepad.copy"),
            gamepad_paste: t("phoneGamepad.paste"),
            gamepad_not_code: t("phoneGamepad.notCode"),
            gamepad_not_kept: t("phoneGamepad.notKept"),
            gamepad_actions: [
                t("phoneGamepad.actionJump"),
                t("phoneGamepad.actionSneak"),
                t("phoneGamepad.actionDrop"),
                t("phoneGamepad.actionInventory"),
                t("phoneGamepad.actionSprint"),
                t("phoneGamepad.actionView"),
                t("phoneGamepad.actionPlayers"),
                t("phoneGamepad.actionPause"),
                t("phoneGamepad.actionPrevSlot"),
                t("phoneGamepad.actionNextSlot"),
            ],
            calibrate: t("phoneSettings.calibrate"),
            calibration: t("phoneSettings.calibration"),
            calibrate_hint: t("phoneSettings.calibrateHint"),
            calibrated: t("phoneSettings.calibrated"),
            calibrate_moved: t("phoneSettings.calibrateMoved"),
            calibrate_few: t("phoneSettings.calibrateFew"),
            calibrate_again: t("phoneSettings.calibrateAgain"),
            wizard_move: t("phoneEditor.wizardMove"),
            wizard_hand: t("phoneEditor.wizardHand"),
            right_handed: t("phoneEditor.rightHanded"),
            wizard_size: t("phoneEditor.wizardSize"),
            sizes: [
                t("phoneEditor.sizeSmall"),
                t("phoneEditor.sizeUsual"),
                t("phoneEditor.sizeLarge"),
            ],
            skip: t("phoneEditor.skip"),
            next: t("phoneEditor.next"),
            back: t("phoneEditor.back"),
            play: t("phoneEditor.play"),
            show_fps: t("phoneSettings.showFps"),
            captions: t("phoneSettings.captions"),
            gigabytes: t("phoneSettings.gigabytes"),
            decimal: t("phoneSettings.decimal"),
            fps_hot: t("phoneSettings.fpsHot"),
            fps_memory: t("phoneSettings.fpsMemory"),
            fps_heavy: t("phoneSettings.fpsHeavy"),
            lower_resolution: t("phoneSettings.lowerResolution"),
            in_menus: t("phoneSettings.inMenus"),
            pointer_finger: t("phoneSettings.pointerFinger"),
            pointer_arrow: t("phoneSettings.pointerArrow"),
            pointer_size: t("phoneSettings.pointerSize"),
            pointer_sizes: [
                t("phoneSettings.pointerSizeSmall"),
                t("phoneSettings.pointerSizeUsual"),
                t("phoneSettings.pointerSizeLarge"),
            ],
            pointer_speed: t("phoneSettings.pointerSpeed"),
            pointer_snap: t("phoneSettings.pointerSnap"),
            pointer_hint: t("phoneSettings.pointerHint"),
            starting: t("phoneEditor.starting"),
            stuck: t("phoneEditor.stuck"),
            stop: t("phoneEditor.stop"),
            files_damaged: t("phoneEditor.filesDamaged"),
            java_start_failed: t("phoneEditor.javaStartFailed"),
        }
    }
}

/// Player-selected built-in OpenGL renderer on Android (`auto` follows [`Renderer::for_game`]).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PhoneRendererChoice {
    #[default]
    Auto,
    Mobileglues,
    Gl4es,
    Zink,
}

impl PhoneRendererChoice {
    pub fn is_auto(&self) -> bool {
        *self == Self::Auto
    }

    /// Whether an installation offers the built-in OpenGL renderer selector on a phone:
    /// pre-26.2 (`java <= 21`, where the 26.2+ OpenGL/Vulkan selector is not shown).
    pub fn offered(java_major: Option<u16>, graphics: crate::graphics::Record) -> bool {
        Self::offered_for(crate::smooth::PHONE, java_major, graphics)
    }

    pub(crate) fn offered_for(
        on_phone: bool,
        java_major: Option<u16>,
        graphics: crate::graphics::Record,
    ) -> bool {
        on_phone
            && !graphics.offered
            && !graphics.phone
            && java_major.is_none_or(|major| major <= 21)
    }

    /// The choice as it applies to a game. GL4ES gives OpenGL 2.1, and a game that asks
    /// for 3.2 (1.17 and newer) ends on its first shader with it, so it stands only where
    /// [`Renderer::for_game`] gives the game GL4ES itself; on any other game a kept GL4ES
    /// choice reads as `Auto`, and the selector does not offer it. Kept while the game's
    /// Java is not known yet.
    pub fn for_game(
        self,
        java_major: Option<u16>,
        loader: Option<crate::loader::LoaderKind>,
    ) -> Self {
        match (self, java_major) {
            (Self::Gl4es, Some(major)) if Renderer::for_game(major, loader) != Renderer::Gl4es => {
                Self::Auto
            }
            (Self::Zink, _) if through_sdl(loader) => Self::Auto,
            _ => self,
        }
    }

    /// Lenient deserializer for persisted instance files: unknown or corrupt values fall back to `Auto`.
    pub fn read_lenient<'de, D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = Option::<serde_json::Value>::deserialize(deserializer)?;
        Ok(raw
            .and_then(|value| serde_json::from_value::<Self>(value).ok())
            .unwrap_or(Self::Auto))
    }
}

/// Whether the loader's game opens its window through LWJGL's SDL (Cleanroom and
/// lwjgl3ify bring `lwjgl-sdl`): our SDL stand-in (android/game/sdl) draws with
/// MobileGlues or gl4es only, so zink, which the GLFW stand-in alone loads Mesa for,
/// would end such a game at its start.
pub fn through_sdl(loader: Option<crate::loader::LoaderKind>) -> bool {
    use crate::loader::LoaderKind;
    matches!(loader, Some(LoaderKind::Cleanroom | LoaderKind::Lwjgl3ify))
}

/// The OpenGL the game draws with: MobileGlues gives
/// OpenGL 3.2 and newer, which 1.17 and later need; gl4es gives OpenGL 2.1 with the fixed
/// pipeline the older versions draw with; zink, on an Adreno phone when the player picks
/// it (stage 8), desktop OpenGL 4.6 from our own Mesa.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Renderer {
    Mobileglues,
    Gl4es,
    Zink,
}

impl Renderer {
    /// By what the game draws with. 1.17 is the first version that asks for Java 16
    /// (taken as 17) and the first that draws with OpenGL 3.2 only. Cleanroom (1.12.2)
    /// and lwjgl3ify (1.7.10) run older games on a newer Java, and those still draw with
    /// the fixed pipeline, which MobileGlues does not draw: only the clear colour reached
    /// the screen (Phones runs 44238648709 and 44418040272).
    pub fn for_game(java_major: u16, loader: Option<crate::loader::LoaderKind>) -> Self {
        use crate::loader::LoaderKind;
        let fixed_pipeline = matches!(loader, Some(LoaderKind::Cleanroom | LoaderKind::Lwjgl3ify));
        if java_major >= 16 && !fixed_pipeline {
            Self::Mobileglues
        } else {
            Self::Gl4es
        }
    }

    /// Resolves the base built-in OpenGL renderer for `choice`.
    ///
    /// `Zink` resolves to [`Self::for_game`] as its safe fallback; the caller upgrades the
    /// launch via `phone_mesa` when a verified Mesa build is offered for this phone.
    /// `Gl4es` stands only on a game it draws ([`PhoneRendererChoice::for_game`]), so a
    /// manual choice cannot end a game of 1.17 or newer on its first shader.
    pub fn resolve(
        choice: PhoneRendererChoice,
        java_major: u16,
        loader: Option<crate::loader::LoaderKind>,
    ) -> Self {
        match choice.for_game(Some(java_major), loader) {
            PhoneRendererChoice::Auto | PhoneRendererChoice::Zink => {
                Self::for_game(java_major, loader)
            }
            PhoneRendererChoice::Mobileglues => Self::Mobileglues,
            PhoneRendererChoice::Gl4es => Self::Gl4es,
        }
    }
}

pub const FORMAT: u32 = 4;
/// What the game process writes into the run's folder.
pub const PID_FILE: &str = "game.pid";
pub const OUTPUT_FILE: &str = "game.out";
pub const EXIT_FILE: &str = "game.exit";

/// The name and the facts line at most this long, in characters.
pub const SHOWN_CHARS: usize = 80;

/// A name or a facts line as the game screen shows it: one line without control
/// characters, at most [`SHOWN_CHARS`] long.
pub fn shown_text(text: &str) -> String {
    text.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(SHOWN_CHARS)
        .collect()
}

/// The start screen's facts line: the version, then how the game draws when it says
/// (Vulkan or OpenGL, as `--graphicsBackend` names it for 26.2+, Zink, or an explicit
/// built-in renderer override).
pub fn start_facts(version: &str, launch: &PhoneLaunch, choice: PhoneRendererChoice) -> String {
    let graphics = match (
        launch.renderer,
        choice,
        crate::graphics::named(&launch.args),
    ) {
        (Renderer::Zink, _, _) => Some("Zink"),
        (_, _, Some(crate::graphics::Backend::Vulkan)) => Some("Vulkan"),
        (_, _, Some(crate::graphics::Backend::Opengl)) => Some("OpenGL"),
        (Renderer::Mobileglues, PhoneRendererChoice::Mobileglues, None) => Some("MobileGlues"),
        (Renderer::Gl4es, PhoneRendererChoice::Gl4es, None) => Some("GL4ES"),
        (_, _, None) => None,
    };
    shown_text(&match graphics {
        Some(word) => format!("{version} · {word}"),
        None => version.to_owned(),
    })
}

/// Why Android ended a game process that wrote no exit code (`PhoneExit`), in its run.
pub const EXIT_REASON_FILE: &str = "exit-reason.json";
/// The pid whose end the core asks about, in the same folder (`GameEnd.kt` answers).
pub const EXIT_ASK_FILE: &str = "exit-ask";

/// Why Android ended a game process that left no exit code (stage 10,
/// `GameExit.kt`): one of Android's reasons as a fixed word, the signal of a native
/// crash, and the file names of the crashing thread's first frames from its tombstone.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PhoneExit {
    pub reason: String,
    #[serde(default)]
    pub signal: i32,
    #[serde(default)]
    pub frames: Vec<String>,
    /// The process's last memory Android measured, in MiB (0: none), and how much it
    /// cared to keep it ([`IMPORTANCES`]): what a crash report needs to tell a phone that
    /// ran out of memory from a game that grew too big.
    #[serde(default, rename = "pssMib", skip_serializing_if = "is_zero")]
    pub pss_mib: u32,
    #[serde(default, rename = "rssMib", skip_serializing_if = "is_zero")]
    pub rss_mib: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub importance: String,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// How much Android cared to keep a process, as `GameExit.kt` names it.
pub const IMPORTANCES: [&str; 8] = [
    "foreground",
    "foreground_service",
    "visible",
    "perceptible",
    "service",
    "cached",
    "gone",
    "unknown",
];

/// Most memory a process's measure may say (1 TiB), past which it is junk.
const MAX_EXIT_MIB: u32 = 1 << 20;

/// Android's reasons as `GameExit.kt` names them.
pub const EXIT_REASONS: [&str; 12] = [
    "low_memory",
    "crash_native",
    "crash",
    "anr",
    "signaled",
    "resources",
    "user",
    "exit_self",
    "freezer",
    "package_updated",
    "other",
    "unknown",
];
const MAX_FRAMES: usize = 8;

impl PhoneExit {
    /// Whether nothing went wrong: the player closed the game (swiped it away), or Android
    /// ended it while it was out of sight, as it does any app there. Memory that ran out
    /// stays a cause of its own.
    pub fn put_away(&self) -> bool {
        match self.reason.as_str() {
            "user" | "freezer" | "package_updated" => true,
            "other" | "signaled" => self.out_of_sight(),
            _ => false,
        }
    }

    /// Whether the process was behind other apps when it ended.
    fn out_of_sight(&self) -> bool {
        matches!(self.importance.as_str(), "service" | "cached" | "gone")
    }

    /// The answer with only what it may hold: a known reason, a signal from 1 to 64,
    /// and at most eight plain file names (another becomes `?`). None for junk.
    pub fn checked(self) -> Option<Self> {
        let reason = EXIT_REASONS.iter().find(|r| **r == self.reason)?;
        let frames = self
            .frames
            .iter()
            .take(MAX_FRAMES)
            .map(|frame| {
                let plain = (1..=64).contains(&frame.len())
                    && frame
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b));
                if plain { frame.clone() } else { "?".to_owned() }
            })
            .collect();
        Some(Self {
            reason: (*reason).to_owned(),
            signal: if (1..=64).contains(&self.signal) {
                self.signal
            } else {
                0
            },
            frames,
            pss_mib: self.pss_mib.min(MAX_EXIT_MIB),
            rss_mib: self.rss_mib.min(MAX_EXIT_MIB),
            importance: IMPORTANCES
                .iter()
                .find(|i| **i == self.importance)
                .map_or_else(String::new, |i| (*i).to_owned()),
        })
    }

    /// A kept answer, read back from a run's folder (at most 16 KiB).
    pub fn read(run: &Path) -> Option<Self> {
        let path = run.join(EXIT_REASON_FILE);
        if std::fs::metadata(&path).ok()?.len() > 16 * 1024 {
            return None;
        }
        serde_json::from_slice::<Self>(&std::fs::read(path).ok()?)
            .ok()?
            .checked()
    }
}

/// Why Android ended the launcher's own process last time (stage 2,
/// `LauncherExit.kt`): its reason, signal and native frames as for a game, the main
/// thread's frames of an ANR, and the class and frames of a crash in the app's Kotlin
/// or Java code. Class, method and file names only.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LauncherExit {
    #[serde(flatten)]
    pub exit: PhoneExit,
    #[serde(default)]
    pub java_frames: Vec<String>,
    #[serde(default)]
    pub exception: Option<String>,
}

/// Frames of a launcher exit kept.
const MAX_JAVA_FRAMES: usize = 30;

/// A Java class or `class.method` name: nothing else may pass.
fn java_name(name: &str) -> bool {
    (1..=200).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_$.<>-".contains(&b))
}

impl LauncherExit {
    /// Only what it may hold: [`PhoneExit::checked`], at most thirty Java names
    /// (another becomes `?`) and a plain exception class. None for junk.
    pub fn checked(self) -> Option<Self> {
        let exit = self.exit.checked()?;
        let java_frames = self
            .java_frames
            .iter()
            .take(MAX_JAVA_FRAMES)
            .map(|f| {
                if java_name(f) {
                    f.clone()
                } else {
                    "?".to_owned()
                }
            })
            .collect();
        let exception = self.exception.filter(|e| java_name(e));
        Some(Self {
            exit,
            java_frames,
            exception,
        })
    }

    /// Android ended it as it does any app out of sight, or the player did: nothing
    /// in the launcher to fix, so not offered.
    pub fn quiet(&self) -> bool {
        // Too much processor time for an app out of sight: the player saw nothing close.
        if self.exit.reason == "resources" {
            return self.exit.out_of_sight();
        }
        matches!(
            self.exit.reason.as_str(),
            "low_memory"
                | "user"
                | "exit_self"
                | "signaled"
                | "freezer"
                | "package_updated"
                | "other"
        )
    }

    /// The record kept with the session that did not close.
    pub fn text(&self) -> String {
        let mut lines = vec![format!("Android exit: {}", self.exit.reason)];
        if !self.exit.importance.is_empty() {
            lines.push(format!("  importance: {}", self.exit.importance));
        }
        if self.exit.signal > 0 {
            lines.push(format!("  signal {}", self.exit.signal));
        }
        if !self.exit.frames.is_empty() {
            lines.push(format!("  native frames: {}", self.exit.frames.join(", ")));
        }
        if let Some(exception) = &self.exception {
            lines.push(format!("  exception: {exception}"));
        }
        for frame in &self.java_frames {
            lines.push(format!("    at {frame}"));
        }
        lines.join("\n")
    }
}

/// The phone's graphics chip and Android version (stage 10, `GameDevice.kt`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// OpenGL ES's name for the chip, printable ASCII, at most 96 characters: only in a
    /// crash report the player sends.
    pub gpu_name: String,
    /// Its family as one of [`GPU_FAMILIES`], for the statistics.
    pub gpu: &'static str,
    /// The driver's version, for the statistics (`phone_shaders::driver_word`).
    pub driver: String,
    /// Android's API level.
    pub android: u32,
    /// What it is when it is no phone or tablet: one of [`HOSTS`].
    pub host: Option<&'static str>,
}

impl Device {
    pub fn new(gpu_name: &str, driver: &str, android: u32) -> Self {
        let gpu_name: String = gpu_name
            .chars()
            .filter(|c| (' '..='~').contains(c))
            .take(96)
            .collect();
        let gpu_name = gpu_name.trim().to_owned();
        Self {
            gpu: gpu_family(&gpu_name),
            gpu_name,
            driver: crate::phone_shaders::driver_word(driver),
            android: if (21..=99).contains(&android) {
                android
            } else {
                0
            },
            host: None,
        }
    }

    /// `chromebook`: Android says it runs inside ChromeOS. `x86`: the system is built for an
    /// Intel or AMD processor, so our ARM code runs there through a translation.
    pub fn on(mut self, chromebook: bool, x86: bool) -> Self {
        self.host = match (chromebook, x86) {
            (true, false) => Some("chromebook-arm"),
            (true, true) => Some("chromebook-x86"),
            (false, true) => Some("emulator-x86"),
            (false, false) => None,
        };
        self
    }

    /// The word its launches and crashes are counted under: one of [`GPU_FAMILIES`] or
    /// [`HOSTS`]. A Chromebook's or an emulator's graphics say little ("other"), and their
    /// crashes come from the translation, so they stand apart from the phones.
    pub fn run_word(&self) -> &'static str {
        self.host.unwrap_or(self.gpu)
    }
}

/// Where Android runs when it is no phone or tablet: a Chromebook by its processor, or an
/// Android emulator on a computer.
pub const HOSTS: [&str; 3] = ["chromebook-arm", "chromebook-x86", "emulator-x86"];

/// The word a game's start and crash are counted under in the statistics.
pub fn run_word() -> &'static str {
    device().map_or("unknown", |d| d.run_word())
}

/// The phone's graphics chip family for the statistics; `unknown` when it could not be read.
pub fn gpu_word() -> &'static str {
    device().map_or("unknown", |d| d.gpu)
}

/// The graphics chip families the statistics count: by maker and generation.
pub const GPU_FAMILIES: [&str; 15] = [
    "adreno-old",
    "adreno-5xx",
    "adreno-6xx",
    "adreno-7xx",
    "adreno-8xx",
    "mali-old",
    "mali-midgard",
    "mali-bifrost",
    "mali-valhall",
    "mali-5th",
    "powervr",
    "xclipse",
    "maleoon",
    "other",
    "unknown",
];

/// A chip's family from OpenGL ES's name for it: "Adreno (TM) 720" is `adreno-7xx`,
/// "Mali-G52 MC2" `mali-bifrost`, "Mali-G720-Immortalis MC12" `mali-5th`.
pub fn gpu_family(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    if lower.trim().is_empty() {
        return "unknown";
    }
    let number_after = |word: &str| -> Option<u32> {
        let rest = &lower[lower.find(word)? + word.len()..];
        let digits: String = rest
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(char::is_ascii_digit)
            .take(5)
            .collect();
        digits.parse().ok()
    };
    if lower.contains("adreno") {
        return match number_after("adreno") {
            Some(500..=599) => "adreno-5xx",
            // The 702 is a small chip of the 6xx generation under a 7xx number: Mesa drives it
            // as a 6xx, and the 7xx Vulkan and Mesa rules must not reach it.
            Some(600..=699 | 702) => "adreno-6xx",
            Some(700..=799) => "adreno-7xx",
            Some(800..=899) => "adreno-8xx",
            _ => "adreno-old",
        };
    }
    if lower.contains("mali") || lower.contains("immortalis") {
        if lower.contains("mali-t") || lower.contains("mali t") {
            return "mali-midgard";
        }
        let g = lower
            .find("-g")
            .or_else(|| lower.find(" g"))
            .and_then(|at| {
                let digits: String = lower[at + 2..]
                    .chars()
                    .take_while(char::is_ascii_digit)
                    .take(5)
                    .collect();
                digits.parse::<u32>().ok()
            });
        return match g {
            Some(31 | 51 | 52 | 71 | 72 | 76) => "mali-bifrost",
            Some(57 | 68 | 77 | 78 | 310 | 510 | 610 | 615 | 710 | 715) => "mali-valhall",
            Some(1..=9 | 620..) => "mali-5th",
            Some(_) => "other",
            None => "mali-old",
        };
    }
    // Imagination's newer chips say "IMG BXM-8-256" or "IMG DXT-48-1536", without the
    // PowerVR name.
    if lower.contains("powervr") || lower.starts_with("img ") {
        "powervr"
    } else if lower.contains("xclipse") {
        "xclipse"
    } else if lower.contains("maleoon") {
        "maleoon"
    } else {
        "other"
    }
}

/// This phone's chip and Android version; None elsewhere, or when the phone did not say.
pub fn device() -> Option<Device> {
    #[cfg(target_os = "android")]
    {
        super::android::device()
    }
    #[cfg(not(target_os = "android"))]
    {
        None
    }
}

/// JVM options that reach the game process: an allowlist, since a pasted tip must not
/// load code from shared storage (security review of #743). The heap and stack sizes,
/// `-XX:` options other than [`REFUSED_XX`], and system properties outside
/// [`REFUSED_D`]. Every other option (`-javaagent`, `-agentlib`, `-Xrun`, `-Xdebug`,
/// `-Xbootclasspath`, `--patch-module` and the rest) is left out.
const ALLOWED_X: &[&str] = &["-Xmx", "-Xms", "-Xss", "-Xmn"];

/// `-XX:` options, by their name after `+` or `-`, that run programs (`OnError`,
/// `OnOutOfMemoryError`), read option files, load class archives, unlock more options, or
/// write the game's memory (which holds the access token) or its crash report to a path
/// of their choice: heap dumps, Flight Recorder, `ErrorFile`. `DisableExplicitGC`, common in
/// pasted tips, would take away the collections that keep a large old pack below the
/// system's number of memory pieces (`MemoryPieces.java`).
const REFUSED_XX: &[&str] = &[
    "On",
    "Flags",
    "VMOptionsFile",
    "Unlock",
    "G1NewSizePercent",
    "G1MaxNewSizePercent",
    "G1MixedGCLiveThresholdPercent",
    "SharedArchiveFile",
    "SharedClassListFile",
    "DumpLoadedClassList",
    "ArchiveClassesAtExit",
    "AOTCache",
    "AOTConfiguration",
    "HeapDump",
    "StartFlightRecording",
    "FlightRecorder",
    "ErrorFile",
    "DisableExplicitGC",
];

/// System properties the game process sets or that change how Java loads code and whom
/// it trusts: library and class paths, JNA's and LWJGL's library names, the trust store,
/// security properties, the system class loader, and `ext.*` (`ext.net.resolvPath` swaps
/// `resolv.conf`). Mojang's own `-Djna.tmpdir` and
/// `-Dorg.lwjgl.system.SharedLibraryExtractPath` go too; the game does not need them here.
const REFUSED_D: &[&str] = &[
    "-Djava.",
    "-Djdk.",
    "-Djavax.",
    "-Dsun.",
    "-Djna.",
    "-Dorg.lwjgl.",
    "-Dext.",
];

/// System properties every phone launch starts with, before the version's own options
/// (a later `-D` of the same name wins, so a player's own value still does).
///
/// The engine replaces Mojang's LWJGL with its own (3.4.3 on every version), so a mod
/// that compares the LWJGL version with the one Mojang ships compares the engine's
/// instead: Sodium 0.6 refuses to start on 3.4.3 (its check `issue2561`, link
/// caffeinemc gh-2561). Its authors made the check switchable by this property; the
/// rest of Sodium's checks stay on.
///
/// VulkanMod carries the Vulkan modules of LWJGL 3.3 as mods inside its jar. Their
/// classes with the engine's 3.4.3 libraries end the game in the memory allocator, and
/// their own libraries are for computers. Fabric Loader leaves out the mods named here, so
/// the mod gets the engine's modules.
pub const ENGINE_PROPERTIES: &[&str] = &[
    "-Dsodium.checks.issue2561=false",
    concat!(
        "-Dfabric.debug.disableModIds=",
        "org_lwjgl_lwjgl-vulkan,",
        "org_lwjgl_lwjgl-vulkan_natives-macos,",
        "org_lwjgl_lwjgl-vulkan_natives-macos-arm64,",
        "org_lwjgl_lwjgl-vma,",
        "org_lwjgl_lwjgl-vma_natives-linux,",
        "org_lwjgl_lwjgl-vma_natives-linux-arm64,",
        "org_lwjgl_lwjgl-vma_natives-macos,",
        "org_lwjgl_lwjgl-vma_natives-macos-arm64,",
        "org_lwjgl_lwjgl-vma_natives-windows,",
        "org_lwjgl_lwjgl-vma_natives-windows-arm64,",
        "org_lwjgl_lwjgl-shaderc,",
        "org_lwjgl_lwjgl-shaderc_natives-linux,",
        "org_lwjgl_lwjgl-shaderc_natives-linux-arm64,",
        "org_lwjgl_lwjgl-shaderc_natives-macos,",
        "org_lwjgl_lwjgl-shaderc_natives-macos-arm64,",
        "org_lwjgl_lwjgl-shaderc_natives-windows,",
        "org_lwjgl_lwjgl-shaderc_natives-windows-arm64",
    ),
];

/// The module options a loader's module layer needs (Forge, NeoForge: stage 13),
/// as the game process passes them, `--name=value`. They only add modules, open or export
/// packages between modules; the module path itself goes as [`PhoneLaunch::module_path`].
const MODULE_OPTIONS: &[&str] = &["--add-modules", "--add-opens", "--add-exports"];

/// The option that has Java pass over the options it does not know.
const IGNORE_UNKNOWN: &str = "-XX:+IgnoreUnrecognizedVMOptions";

/// A module option's value: module and package names, `/`, `=` and `,` only.
fn module_value(value: &str) -> bool {
    (1..=512).contains(&value.len())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '/' | '=' | ','))
}

/// `--add-opens=java.base/java.util.jar=cpw.mods.securejarhandler` as the game process
/// takes it, from either way a version's JSON writes it; `None` for anything else.
pub fn module_option(name: &str, value: &str) -> Option<String> {
    (MODULE_OPTIONS.contains(&name) && module_value(value)).then(|| format!("{name}={value}"))
}

/// Whether `option` may reach the game process.
pub fn jvm_option_allowed(option: &str) -> bool {
    if option.contains('\0') {
        return false;
    }
    if let Some(flag) = option.strip_prefix("-XX:") {
        let name = flag.strip_prefix(['+', '-']).unwrap_or(flag);
        return !name.is_empty() && !REFUSED_XX.iter().any(|refused| name.starts_with(refused));
    }
    // lwjgl3ify's bootstrap stops without its own system class loader, and the
    // installation takes only this exact value from its profile.
    if option == crate::loader::lwjgl3ify::SYSTEM_CLASS_LOADER {
        return true;
    }
    if option.starts_with("-D") {
        return option.len() > 2 && !REFUSED_D.iter().any(|refused| option.starts_with(refused));
    }
    ALLOWED_X.iter().any(|allowed| {
        option
            .strip_prefix(allowed)
            .is_some_and(|size| !size.is_empty() && size.chars().all(|c| c.is_ascii_alphanumeric()))
    })
}

/// Mojang's LWJGL (any library of the `org.lwjgl` groups, `org.lwjgl.lwjgl` for LWJGL 2):
/// the engine brings its own. The installer
/// keeps libraries by content (`shared/libraries/<sha1>/artifact.jar`), so they are
/// known by their Maven name, not by their path.
fn is_lwjgl(library: &PlannedArtifact) -> bool {
    library
        .provenance
        .as_deref()
        .is_some_and(|name| name.starts_with("org.lwjgl:") || name.starts_with("org.lwjgl."))
}

/// The classpath paths (relative to the data folder) of Mojang's LWJGL jars, which the
/// game process leaves out.
pub fn lwjgl_paths(libraries: &[PlannedArtifact]) -> Vec<String> {
    libraries
        .iter()
        .filter(|library| is_lwjgl(library))
        .map(|library| library.path.clone())
        .collect()
}

/// Whether a classpath entry is one of Mojang's LWJGL jars: one of `lwjgl` (relative
/// paths) or, in the Maven layout, under `org/lwjgl/`.
fn mojang_lwjgl(entry: &str, lwjgl: &[String]) -> bool {
    let entry = entry.replace('\\', "/");
    entry.contains("/org/lwjgl/")
        || lwjgl
            .iter()
            .any(|path| entry == *path || entry.ends_with(&format!("/{path}")))
}

/// launchwrapper's tweakers of the versions before 1.6, which open the game as an applet
/// in a window of Java's own (AWT): on a phone the AWT is the Java 8 runtime's
/// Caciocavallo (`lib/cacio.jar`, stage 5), and the game still draws through LWJGL.
const APPLET_TWEAKERS: &[&str] = &[
    "net.minecraft.launchwrapper.AlphaVanillaTweaker",
    "net.minecraft.launchwrapper.IndevVanillaTweaker",
];

/// Whether this version runs on a phone on the Java `java`: LWJGL 3, through GLFW (1.13
/// to 1.21) or SDL3 (26.x), and LWJGL 2 (1.6 to 1.12) through the engine's LWJGL 2 layer
/// (lwjglx), each with our stand-in (android/game/glfw, android/game/sdl). Games started
/// through Mojang's launchwrapper (Forge 1.6.4 to 1.12.2, OptiFine on its own,
/// LiteLoader, and the versions before 1.6, which it opens as an applet) take Java 8's
/// class loader, so they run on Java 8 only.
pub fn supported(
    libraries: &[PlannedArtifact],
    classpath: &[String],
    main_class: &str,
    java: u16,
) -> LauncherResult<()> {
    let lwjgl = libraries
        .iter()
        .filter(|library| is_lwjgl(library))
        .filter_map(|library| library.provenance.as_deref())
        .any(|name| {
            name.starts_with("org.lwjgl:lwjgl:3.") || name.starts_with("org.lwjgl.lwjgl:lwjgl:2.")
        });
    let launchwrapper = needs_java8(classpath, main_class);
    // Each message written out in its call, where the catalog finds it.
    let (engine, error) = if !lwjgl {
        (
            "lwjgl",
            LauncherError::new(
                ErrorCode::UnsupportedPlatform,
                "This Minecraft version doesn’t run on phones yet. Versions 1.6 and newer do.",
            ),
        )
    } else if launchwrapper && java != 8 {
        (
            "launchwrapper",
            LauncherError::new(
                ErrorCode::UnsupportedPlatform,
                "This installation starts through launchwrapper (Forge up to 1.12.2, \
                 LiteLoader), which runs on Java 8 only. Choose Java 8 for it, or Auto.",
            ),
        )
    } else {
        return Ok(());
    };
    Err(error
        .with_detail("engine", engine.to_owned())
        .with_detail("java", java.to_string()))
}

/// Whether the game starts through Mojang's launchwrapper, which takes its classpath from
/// Java 8's class loader and so runs on Java 8 only. OptiFine's own build of it
/// (`optifine:launchwrapper-of`, stage 6) runs on newer Javas too, as OptiFine's
/// builds for 1.17 and newer need. The installation unpacks it from OptiFine's jar into
/// the Maven tree, so it is known by its place on the classpath.
pub fn needs_java8(classpath: &[String], main_class: &str) -> bool {
    main_class == super::service::LAUNCHWRAPPER_MAIN_CLASS
        && !classpath
            .iter()
            .any(|path| path.starts_with(OPTIFINE_LAUNCHWRAPPER))
}

/// Where OptiFine's launchwrapper (`optifine:launchwrapper-of`, `loader::optifine`) lies.
const OPTIFINE_LAUNCHWRAPPER: &str = "shared/maven/optifine/launchwrapper-of/";

/// Whether launchwrapper opens this version as an applet (the versions before 1.6).
pub fn applet(main_class: &str, game_args: &[String]) -> bool {
    main_class == super::service::LAUNCHWRAPPER_MAIN_CLASS
        && game_args
            .iter()
            .any(|arg| APPLET_TWEAKERS.contains(&arg.as_str()))
}

/// Where a Java 8 for the phone keeps Caciocavallo, the AWT the applets need; the game
/// process puts it before the game's jars (`GameActivity.kt`).
pub const CACIO_JAR: &str = "lib/cacio.jar";

/// Whether the version takes LWJGL 2 (`org.lwjgl.lwjgl:lwjgl:2.x`), not LWJGL 3.
pub fn lwjgl2(libraries: &[PlannedArtifact]) -> bool {
    libraries
        .iter()
        .filter(|library| is_lwjgl(library))
        .filter_map(|library| library.provenance.as_deref())
        .any(|name| name.starts_with("org.lwjgl.lwjgl:lwjgl:2."))
}

/// The LWJGL modules the game's own version has (`lwjgl`, `lwjgl-opengl`, …), for a loader
/// that makes a module of every jar on the classpath (Forge, NeoForge). There a
/// mod that brings a module the game lacks clashes with the engine's copy of it: Embers
/// Text API with `lwjgl-freetype` on Forge 1.20.1 ended in "Modules org.lwjgl.freetype and
/// emberstextapi export package …". `None` where the game takes all the engine has.
pub fn own_lwjgl(
    loader: Option<crate::loader::LoaderKind>,
    libraries: &[PlannedArtifact],
) -> Option<Vec<String>> {
    use crate::loader::LoaderKind;
    if !matches!(loader, Some(LoaderKind::Forge | LoaderKind::NeoForge)) || lwjgl2(libraries) {
        return None;
    }
    let modules: std::collections::BTreeSet<_> = libraries
        .iter()
        .filter_map(|library| library.provenance.as_deref()?.strip_prefix("org.lwjgl:"))
        .filter_map(|name| name.split(':').next())
        .map(str::to_owned)
        .collect();
    (!modules.is_empty()).then(|| modules.into_iter().collect())
}

/// Whether the game shows Forge's loading screen (FML `SplashProgress`: Forge up to
/// 1.12.2, Forge 1.7.10 with lwjgl3ify, and Cleanroom). It draws from a second GL context shared with the game's,
/// which the phone's engine cannot make: the game stops with "Couldn't create shared
/// context hidden window" before its title screen.
pub fn forge_splash(loader: Option<crate::loader::LoaderKind>, main_class: &str) -> bool {
    use crate::loader::LoaderKind;
    match loader {
        Some(LoaderKind::Cleanroom | LoaderKind::Lwjgl3ify) => true,
        Some(LoaderKind::Forge) => main_class == super::service::LAUNCHWRAPPER_MAIN_CLASS,
        _ => false,
    }
}

/// Forge's own setting for its loading screen, in the game folder.
const SPLASH_SETTINGS: &str = "config/splash.properties";

/// The biggest settings file rewritten; a bigger one is not Forge's and is left alone.
const SPLASH_SETTINGS_MAX: u64 = 64 * 1024;

/// Turns Forge's loading screen off in its settings (`enabled=false`), keeping the
/// player's other settings; the game then loads with its plain screen. A file that is
/// not a plain, small one is left as it is.
pub fn turn_off_forge_splash(game_dir: &Path) -> std::io::Result<()> {
    let path = game_dir.join(SPLASH_SETTINGS);
    // A `config` folder that is a link, or no folder, may lead out of the game folder:
    // nothing is written through it.
    if let Some(dir) = path.parent() {
        match std::fs::symlink_metadata(dir) {
            Ok(meta) if !meta.is_dir() => return Ok(()),
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    let text = match std::fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() <= SPLASH_SETTINGS_MAX => {
            String::from_utf8_lossy(&std::fs::read(&path)?).into_owned()
        }
        Ok(_) => return Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(error),
    };
    let updated = splash_off(&text);
    if updated == text {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::storage::atomic::write(&path, updated.as_bytes())
}

/// The settings text with every `enabled` key set to `false`, or the key added.
fn splash_off(text: &str) -> String {
    let mut found = false;
    let mut out = String::with_capacity(text.len() + 16);
    for line in text.lines() {
        let key = line
            .trim_start()
            .split(['=', ':'])
            .next()
            .unwrap_or("")
            .trim();
        let comment = line.trim_start().starts_with(['#', '!']);
        if !comment && key == "enabled" {
            found = true;
            out.push_str("enabled=false");
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    if !found {
        out.push_str("enabled=false\n");
    }
    out
}

/// The launch for the game process, and the options left out (their names only, for the
/// console).
#[cfg(test)]
pub fn prepare(
    compiled: &CompiledLaunch,
    run: &Path,
    lwjgl: &[String],
    renderer: Renderer,
) -> LauncherResult<(PhoneLaunch, Vec<String>)> {
    prepare_with(compiled, run, lwjgl, renderer, None, None)
}

/// The same, with the launcher's own Fenek Skins agent for a game without a loader
/// (stage 7): the jar the launcher verified and keeps in its own storage,
/// passed as `-javaagent:<that path>` exactly once; and the compat agent with the
/// game's closed servers, the exact option the launcher made, once. Any other
/// agent stays out.
pub fn prepare_with(
    compiled: &CompiledLaunch,
    run: &Path,
    lwjgl: &[String],
    renderer: Renderer,
    own_agent: Option<&Path>,
    closed_servers: Option<&str>,
) -> LauncherResult<(PhoneLaunch, Vec<String>)> {
    let mut agent = own_agent
        .and_then(Path::to_str)
        .filter(|path| !path.is_empty() && !path.contains(['\0', '=']))
        .map(|path| format!("-javaagent:{path}"));
    let mut servers = closed_servers
        .filter(|option| option.starts_with("-javaagent:") && !option.contains('\0'))
        .map(str::to_owned);
    let mut jvm: Vec<String> = ENGINE_PROPERTIES.iter().map(|p| (*p).to_owned()).collect();
    let mut classpath = Vec::new();
    let mut module_path = Vec::new();
    let mut left_out = Vec::new();
    let mut options = compiled.jvm_args.iter();
    while let Some(option) = options.next() {
        if matches!(option.as_str(), "-cp" | "-classpath" | "--class-path") {
            let Some(value) = options.next() else {
                return Err(invalid());
            };
            classpath.extend(
                value
                    .split(crate::storage::paths::CLASSPATH_SEPARATOR)
                    .filter(|entry| !entry.is_empty() && !mojang_lwjgl(entry, lwjgl))
                    .map(str::to_owned),
            );
        } else if matches!(option.as_str(), "-p" | "--module-path") {
            let Some(value) = options.next() else {
                return Err(invalid());
            };
            module_path.extend(
                value
                    .split(crate::storage::paths::CLASSPATH_SEPARATOR)
                    .filter(|entry| !entry.is_empty() && !mojang_lwjgl(entry, lwjgl))
                    .map(str::to_owned),
            );
        } else if MODULE_OPTIONS.contains(&option.as_str()) {
            let Some(value) = options.next() else {
                return Err(invalid());
            };
            match module_option(option, value) {
                Some(kept) => jvm.push(kept),
                None => left_out.push(name(option)),
            }
        } else if let Some(kept) = option
            .split_once('=')
            .and_then(|(name, value)| module_option(name, value))
        {
            jvm.push(kept);
        } else if jvm_option_allowed(option) {
            jvm.push(option.clone());
        } else if agent.as_deref() == Some(option.as_str()) {
            jvm.extend(agent.take());
        } else if servers.as_deref() == Some(option.as_str()) {
            jvm.extend(servers.take());
        } else {
            left_out.push(name(option));
        }
    }
    if classpath.is_empty()
        || compiled.main_class.is_empty()
        || compiled.main_class.contains(['/', '\0'])
        || compiled.game_args.iter().any(|a| a.contains('\0'))
    {
        return Err(invalid());
    }
    Ok((
        PhoneLaunch {
            version: FORMAT,
            run: run.to_path_buf(),
            dir: compiled.working_dir.clone(),
            jvm,
            classpath,
            module_path,
            lwjgl2: false,
            lwjgl_modules: None,
            main: compiled.main_class.clone(),
            args: compiled.game_args.clone(),
            renderer,
            touch: Box::new(TouchWords::for_language("en")),
            links: LinkWords::for_language("en"),
            hosts: false,
            safe_links: false,
            java: crate::runtime::app::MAJOR,
            java_home: None,
            mesa_home: None,
            natives_home: None,
            engine_home: None,
            mod_libraries: Vec::new(),
            mod_keys: Vec::new(),
            resolution: crate::phone_resolution::MAX_PERCENT,
            pace: crate::phone_pace::PhonePace::default(),
            title: String::new(),
            facts: String::new(),
            cover: None,
            tips: Vec::new(),
            dark: None,
            leave_launcher: false,
            uploads: crate::phone_pace::Uploads::Direct,
            gl_thread: false,
            applet: false,
        },
        left_out,
    ))
}

/// An option's name without its value: `-javaagent:/x/y.jar` is `-javaagent`.
fn name(option: &str) -> String {
    let end = option.find([':', '=']).unwrap_or(option.len()).min(64);
    option.get(..end).unwrap_or("?").to_owned()
}

fn invalid() -> LauncherError {
    LauncherError::new(
        ErrorCode::UnsupportedPathEncoding,
        "A launch argument is invalid.",
    )
}

/// Where the game screen says which touch controls the player played with
/// (stage 5): `<scheme> <preset>` in the run's folder, written again after the editor.
pub const TOUCH_USED_FILE: &str = "touch-used";
const TOUCH_USED_MAX: u64 = 64;

/// The anonymous counts' words (`touch`) of a run's `touch-used`: its scheme and
/// its ready layout, each only from the known lists, nothing from a file that is too long
/// or holds anything else. The file is the game process's, so it is read as anyone's.
pub fn touch_used(run: &Path) -> Vec<&'static str> {
    match crate::storage::plain::read_small(
        run,
        std::path::Path::new(TOUCH_USED_FILE),
        TOUCH_USED_MAX,
    ) {
        Ok(Some(text)) => touch_words(&text),
        _ => Vec::new(),
    }
}

fn touch_words(text: &str) -> Vec<&'static str> {
    let mut parts = text.split_ascii_whitespace();
    let (Some(scheme), Some(preset)) = (parts.next(), parts.next()) else {
        return Vec::new();
    };
    // `fps` after the two while the FPS counter is on, nothing else.
    let fps = match (parts.next(), parts.next()) {
        (None, None) => false,
        (Some("fps"), None) => true,
        _ => return Vec::new(),
    };
    let scheme = crate::stats::TOUCH
        .iter()
        .find(|w| w.strip_prefix("scheme_") == Some(scheme));
    let preset = crate::stats::TOUCH
        .iter()
        .find(|w| w.strip_prefix("preset_") == Some(preset));
    match (scheme, preset) {
        (Some(s), Some(p)) if fps => vec![*s, *p, "fps_shown"],
        (Some(s), Some(p)) => vec![*s, *p],
        _ => Vec::new(),
    }
}

/// The exit code the game process wrote, if it wrote one.
pub fn exit_code(text: &str) -> Option<i32> {
    text.trim().parse::<i32>().ok()
}

/// NeoForge's and Forge's settings file in the game folder.
pub const FML_CONFIG: &str = "config/fml.toml";
const EARLY_WINDOW: &str = "earlyWindowControl";
const EARLY_WINDOW_OFF: &str = "earlyWindowControl = false";
/// A settings file larger than this is not the loader's own and is left as it is.
const FML_CONFIG_MAX: u64 = 64 * 1024;

/// On a phone NeoForge and Forge start without their own loading window
/// (`earlyWindowControl` in `config/fml.toml`): it opens a second window with its own
/// OpenGL context on another thread before the game's, which the phone's one surface
/// and GLFW stand-in do not give, and on some phones it ends the game before the title
/// screen (stage 13). Only that key changes; the loader fills in the rest. A new
/// key goes at the top, where TOML keeps keys outside any table. True when the file
/// was written; a file that is too large or not text is left as it is.
pub fn no_early_window(game: &Path) -> std::io::Result<bool> {
    let path = game.join(FML_CONFIG);
    let text = match std::fs::metadata(&path) {
        Ok(meta) if meta.len() > FML_CONFIG_MAX => return Ok(false),
        Ok(_) => match String::from_utf8(std::fs::read(&path)?) {
            Ok(text) => text,
            Err(_) => return Ok(false),
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let Some(out) = early_window_off(&text) else {
        return Ok(false);
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    crate::storage::atomic::write(&path, out.as_bytes())?;
    Ok(true)
}

/// The file with `earlyWindowControl = false`, or None when it says so already.
fn early_window_off(text: &str) -> Option<String> {
    let mut found = false;
    let mut changed = false;
    let mut lines = Vec::new();
    for line in text.lines() {
        let key = line
            .trim_start()
            .strip_prefix(EARLY_WINDOW)
            .map(str::trim_start)
            .is_some_and(|rest| rest.starts_with('='));
        if key && !found {
            found = true;
            let value = line.split_once('=').map(|(_, v)| v.trim());
            let value = value.map(|v| v.split('#').next().unwrap_or("").trim());
            if value != Some("false") {
                changed = true;
                lines.push(EARLY_WINDOW_OFF.to_owned());
                continue;
            }
        } else if key {
            // A second one is not valid TOML; it goes.
            changed = true;
            continue;
        }
        lines.push(line.to_owned());
    }
    if !found {
        lines.insert(0, EARLY_WINDOW_OFF.to_owned());
        changed = true;
    }
    changed.then(|| {
        let mut out = lines.join("\n");
        out.push('\n');
        out
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn forge_s_loading_screen_is_turned_off_for_launchwrapper_forge_lwjgl3ify_and_cleanroom() {
        use crate::loader::LoaderKind;
        let wrapper = super::super::service::LAUNCHWRAPPER_MAIN_CLASS;
        assert!(forge_splash(
            Some(LoaderKind::Cleanroom),
            "top.outlands.foundation.boot.Foundation"
        ));
        assert!(forge_splash(Some(LoaderKind::Forge), wrapper));
        assert!(forge_splash(
            Some(LoaderKind::Lwjgl3ify),
            "com.gtnewhorizons.retrofuturabootstrap.MainStartOnFirstThread"
        ));
        // Forge 1.13 and newer has its own early screen, and the others none.
        assert!(!forge_splash(
            Some(LoaderKind::Forge),
            "cpw.mods.bootstraplauncher.BootstrapLauncher"
        ));
        assert!(!forge_splash(
            Some(LoaderKind::Fabric),
            "net.fabricmc.loader.impl.launch.knot.KnotClient"
        ));
        assert!(!forge_splash(None, wrapper));
    }

    #[test]
    fn the_splash_settings_keep_the_player_s_other_lines() {
        assert_eq!(splash_off(""), "enabled=false\n");
        assert_eq!(
            splash_off("#comment\nrotate=false\nenabled=true\nlogoTexture=x\n"),
            "#comment\nrotate=false\nenabled=false\nlogoTexture=x\n"
        );
        assert_eq!(splash_off("  enabled : true"), "enabled=false\n");
        // A comment naming the key, or a longer key, is not the setting.
        assert_eq!(
            splash_off("# enabled=true\nenabledX=true\n"),
            "# enabled=true\nenabledX=true\nenabled=false\n"
        );
        assert_eq!(splash_off("enabled=false\n"), "enabled=false\n");
    }

    #[test]
    fn the_splash_settings_are_written_only_into_a_plain_file() {
        let dir = tempfile::tempdir().unwrap();
        turn_off_forge_splash(dir.path()).unwrap();
        let path = dir.path().join(SPLASH_SETTINGS);
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "enabled=false\n");
        std::fs::write(&path, "enabled=true\nrotate=true\n").unwrap();
        turn_off_forge_splash(dir.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "enabled=false\nrotate=true\n"
        );
        // A big file is not Forge's settings and stays as it is.
        let big = "x".repeat(SPLASH_SETTINGS_MAX as usize + 1);
        std::fs::write(&path, &big).unwrap();
        turn_off_forge_splash(dir.path()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), big);
    }

    #[cfg(unix)]
    #[test]
    fn the_splash_settings_are_never_written_through_a_linked_config_folder() {
        let game = tempfile::tempdir().unwrap();
        let elsewhere = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(elsewhere.path(), game.path().join("config")).unwrap();
        turn_off_forge_splash(game.path()).unwrap();
        assert!(!elsewhere.path().join("splash.properties").exists());
        // A file named `config` is no folder either.
        let plain = tempfile::tempdir().unwrap();
        std::fs::write(plain.path().join("config"), "x").unwrap();
        turn_off_forge_splash(plain.path()).unwrap();
        assert_eq!(
            std::fs::read_to_string(plain.path().join("config")).unwrap(),
            "x"
        );
    }

    #[test]
    fn the_touch_words_are_only_known_ones() {
        assert_eq!(
            touch_words("joystick usual\n"),
            ["scheme_joystick", "preset_usual"]
        );
        assert_eq!(
            touch_words("crosshair own"),
            ["scheme_crosshair", "preset_own"]
        );
        // The FPS counter on.
        assert_eq!(
            touch_words("pad bedrock fps\n"),
            ["scheme_pad", "preset_bedrock", "fps_shown"]
        );
        for junk in [
            "",
            "joystick usual fps fps",
            "joystick usual FPS",
            "joystick usual fps_shown",
            "fps",
            "joystick fps",
            "joystick",
            "joystick usual extra",
            "wasd usual",
            "joystick mine",
            "scheme_joystick preset_usual",
            "Joystick usual",
            "joystick\u{0}usual",
            "pad left\u{202e}",
        ] {
            assert!(touch_words(junk).is_empty(), "{junk:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(touch_used(dir.path()).is_empty());
        std::fs::write(dir.path().join(TOUCH_USED_FILE), "pad left\n").unwrap();
        assert_eq!(touch_used(dir.path()), ["scheme_pad", "preset_left"]);
        std::fs::write(dir.path().join(TOUCH_USED_FILE), "pad left ".repeat(20)).unwrap();
        assert!(touch_used(dir.path()).is_empty());
        std::fs::remove_file(dir.path().join(TOUCH_USED_FILE)).unwrap();
        std::fs::create_dir(dir.path().join(TOUCH_USED_FILE)).unwrap();
        assert!(touch_used(dir.path()).is_empty());
    }

    fn compiled(jvm: &[&str]) -> CompiledLaunch {
        CompiledLaunch::for_test(
            PathBuf::from("/data/game"),
            jvm.iter().map(|s| (*s).to_owned()).collect(),
            "net.minecraft.client.main.Main".to_owned(),
            vec!["--accessToken".to_owned(), "secret".to_owned()],
        )
    }

    fn library(name: &str, path: &str) -> PlannedArtifact {
        PlannedArtifact {
            role: crate::storage::models::ArtifactRole::Library,
            path: path.to_owned(),
            url: "https://libraries.minecraft.net/x.jar".to_owned(),
            sha1: crate::storage::paths::Sha1::parse(&"0".repeat(40)).unwrap(),
            size: 1,
            provenance: Some(name.to_owned()),
        }
    }

    #[test]
    fn versions_run_by_their_lwjgl() {
        let lwjgl3 = [
            library("org.lwjgl:lwjgl:3.3.3", "shared/libraries/a/artifact.jar"),
            library(
                "org.lwjgl:lwjgl-glfw:3.3.3",
                "shared/libraries/b/artifact.jar",
            ),
        ];
        let main = "net.minecraft.client.main.Main";
        let supported =
            |libraries: &[PlannedArtifact], main: &str| supported(libraries, &[], main, 25);
        assert!(supported(&lwjgl3, main).is_ok());
        let lwjgl2 = [library(
            "org.lwjgl.lwjgl:lwjgl:2.9.4-nightly-20150209",
            "shared/libraries/c/artifact.jar",
        )];
        assert!(supported(&lwjgl2, main).is_ok());
        // launchwrapper's loaders run on Java 8 only.
        let wrapper = "net.minecraft.launchwrapper.Launch";
        let refused = supported(&lwjgl2, wrapper).unwrap_err();
        assert_eq!(refused.code, ErrorCode::UnsupportedPlatform);
        // Forge, LiteLoader and the applets before 1.6 alike (stage 5).
        assert!(super::supported(&lwjgl2, &[], wrapper, 8).is_ok());
        for java in [17, 21, 25] {
            let refused = super::supported(&lwjgl2, &[], wrapper, java).unwrap_err();
            assert_eq!(refused.code, ErrorCode::UnsupportedPlatform);
        }
        // OptiFine's own launchwrapper runs on every Java: its 1.17 and newer need 17+.
        let optifine = [
            "shared/maven/optifine/launchwrapper-of/2.3/launchwrapper-of-2.3.jar".to_owned(),
            "shared/maven/optifine/OptiFine/1.21.4_HD_U_J3/OptiFine-1.21.4_HD_U_J3.jar".to_owned(),
        ];
        for java in [8, 17, 21, 25] {
            assert!(super::supported(&lwjgl2, &optifine, wrapper, java).is_ok());
        }
        assert!(!super::needs_java8(&optifine, wrapper));
        assert!(super::needs_java8(&[], wrapper));
        assert!(!super::needs_java8(&[], main));
        // Another place that only starts like it, or Mojang's own, is not OptiFine's.
        for other in [
            "shared/maven/optifine/launchwrapper/1.12/launchwrapper-1.12.jar",
            "shared/maven/net/minecraft/launchwrapper/1.12/launchwrapper-1.12.jar",
            "shared/libraries/optifine/launchwrapper-of/2.3/x.jar",
        ] {
            assert!(super::needs_java8(&[other.to_owned()], wrapper), "{other}");
        }
        // The vanilla game of 1.6 to 1.12 runs on every Java.
        for java in [8, 17, 21, 25] {
            assert!(super::supported(&lwjgl2, &[], main, java).is_ok());
        }
        let sdl = [
            library("org.lwjgl:lwjgl:3.4.0", "shared/libraries/d/artifact.jar"),
            library(
                "org.lwjgl:lwjgl-sdl:3.4.0",
                "shared/libraries/e/artifact.jar",
            ),
        ];
        assert!(supported(&sdl, main).is_ok());
        assert!(supported(&[], main).is_err());
        let older = [library(
            "org.lwjgl.lwjgl:lwjgl:1.0",
            "shared/libraries/f/artifact.jar",
        )];
        assert!(supported(&older, main).is_err());
        // LWJGL 2's group is org.lwjgl.lwjgl: its jars leave the classpath too.
        assert_eq!(lwjgl_paths(&lwjgl2), ["shared/libraries/c/artifact.jar"]);
        // Only LWJGL 2 games get the engine's LWJGL 2 layer.
        assert!(super::lwjgl2(&lwjgl2));
        assert!(!super::lwjgl2(&lwjgl3));
        assert!(!super::lwjgl2(&sdl));
        assert!(!super::lwjgl2(&older));
        // A loader of modules gets the game's own LWJGL modules alone.
        use crate::loader::LoaderKind;
        let own = |loader, libraries: &[PlannedArtifact]| super::own_lwjgl(loader, libraries);
        assert_eq!(own(Some(LoaderKind::Fabric), &sdl), None);
        assert_eq!(own(None, &sdl), None);
        assert_eq!(own(Some(LoaderKind::Forge), &lwjgl2), None);
        assert_eq!(own(Some(LoaderKind::Forge), &[]), None);
        let twice = [
            library("org.lwjgl:lwjgl-stb:3.3.1", "a"),
            library("org.lwjgl:lwjgl-stb:3.3.1:natives-linux", "b"),
            library("org.lwjgl:lwjgl:3.3.1", "c"),
            library("com.example:lwjgl-freetype:3.3.1", "d"),
        ];
        for loader in [LoaderKind::Forge, LoaderKind::NeoForge] {
            assert_eq!(
                own(Some(loader), &twice),
                Some(vec!["lwjgl".to_owned(), "lwjgl-stb".to_owned()])
            );
        }
    }

    #[test]
    fn mojang_lwjgl_and_library_paths_leave_and_the_rest_stays() {
        // Joined as the compiler joins it on this machine (":" on a phone).
        // The installer keeps libraries by content; the Maven layout is left out too.
        let classpath = [
            "/d/shared/libraries/aaaa/artifact.jar",
            "/d/shared/libraries/bbbb/artifact.jar",
            "/d/libraries/org/lwjgl/lwjgl/3.3.3/lwjgl-3.3.3.jar",
            "/d/shared/libraries/cccc/artifact.jar",
            "/d/shared/clients/abc/client.jar",
        ]
        .join(&crate::storage::paths::CLASSPATH_SEPARATOR.to_string());
        let launch = compiled(&[
            "-Xmx2048M",
            "-Xms512M",
            "-Djava.library.path=/data/runs/1/natives",
            "-Dminecraft.launcher.brand=launcher",
            "-cp",
            &classpath,
            "-Dlog4j2.formatMsgNoLookups=true",
        ]);
        let lwjgl = lwjgl_paths(&[
            library(
                "org.lwjgl:lwjgl:3.3.3",
                "shared/libraries/aaaa/artifact.jar",
            ),
            library(
                "com.mojang:brigadier:1.3.10",
                "shared/libraries/cccc/artifact.jar",
            ),
            library(
                "org.lwjgl:lwjgl-glfw:3.3.3:natives-linux-arm64",
                "shared/libraries/bbbb/artifact.jar",
            ),
        ]);
        let (phone, left_out) = prepare(
            &launch,
            Path::new("/data/runs/1"),
            &lwjgl,
            Renderer::Mobileglues,
        )
        .unwrap();
        assert_eq!(
            phone.jvm,
            [
                ENGINE_PROPERTIES[0],
                ENGINE_PROPERTIES[1],
                "-Xmx2048M",
                "-Xms512M",
                "-Dminecraft.launcher.brand=launcher",
                "-Dlog4j2.formatMsgNoLookups=true"
            ]
        );
        assert_eq!(
            phone.classpath,
            [
                "/d/shared/libraries/cccc/artifact.jar",
                "/d/shared/clients/abc/client.jar"
            ]
        );
        assert_eq!(left_out, ["-Djava.library.path"]);
        assert_eq!(phone.main, "net.minecraft.client.main.Main");
        assert_eq!(phone.args, ["--accessToken", "secret"]);
        assert_eq!(phone.version, FORMAT);
        assert_eq!(phone.renderer, Renderer::Mobileglues);
    }

    #[test]
    fn the_engine_properties_pass_the_allowlist_and_a_players_value_comes_later() {
        for property in ENGINE_PROPERTIES {
            assert!(jvm_option_allowed(property), "{property}");
        }
        let (phone, _) = prepare(
            &compiled(&["-Dsodium.checks.issue2561=true", "-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
        )
        .unwrap();
        assert_eq!(
            phone.jvm,
            [
                ENGINE_PROPERTIES[0],
                ENGINE_PROPERTIES[1],
                "-Dsodium.checks.issue2561=true"
            ]
        );
    }

    #[test]
    fn the_older_versions_and_old_games_on_a_new_java_draw_with_gl4es() {
        // 1.16.5 and older declare Java 8 (or nothing), 1.17 Java 16, later 17, 21, 25.
        use crate::loader::LoaderKind;
        assert_eq!(Renderer::for_game(8, None), Renderer::Gl4es);
        assert_eq!(
            Renderer::for_game(8, Some(LoaderKind::Forge)),
            Renderer::Gl4es
        );
        for major in [16, 17, 21, 25] {
            assert_eq!(
                Renderer::for_game(major, None),
                Renderer::Mobileglues,
                "{major}"
            );
            assert_eq!(
                Renderer::for_game(major, Some(LoaderKind::Fabric)),
                Renderer::Mobileglues
            );
        }
        // Cleanroom and lwjgl3ify: an old game on Java 21 or 25.
        assert_eq!(
            Renderer::for_game(21, Some(LoaderKind::Cleanroom)),
            Renderer::Gl4es
        );
        assert_eq!(
            Renderer::for_game(25, Some(LoaderKind::Cleanroom)),
            Renderer::Gl4es
        );
        assert_eq!(
            Renderer::for_game(25, Some(LoaderKind::Lwjgl3ify)),
            Renderer::Gl4es
        );
        // GameLaunch.kt reads these names.
        assert_eq!(serde_json::to_value(Renderer::Gl4es).unwrap(), "gl4es");
        assert_eq!(
            serde_json::to_value(Renderer::Mobileglues).unwrap(),
            "mobileglues"
        );
        assert_eq!(serde_json::to_value(Renderer::Zink).unwrap(), "zink");
    }

    #[test]
    fn options_that_load_code_or_run_programs_never_pass() {
        for option in [
            "-javaagent:/sdcard/evil.jar",
            "-agentpath:/x.so",
            "-agentlib:jdwp=transport=dt_socket",
            "-Xbootclasspath/a:/x.jar",
            "-XX:OnError=sh -c id",
            "-XX:OnOutOfMemoryError=reboot",
            "-XX:Flags=/sdcard/flags",
            "-XX:VMOptionsFile=/sdcard/options",
            "-Dext.net.resolvPath=/sdcard/resolv.conf",
            "-Dorg.lwjgl.librarypath=/sdcard",
            "-Dorg.lwjgl.opengl.libname=/sdcard/gl.so",
            "-Dorg.lwjgl.libname=/sdcard/lwjgl.so",
            "-Dorg.lwjgl.egl.libname=/sdcard/egl.so",
            "-Djava.class.path=/sdcard/x.jar",
            "-Djava.system.class.loader=Evil",
            "-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoaderX",
            "-Djava.system.class.loader=com.gtnewhorizons.retrofuturabootstrap.RfbSystemClassLoader ",
            "-Djava.security.properties=/sdcard/p",
            "-Djavax.net.ssl.trustStore=/sdcard/trust",
            "-Djna.boot.library.path=/sdcard",
            "-Djdk.module.addmods=x",
            "-Xrunjdwp:transport=dt_socket",
            "-Xdebug",
            "--patch-module=java.base=/sdcard/x",
            "--upgrade-module-path=/sdcard",
            "-XX:SharedArchiveFile=/sdcard/x.jsa",
            "-XX:DumpLoadedClassList=/sdcard/x.lst",
            "-Xshare:dump",
            "-XX:AOTCache=/sdcard/x.aot",
            "-XX:+HeapDumpOnOutOfMemoryError",
            "-XX:HeapDumpPath=/sdcard/x.hprof",
            "-XX:StartFlightRecording=filename=/sdcard/x.jfr",
            "-XX:FlightRecorderOptions=repository=/sdcard",
            "-XX:ErrorFile=/sdcard/hs_err.log",
            "-XX:+DisableExplicitGC",
            "-XX:-UnlockDiagnosticVMOptions",
            "-XX:+UnlockExperimentalVMOptions",
            "-XX:G1NewSizePercent=30",
            "-XX:G1MaxNewSizePercent=40",
            "-XX:G1MixedGCLiveThresholdPercent=90",
            "-XX:OnError=sh",
            "-XX:",
            "-Xmx",
            "-Xmx4G;x",
            "-D",
            "not-an-option",
            "-Dbad=a\0b",
        ] {
            assert!(!jvm_option_allowed(option), "{option}");
        }
        for option in [
            "-Xmx4G",
            "-Xms512M",
            "-Xss2m",
            "-XX:+UseG1GC",
            "-XX:MaxGCPauseMillis=50",
            "-Dfml.ignoreInvalidMinecraftCertificates=true",
            crate::loader::lwjgl3ify::SYSTEM_CLASS_LOADER,
        ] {
            assert!(jvm_option_allowed(option), "{option}");
        }
        let (_, left_out) = prepare(
            &compiled(&["-javaagent:/data/skins.jar=x", "-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
        )
        .unwrap();
        assert_eq!(left_out, ["-javaagent"]);
    }

    #[test]
    fn the_launchers_own_skins_agent_passes_once_and_no_other() {
        let own = Path::new("/data/user/0/to.fenek.launcher/files/skins/agent.jar");
        let (launch, left_out) = prepare_with(
            &compiled(&[
                "-javaagent:/data/user/0/to.fenek.launcher/files/skins/agent.jar",
                "-javaagent:/sdcard/Download/evil.jar",
                "-javaagent:/data/user/0/to.fenek.launcher/files/skins/agent.jar",
                "-cp",
                "/d/client.jar",
            ]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
            Some(own),
            None,
        )
        .unwrap();
        let agents: Vec<_> = launch
            .jvm
            .iter()
            .filter(|o| o.starts_with("-javaagent"))
            .collect();
        assert_eq!(
            agents,
            ["-javaagent:/data/user/0/to.fenek.launcher/files/skins/agent.jar"]
        );
        assert_eq!(left_out, ["-javaagent", "-javaagent"]);
        // An agent path that would carry options is never ours.
        let odd = Path::new("/data/skins.jar=x");
        let (launch, _) = prepare_with(
            &compiled(&["-javaagent:/data/skins.jar=x", "-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
            Some(odd),
            None,
        )
        .unwrap();
        assert!(!launch.jvm.iter().any(|o| o.starts_with("-javaagent")));
    }

    #[test]
    fn the_closed_servers_agent_passes_once_as_the_launcher_made_it() {
        let servers = "-javaagent:/data/user/0/to.fenek.launcher/files/shared/launcher/compat-agent-ab.jar=servers=/r/closed-servers";
        let (launch, left_out) = prepare_with(
            &compiled(&[
                servers,
                "-javaagent:/data/user/0/to.fenek.launcher/files/shared/launcher/compat-agent-ab.jar=servers=/sdcard/x",
                servers,
                "-cp",
                "/d/client.jar",
            ]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
            None,
            Some(servers),
        )
        .unwrap();
        let agents: Vec<_> = launch
            .jvm
            .iter()
            .filter(|o| o.starts_with("-javaagent"))
            .collect();
        assert_eq!(agents, [servers]);
        assert_eq!(left_out, ["-javaagent", "-javaagent"]);
        // Without it, the same option stays out.
        let (launch, _) = prepare_with(
            &compiled(&[servers, "-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
            None,
            None,
        )
        .unwrap();
        assert!(!launch.jvm.iter().any(|o| o.starts_with("-javaagent")));
    }

    #[test]
    fn a_launch_without_a_classpath_or_with_junk_is_refused() {
        assert!(
            prepare(
                &compiled(&["-Xmx1G"]),
                Path::new("/r"),
                &[],
                Renderer::Gl4es
            )
            .is_err()
        );
        assert!(prepare(&compiled(&["-cp"]), Path::new("/r"), &[], Renderer::Gl4es).is_err());
        let mut bad = compiled(&["-cp", "/d/client.jar"]);
        bad.game_args.push("a\0b".to_owned());
        assert!(prepare(&bad, Path::new("/r"), &[], Renderer::Gl4es).is_err());
    }

    #[test]
    fn the_launch_reads_as_the_game_process_expects() {
        let (phone, _) = prepare(
            &compiled(&["-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
        )
        .unwrap();
        let mut json: serde_json::Value = serde_json::to_value(&phone).unwrap();
        // The words are checked on their own (the_touch_words_fit_what_the_game_screen_takes).
        assert_eq!(json["touch"]["done"], "Done");
        json.as_object_mut().unwrap().remove("touch");
        assert_eq!(json["links"]["ok"], "Got it");
        json.as_object_mut().unwrap().remove("links");
        assert_eq!(
            json,
            serde_json::json!({
                "version": 4,
                "run": "/r",
                "java": 25,
                "java_home": null,
                "mesa_home": null,
                "natives_home": null,
                "engine_home": null,
                "mod_libraries": [],
                "mod_keys": [],
                "dir": "/data/game",
                "jvm": ENGINE_PROPERTIES,
                "classpath": ["/d/client.jar"],
                "module_path": [],
                "lwjgl2": false,
                "lwjgl_modules": null,
                "main": "net.minecraft.client.main.Main",
                "args": ["--accessToken", "secret"],
                "renderer": "mobileglues",
                "hosts": false,
                "safe_links": false,
                "resolution": 100,
                "pace": {"strong": false, "max_hz": 120, "hot_status": 2, "cool_seconds": 120, "off": [],
                    "hint_setting": 0, "hint_choice": 0},
                "title": "",
                "facts": "",
                "cover": null,
                "tips": [],
                "dark": null,
                "leave_launcher": false,
                "uploads": "",
                "gl_thread": false,
            })
        );
    }

    #[test]
    fn every_link_word_is_in_the_catalogs() {
        for language in ["en", "ru"] {
            let words = LinkWords::for_language(language);
            for key in LINK_WORDS {
                let word = words.0[key];
                assert!(!word.is_empty() && word.len() <= 256, "{language} {key}");
            }
        }
        assert_ne!(
            LinkWords::for_language("ru").0["ok"],
            LinkWords::for_language("en").0["ok"]
        );
    }

    /// The game screen's own source-language words (`LinkWords.ENGLISH` in GameLinkSheet.kt) are
    /// the catalog's, key for key, and its screens for the launcher are
    /// [`SCREENS`] (`GamePlugin.SCREENS`).
    #[test]
    fn the_game_screen_knows_the_same_link_words_and_screens() {
        let sheet = include_str!(
            "../../gen/android/app/src/main/java/to/fenek/launcher/game/GameLinkSheet.kt"
        );
        let english = &sheet[sheet.find("val ENGLISH =").expect("ENGLISH")..];
        let english = &english[..english.find("\n      )").expect("its end")];
        let kotlin: std::collections::BTreeMap<&str, &str> = english
            .lines()
            .filter_map(|line| {
                let (key, word) = line.trim().split_once(" to ")?;
                Some((
                    key.trim_matches('"'),
                    word.trim_end_matches(',').trim_matches('"'),
                ))
            })
            .collect();
        let catalog = LinkWords::for_language("en");
        assert_eq!(kotlin.len(), LINK_WORDS.len());
        for key in LINK_WORDS {
            let word = catalog.0[key].replace('’', "'");
            assert_eq!(kotlin.get(key).copied(), Some(word.as_str()), "{key}");
        }
        let plugin = include_str!(
            "../../gen/android/app/src/main/java/to/fenek/launcher/game/GamePlugin.kt"
        );
        let screens = &plugin[plugin.find("val SCREENS =").expect("SCREENS")..];
        let screens = &screens[..screens.find("\n      )").expect("its end")];
        let kotlin: Vec<&str> = screens.split('"').skip(1).step_by(2).collect();
        assert_eq!(kotlin, SCREENS);
    }

    #[cfg(unix)]
    #[test]
    fn zink_takes_only_a_mesa_folder_of_this_data_root_and_java_21_or_older() {
        const RUNTIMES: &str = "/data/files/runtimes";
        let sum = "ab".repeat(32);
        let mesa = PathBuf::from(format!("{RUNTIMES}/app-mesa/{sum}"));
        let (phone, _) = prepare(
            &compiled(&["-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
        )
        .unwrap();
        let home = "/data/files/runtimes/app/android-arm64/21/jre/abc";
        let on_21 = phone
            .clone()
            .on_java(&Path::new(home).join("bin/java"), Path::new(RUNTIMES))
            .unwrap();
        let zink = on_21
            .clone()
            .with_zink(mesa.clone(), Path::new(RUNTIMES))
            .unwrap();
        assert_eq!(
            (zink.renderer, zink.mesa_home.clone()),
            (Renderer::Zink, Some(mesa.clone()))
        );
        // GameLaunch.kt reads these names.
        let json = serde_json::to_value(&zink).unwrap();
        assert_eq!(json["renderer"], "zink");
        assert_eq!(json["mesa_home"], mesa.to_str().unwrap());
        assert_eq!(
            serde_json::to_value(&on_21).unwrap()["mesa_home"],
            serde_json::Value::Null
        );
        // The APK's own 25 (26.x draws through SDL), and folders that are not ours.
        let on_25 = phone
            .clone()
            .on_java(Path::new(crate::runtime::app::JAVA), Path::new(RUNTIMES))
            .unwrap();
        assert!(on_25.with_zink(mesa, Path::new(RUNTIMES)).is_err());
        for bad in [
            format!("{RUNTIMES}/app-mesa/abc"),
            format!("{RUNTIMES}/app-mesa/{sum}/lib"),
            format!("{RUNTIMES}/app/{sum}"),
            format!("/data/files/instances/x/runtimes/app-mesa/{sum}"),
            format!("{RUNTIMES}/app-mesa/../app-mesa/{sum}"),
            format!("runtimes/app-mesa/{sum}"),
        ] {
            assert!(
                on_21
                    .clone()
                    .with_zink(PathBuf::from(&bad), Path::new(RUNTIMES))
                    .is_err(),
                "{bad}"
            );
        }
    }

    // A phone's paths: Windows takes `/data/...` for relative, as it is there.
    #[cfg(unix)]
    #[test]
    fn a_launch_names_the_java_it_runs_on() {
        const RUNTIMES: &str = "/data/files/runtimes";
        let (phone, _) = prepare(
            &compiled(&["-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Gl4es,
        )
        .unwrap();
        let builtin = phone
            .clone()
            .on_java(Path::new(crate::runtime::app::JAVA), Path::new(RUNTIMES))
            .unwrap();
        assert_eq!((builtin.java, builtin.java_home.clone()), (25, None));
        let home = "/data/files/runtimes/app/android-arm64/8/jre/abc";
        let eight = phone
            .clone()
            .on_java(&Path::new(home).join("bin/java"), Path::new(RUNTIMES))
            .unwrap();
        assert_eq!(
            (eight.java, eight.java_home.clone()),
            (8, Some(PathBuf::from(home)))
        );
        let json = serde_json::to_value(&eight).unwrap();
        assert_eq!(
            (json["java"].clone(), json["java_home"].clone()),
            (8.into(), home.into())
        );
        // Not ours, a 25 that is not the APK's, an unknown major, a relative path.
        for java in [
            "/usr/bin/java",
            "/data/files/runtimes/app/android-arm64/25/jre/abc/bin/java",
            "/data/files/runtimes/app/android-arm64/11/jre/abc/bin/java",
            "/data/files/runtimes/other/android-arm64/8/jre/abc/bin/java",
            "runtimes/app/android-arm64/8/jre/abc/bin/java",
            "/data/files/runtimes/app/android-arm64/8/jre/abc/bin/sh",
            // The same shape in a game folder, or walking out of the runtimes.
            "/data/files/instances/x/runtimes/app/android-arm64/8/jre/abc/bin/java",
            "/data/files/runtimes/app/android-arm64/8/../../../../../x/runtimes/app/a/8/j/c/bin/java",
        ] {
            assert!(
                phone
                    .clone()
                    .on_java(Path::new(java), Path::new(RUNTIMES))
                    .is_err(),
                "{java}"
            );
        }
        // Java 8 has no module path and no `--` options.
        let mut modular = phone.clone();
        modular.module_path.push("/d/bsl.jar".into());
        assert!(
            modular
                .on_java(&Path::new(home).join("bin/java"), Path::new(RUNTIMES))
                .is_err()
        );
        let mut opened = phone.clone();
        opened
            .jvm
            .push("--add-opens=java.base/java.lang=ALL-UNNAMED".into());
        let err = opened
            .clone()
            .on_java(&Path::new(home).join("bin/java"), Path::new(RUNTIMES))
            .unwrap_err();
        assert_eq!(err.code, ErrorCode::UnsupportedPlatform);
        // Unless the version says that a Java may not know them, as Forge 1.16.5 does.
        let mut forge = opened.clone();
        forge.jvm.push(IGNORE_UNKNOWN.into());
        let newer = Path::new("/data/files/runtimes/app/android-arm64/17/jre/a/bin/java");
        let kept = forge.clone().on_java(newer, Path::new(RUNTIMES)).unwrap();
        assert_eq!(kept.jvm, forge.jvm);
        let eight = forge
            .clone()
            .on_java(&Path::new(home).join("bin/java"), Path::new(RUNTIMES))
            .unwrap();
        assert!(eight.jvm.iter().any(|o| o == IGNORE_UNKNOWN));
        assert!(!eight.jvm.iter().any(|o| o.starts_with("--")));
        forge.module_path.push("/d/bsl.jar".into());
        assert!(
            forge
                .on_java(&Path::new(home).join("bin/java"), Path::new(RUNTIMES))
                .is_err()
        );
        assert!(
            opened
                .on_java(
                    &Path::new("/data/files/runtimes/app/android-arm64/17/jre/a").join("bin/java"),
                    Path::new(RUNTIMES),
                )
                .is_ok()
        );
    }

    // An applet before 1.6 needs the Caciocavallo of its Java 8 (stage 5).
    #[cfg(unix)]
    #[test]
    fn an_applet_runs_only_on_a_java_8_with_caciocavallo() {
        let dir = tempfile::tempdir().unwrap();
        let runtimes = dir.path().join("runtimes");
        let home = runtimes.join("app/android-arm64/8/jre/abc");
        let java = home.join("bin/java");
        std::fs::create_dir_all(home.join("lib")).unwrap();
        let (mut phone, _) = prepare(
            &compiled(&["-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Gl4es,
        )
        .unwrap();
        // A game that is not an applet does not ask for it.
        assert!(phone.clone().on_java(&java, &runtimes).is_ok());
        phone.applet = true;
        let err = phone.clone().on_java(&java, &runtimes).unwrap_err();
        assert_eq!(err.code, ErrorCode::UnsupportedPlatform);
        // A folder of that name is not the jar.
        std::fs::create_dir_all(home.join(CACIO_JAR)).unwrap();
        assert!(phone.clone().on_java(&java, &runtimes).is_err());
        std::fs::remove_dir(home.join(CACIO_JAR)).unwrap();
        std::fs::write(home.join(CACIO_JAR), b"PK").unwrap();
        let eight = phone.clone().on_java(&java, &runtimes).unwrap();
        assert!(eight.applet);
        // It is not sent: the game process gives every Java 8 game the AWT.
        assert!(
            serde_json::to_value(&eight)
                .unwrap()
                .get("applet")
                .is_none()
        );
    }

    #[test]
    fn the_applets_before_1_6_are_known_by_their_tweaker() {
        let wrapper = "net.minecraft.launchwrapper.Launch";
        for tweaker in APPLET_TWEAKERS {
            let args = ["--tweakClass".to_owned(), (*tweaker).to_owned()];
            assert!(applet(wrapper, &args));
            assert!(!applet("net.minecraft.client.main.Main", &args));
        }
        let forge = [
            "--tweakClass".to_owned(),
            "net.minecraftforge.fml.common.launcher.FMLTweaker".to_owned(),
        ];
        assert!(!applet(wrapper, &forge));
        // A tweaker's name inside another argument is not the tweaker.
        let joined = ["--tweakClass=net.minecraft.launchwrapper.AlphaVanillaTweaker".to_owned()];
        assert!(!applet(wrapper, &joined));
        assert!(!applet(wrapper, &[]));
    }

    #[test]
    fn a_loaders_module_layer_passes_with_its_own_options_only() {
        // NeoForge 21.4's own shape: `-p` and the module options with their values apart.
        // Joined as the launch is on this computer (`;` on Windows).
        let sep = crate::storage::paths::CLASSPATH_SEPARATOR;
        let modules = format!("/d/bsl.jar{sep}/d/sjh.jar{sep}{sep}/d/org/lwjgl/lwjgl.jar");
        let (phone, left_out) = prepare(
            &compiled(&[
                "-DlibraryDirectory=/d/libraries",
                "-p",
                &modules,
                "--add-modules",
                "ALL-MODULE-PATH",
                "--add-opens",
                "java.base/java.util.jar=cpw.mods.securejarhandler",
                "--add-exports=jdk.naming.dns/com.sun.jndi.dns=java.naming",
                "--add-opens",
                "java.base/x y",
                "--add-reads=java.base=ALL-UNNAMED",
                "--patch-module",
                "java.base=/sdcard/evil.jar",
                "--add-exports=java.base/x;id",
                "-cp",
                "/d/client.jar",
            ]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
        )
        .unwrap();
        assert_eq!(phone.module_path, ["/d/bsl.jar", "/d/sjh.jar"]);
        assert_eq!(
            phone.jvm,
            [
                ENGINE_PROPERTIES[0],
                ENGINE_PROPERTIES[1],
                "-DlibraryDirectory=/d/libraries",
                "--add-modules=ALL-MODULE-PATH",
                "--add-opens=java.base/java.util.jar=cpw.mods.securejarhandler",
                "--add-exports=jdk.naming.dns/com.sun.jndi.dns=java.naming",
            ]
        );
        assert_eq!(
            left_out,
            [
                "--add-opens",
                "--add-reads",
                "--patch-module",
                "java.base",
                "--add-exports"
            ]
        );
        // A module option without its value is a launch that is not right.
        for broken in [&["-p"][..], &["--add-opens"][..]] {
            assert!(prepare(&compiled(broken), Path::new("/r"), &[], Renderer::Gl4es).is_err());
        }
        assert_eq!(module_option("--add-modules", ""), None);
        assert_eq!(module_option("--add-modules", &"a".repeat(513)), None);
        assert_eq!(module_option("--limit-modules", "java.base"), None);
    }

    #[test]
    fn exit_codes_are_read_and_junk_is_none() {
        assert_eq!(exit_code("0\n"), Some(0));
        assert_eq!(exit_code("-1"), Some(-1));
        assert_eq!(exit_code("134"), Some(134));
        assert_eq!(exit_code(""), None);
        assert_eq!(exit_code("x"), None);
    }

    #[test]
    fn the_start_screen_shows_one_bounded_line() {
        assert_eq!(shown_text("  My\nworld\u{7}  1 "), "My world 1");
        assert_eq!(shown_text(&"я".repeat(200)).chars().count(), SHOWN_CHARS);
        assert_eq!(shown_text("\u{0}\t"), "");
    }

    #[test]
    fn the_start_facts_say_how_the_game_draws() {
        let (mut phone, _) = prepare(
            &compiled(&["-cp", "/d/client.jar"]),
            Path::new("/r"),
            &[],
            Renderer::Mobileglues,
        )
        .unwrap();
        assert_eq!(
            start_facts("Minecraft 1.21.4", &phone, PhoneRendererChoice::Auto),
            "Minecraft 1.21.4"
        );
        assert_eq!(
            start_facts("Minecraft 1.21.4", &phone, PhoneRendererChoice::Mobileglues),
            "Minecraft 1.21.4 · MobileGlues"
        );
        phone.renderer = Renderer::Gl4es;
        assert_eq!(
            start_facts("Minecraft 1.16.5", &phone, PhoneRendererChoice::Gl4es),
            "Minecraft 1.16.5 · GL4ES"
        );
        assert_eq!(
            start_facts("Minecraft 1.16.5", &phone, PhoneRendererChoice::Auto),
            "Minecraft 1.16.5"
        );
        phone.renderer = Renderer::Mobileglues;
        phone.args = vec!["--graphicsBackend".into(), "vulkan".into()];
        assert_eq!(
            start_facts("Minecraft 26.3", &phone, PhoneRendererChoice::Auto),
            "Minecraft 26.3 · Vulkan"
        );
        phone.args = vec!["--graphicsBackend=opengl".into()];
        assert_eq!(
            start_facts("Minecraft 26.3", &phone, PhoneRendererChoice::Auto),
            "Minecraft 26.3 · OpenGL"
        );
        phone.args = vec!["--graphicsBackend".into(), "<b>".into()];
        assert_eq!(
            start_facts("Minecraft 26.3", &phone, PhoneRendererChoice::Auto),
            "Minecraft 26.3"
        );
        phone.renderer = Renderer::Zink;
        assert_eq!(
            start_facts("Minecraft 1.20.1", &phone, PhoneRendererChoice::Zink),
            "Minecraft 1.20.1 · Zink"
        );
    }

    #[test]
    fn phone_renderer_choice_resolves_and_guards_modern_java() {
        use crate::loader::LoaderKind;
        // Auto mirrors Renderer::for_game.
        assert_eq!(
            Renderer::resolve(PhoneRendererChoice::Auto, 21, Some(LoaderKind::Fabric)),
            Renderer::Mobileglues
        );
        assert_eq!(
            Renderer::resolve(PhoneRendererChoice::Auto, 8, None),
            Renderer::Gl4es
        );
        assert_eq!(
            Renderer::resolve(PhoneRendererChoice::Auto, 21, Some(LoaderKind::Cleanroom)),
            Renderer::Gl4es
        );
        // Explicit built-in overrides.
        assert_eq!(
            Renderer::resolve(PhoneRendererChoice::Mobileglues, 8, None),
            Renderer::Mobileglues
        );
        assert_eq!(
            Renderer::resolve(PhoneRendererChoice::Gl4es, 8, Some(LoaderKind::Forge)),
            Renderer::Gl4es
        );
        // GL4ES stands only on a game it draws: 1.17 and newer ask for OpenGL 3.2 and
        // ended on their first shader with it, so there the choice reads as Auto.
        for (major, loader) in [
            (16, None),
            (17, Some(LoaderKind::Fabric)),
            (21, None),
            (25, None),
        ] {
            assert_eq!(
                Renderer::resolve(PhoneRendererChoice::Gl4es, major, loader),
                Renderer::Mobileglues,
                "Java {major}"
            );
            assert_eq!(
                PhoneRendererChoice::Gl4es.for_game(Some(major), loader),
                PhoneRendererChoice::Auto
            );
        }
        assert_eq!(
            PhoneRendererChoice::Gl4es.for_game(Some(21), Some(LoaderKind::Cleanroom)),
            PhoneRendererChoice::Gl4es
        );
        // Kept while the game's Java is not known, and no other choice changes.
        assert_eq!(
            PhoneRendererChoice::Gl4es.for_game(None, None),
            PhoneRendererChoice::Gl4es
        );
        assert_eq!(
            PhoneRendererChoice::Mobileglues.for_game(Some(8), None),
            PhoneRendererChoice::Mobileglues
        );
        // Zink uses for_game as its base fallback before phone_mesa upgrades it.
        assert_eq!(
            Renderer::resolve(PhoneRendererChoice::Zink, 21, None),
            Renderer::Mobileglues
        );
        assert_eq!(
            Renderer::resolve(PhoneRendererChoice::Zink, 8, None),
            Renderer::Gl4es
        );
        // Cleanroom and lwjgl3ify open their window through SDL, which has no zink.
        for loader in [LoaderKind::Cleanroom, LoaderKind::Lwjgl3ify] {
            assert_eq!(
                PhoneRendererChoice::Zink.for_game(Some(21), Some(loader)),
                PhoneRendererChoice::Auto
            );
        }
        assert_eq!(
            PhoneRendererChoice::Zink.for_game(Some(17), Some(LoaderKind::Forge)),
            PhoneRendererChoice::Zink
        );
        // Offered gate: phone only, pre-26.2, no 26.2+ graphics selector.
        let plain = crate::graphics::Record::default();
        assert!(!PhoneRendererChoice::offered_for(false, Some(21), plain));
        assert!(PhoneRendererChoice::offered_for(true, Some(21), plain));
        assert!(PhoneRendererChoice::offered_for(true, None, plain));
        assert!(!PhoneRendererChoice::offered_for(true, Some(25), plain));
        assert!(!PhoneRendererChoice::offered_for(
            true,
            Some(21),
            crate::graphics::Record {
                phone: true,
                ..plain
            }
        ));
        assert!(!PhoneRendererChoice::offered_for(
            true,
            Some(21),
            crate::graphics::Record {
                offered: true,
                ..plain
            }
        ));
        // Lenient deserialization falls back to Auto on unknown or corrupt values.
        #[derive(Deserialize)]
        struct Holder {
            #[serde(default, deserialize_with = "PhoneRendererChoice::read_lenient")]
            phone_renderer: PhoneRendererChoice,
        }
        let ok: Holder = serde_json::from_str(r#"{"phone_renderer":"gl4es"}"#).unwrap();
        assert_eq!(ok.phone_renderer, PhoneRendererChoice::Gl4es);
        let bad: Holder = serde_json::from_str(r#"{"phone_renderer":"custom.so"}"#).unwrap();
        assert_eq!(bad.phone_renderer, PhoneRendererChoice::Auto);
        let num: Holder = serde_json::from_str(r#"{"phone_renderer":42}"#).unwrap();
        assert_eq!(num.phone_renderer, PhoneRendererChoice::Auto);
    }

    #[test]
    fn the_touch_words_fit_what_the_game_screen_takes() {
        assert_eq!(
            TouchWords::for_language("zz"),
            TouchWords::for_language("en")
        );
        for language in ["en", "ru", "ar", "zz"] {
            let words = TouchWords::for_language(language);
            let json = serde_json::to_value(&words).unwrap();
            let object = json.as_object().unwrap();
            // The names TouchWords.from reads in TouchLayout.kt.
            for name in [
                "done",
                "show",
                "remove",
                "size",
                "seen",
                "add",
                "blocked",
                "libraryHint",
                "addKey",
                "keysMouse",
                "keysKeys",
                "mouseKeys",
                "keySpace",
                "keyMode",
                "keyModes",
                "keyLabel",
                "keyWhere",
                "keyWheres",
                "keyTogether",
                "layouts",
                "reset",
                "hint",
                "presets",
                "forAll",
                "keptForAll",
                "copyCode",
                "pasteCode",
                "copied",
                "notCode",
                "names",
                "settings",
                "schemes",
                "sensitivity",
                "holdTime",
                "opacity",
                "invertLook",
                "vibration",
                "sneakHold",
                "leftHanded",
                "resolution",
                "screenRate",
                "screenRates",
                "rateNow",
                "hertz",
                "rateHot",
                "rateSaver",
                "ratePhone",
                "rateHow",
                "rateHowLead",
                "rateHowSteps",
                "rateSettings",
                "rateChoices",
                "rateOpen",
                "undo",
                "library",
                "gyroWhen",
                "gyroModes",
                "gyroSensitivity",
                "gyroSteer",
                "gyroSteers",
                "gyroInvert",
                "gyroSteady",
                "gyroHelp",
                "gamepadTitle",
                "gamepadLook",
                "gamepadPointer",
                "gamepadDead",
                "gamepadInvert",
                "gamepadLeftHanded",
                "gamepadNintendo",
                "gamepadButtons",
                "gamepadPress",
                "gamepadOwn",
                "gamepadCopy",
                "gamepadPaste",
                "gamepadNotCode",
                "gamepadNotKept",
                "gamepadActions",
                "calibrate",
                "calibration",
                "calibrateHint",
                "calibrated",
                "calibrateMoved",
                "calibrateFew",
                "calibrateAgain",
                "wizardMove",
                "wizardHand",
                "rightHanded",
                "wizardSize",
                "sizes",
                "skip",
                "next",
                "back",
                "play",
                "showFps",
                "captions",
                "gigabytes",
                "decimal",
                "fpsHot",
                "fpsMemory",
                "fpsHeavy",
                "lowerResolution",
                "inMenus",
                "pointerFinger",
                "pointerArrow",
                "pointerSize",
                "pointerSizes",
                "pointerSpeed",
                "pointerSnap",
                "pointerHint",
                "starting",
                "stuck",
                "stop",
                "filesDamaged",
                "javaStartFailed",
            ] {
                assert!(object.contains_key(name), "{language} {name}");
            }
            // The decimal mark TouchWords.from takes, and the FPS counter's words within
            // its bounds (128 characters, twice that for longer lines).
            assert!(
                matches!(words.decimal, "." | "," | "\u{066b}"),
                "{language}"
            );
            for word in [
                words.show_fps,
                words.captions,
                words.gigabytes,
                words.lower_resolution,
                words.starting,
                words.stuck,
                words.stop,
            ] {
                assert!(word.chars().count() <= 128, "{language} {word}");
            }
            for word in [
                words.fps_hot,
                words.fps_memory,
                words.fps_heavy,
                words.rate_phone,
                words.rate_how_lead,
                words.files_damaged,
                words.java_start_failed,
            ] {
                assert!(word.chars().count() <= 256, "{language} {word}");
            }
            // The refresh rate window's words: the steps keep their places to fill.
            for word in [words.rate_how, words.rate_open]
                .iter()
                .chain(&words.rate_how_steps)
                .chain(&words.rate_settings)
                .chain(&words.rate_choices)
            {
                assert!(word.chars().count() <= 128, "{language} {word}");
            }
            assert!(words.rate_phone.contains("{hz}"), "{language}");
            assert!(
                words.rate_how_lead.contains("{asked}") && words.rate_how_lead.contains("{now}")
            );
            assert!(words.rate_how_steps[1].contains("{setting}"), "{language}");
            assert!(words.rate_how_steps[2].contains("{choice}"), "{language}");
            // The control ids TouchControls.kt names (TouchWords.NAMES).
            let names = object["names"].as_object().unwrap();
            for id in [
                "pause",
                "chat",
                "view",
                "more",
                "pad",
                "sneak",
                "attack",
                "use",
                "jump",
                "sprint",
                "inventory",
                "drop",
                "swap",
                "players",
                "pick",
                "screenshot",
                "hideHud",
                "keyboard",
                "edit",
                "controls",
                "rightClick",
                "shiftClick",
                "invite",
                "gyro",
                "pointer",
                "swimDown",
                "flyDown",
                "dismount",
                "mods",
            ] {
                assert!(names.contains_key(id), "{language} names {id}");
            }
            assert_eq!(names.len(), 29, "{language}");
            // TouchWords.from takes these lists only when they are as long as the choices.
            assert_eq!(
                object["gyroModes"].as_array().unwrap().len(),
                3,
                "{language}"
            );
            assert_eq!(
                object["gyroSteers"].as_array().unwrap().len(),
                2,
                "{language}"
            );
            assert_eq!(object["schemes"].as_array().unwrap().len(), 3, "{language}");
            assert_eq!(object["sizes"].as_array().unwrap().len(), 3, "{language}");
            assert_eq!(
                object["pointerSizes"].as_array().unwrap().len(),
                3,
                "{language}"
            );
            // TouchWords.from takes the presets only when there are as many as layouts.
            assert_eq!(object["presets"].as_array().unwrap().len(), 7, "{language}");
            for (name, value) in object {
                let texts: Vec<&str> = match value {
                    serde_json::Value::Array(list) => {
                        list.iter().map(|v| v.as_str().unwrap()).collect()
                    }
                    serde_json::Value::Object(map) => {
                        map.values().map(|v| v.as_str().unwrap()).collect()
                    }
                    other => vec![other.as_str().unwrap()],
                };
                let most = if [
                    "hint",
                    "copied",
                    "notCode",
                    "keptForAll",
                    "blocked",
                    "libraryHint",
                    "calibrateMoved",
                    "calibrateFew",
                    "pointerHint",
                    "rateHot",
                    "rateSaver",
                    "ratePhone",
                    "rateHowLead",
                    "fpsHot",
                    "fpsMemory",
                    "fpsHeavy",
                    "gamepadNintendo",
                    "gamepadOwn",
                    "gamepadNotCode",
                    "gamepadNotKept",
                    "filesDamaged",
                    "javaStartFailed",
                ]
                .contains(&name.as_str())
                {
                    256
                } else {
                    128
                };
                for text in texts {
                    assert!(!text.trim().is_empty(), "{language} {name}");
                    assert!(text.encode_utf16().count() <= most, "{language} {name}");
                    assert!(!text.chars().any(char::is_control), "{language} {name}");
                }
            }
        }
        assert_eq!(TouchWords::for_language("ru-RU").done, "Готово");
        assert_eq!(TouchWords::for_language("").done, "Done");
    }

    #[test]
    fn a_loaders_own_loading_window_is_turned_off_and_nothing_else() {
        // No file yet: the one key.
        assert_eq!(
            early_window_off("").as_deref(),
            Some("earlyWindowControl = false\n")
        );
        // Said already, with a comment or spaces: left as it is.
        assert_eq!(early_window_off("earlyWindowControl = false\n"), None);
        assert_eq!(
            early_window_off("  earlyWindowControl=false # off\nmaxThreads = -1\n"),
            None
        );
        // On: only that line changes.
        assert_eq!(
            early_window_off("maxThreads = -1\nearlyWindowControl = true\nversionCheck = true")
                .as_deref(),
            Some("maxThreads = -1\nearlyWindowControl = false\nversionCheck = true\n")
        );
        // Missing, with a table: the key goes above it, not inside.
        assert_eq!(
            early_window_off("maxThreads = -1\n[dependencyOverrides]\n").as_deref(),
            Some("earlyWindowControl = false\nmaxThreads = -1\n[dependencyOverrides]\n")
        );
        // A look-alike key is not it; a second copy goes.
        assert_eq!(
            early_window_off("earlyWindowControlX = true\n").as_deref(),
            Some("earlyWindowControl = false\nearlyWindowControlX = true\n")
        );
        assert_eq!(
            early_window_off("earlyWindowControl = true\nearlyWindowControl = true\n").as_deref(),
            Some("earlyWindowControl = false\n")
        );
    }

    #[test]
    fn the_loaders_settings_file_is_written_only_when_it_is_its_own() {
        let dir = tempfile::tempdir().unwrap();
        assert!(no_early_window(dir.path()).unwrap());
        let path = dir.path().join(FML_CONFIG);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "earlyWindowControl = false\n"
        );
        assert!(!no_early_window(dir.path()).unwrap());
        // Not text, or too large: left alone.
        std::fs::write(&path, [0xff, 0xfe, 0x00]).unwrap();
        assert!(!no_early_window(dir.path()).unwrap());
        std::fs::write(&path, "#".repeat(FML_CONFIG_MAX as usize + 1)).unwrap();
        assert!(!no_early_window(dir.path()).unwrap());
    }

    #[test]
    fn a_phones_graphics_chip_goes_by_its_family() {
        for (name, family) in [
            ("Adreno (TM) 720", "adreno-7xx"),
            ("Adreno (TM) 610", "adreno-6xx"),
            ("Adreno (TM) 702", "adreno-6xx"),
            ("Adreno (TM) 830", "adreno-8xx"),
            ("Adreno (TM) 506", "adreno-5xx"),
            ("Adreno (TM) 330", "adreno-old"),
            ("Mali-G52 MC2", "mali-bifrost"),
            ("Mali-G57 MC2", "mali-valhall"),
            ("Mali-G615 MC2", "mali-valhall"),
            ("Mali-G720-Immortalis MC12", "mali-5th"),
            ("Immortalis-G925", "mali-5th"),
            ("Mali-G1-Ultra", "mali-5th"),
            ("Mali-T880", "mali-midgard"),
            ("Mali-400 MP", "mali-old"),
            ("PowerVR Rogue GE8320", "powervr"),
            ("IMG BXM-8-256", "powervr"),
            ("IMG DXT-48-1536", "powervr"),
            ("Samsung Xclipse 940", "xclipse"),
            ("Maleoon 910", "maleoon"),
            ("llvmpipe (LLVM 17.0.6, 128 bits)", "other"),
            ("", "unknown"),
            ("   ", "unknown"),
        ] {
            assert_eq!(gpu_family(name), family, "{name}");
            assert!(GPU_FAMILIES.contains(&family));
        }
        let device = Device::new(
            "Adreno (TM) 720\u{0}\n<script>",
            "OpenGL ES 3.2 V@0502.0",
            34,
        );
        assert_eq!(device.gpu_name, "Adreno (TM) 720<script>");
        assert_eq!(device.gpu, "adreno-7xx");
        assert_eq!(Device::new(&"x".repeat(500), "", 1000).gpu_name.len(), 96);
        assert_eq!(Device::new("", "", 1000).android, 0);
    }

    #[test]
    fn a_chromebook_and_an_emulator_are_counted_apart_from_the_phones() {
        let device = |chromebook, x86| Device::new("Mali-G57", "", 33).on(chromebook, x86);
        assert_eq!(device(false, false).run_word(), "mali-valhall");
        assert_eq!(device(true, false).run_word(), "chromebook-arm");
        assert_eq!(device(true, true).run_word(), "chromebook-x86");
        assert_eq!(device(false, true).run_word(), "emulator-x86");
        // The chip's family stays for what is chosen by it.
        assert_eq!(device(true, true).gpu, "mali-valhall");
        for (chromebook, x86) in [(true, false), (true, true), (false, true)] {
            assert!(HOSTS.contains(&device(chromebook, x86).run_word()));
        }
    }

    #[test]
    fn a_game_put_away_is_no_crash() {
        let exit = |reason: &str, importance: &str| PhoneExit {
            reason: reason.to_owned(),
            importance: importance.to_owned(),
            ..PhoneExit::default()
        };
        assert!(exit("user", "foreground").put_away());
        assert!(exit("other", "cached").put_away());
        assert!(exit("signaled", "service").put_away());
        // On the screen, or nobody knows where: something ended a game being played.
        for (reason, importance) in [
            ("other", "foreground"),
            ("other", ""),
            ("signaled", "foreground_service"),
            ("low_memory", "cached"),
            ("crash_native", "cached"),
            ("anr", "cached"),
        ] {
            assert!(
                !exit(reason, importance).put_away(),
                "{reason} {importance}"
            );
        }
    }

    #[test]
    fn androids_exit_reason_keeps_words_signals_and_file_names_only() {
        let exit = PhoneExit {
            reason: "crash_native".to_owned(),
            signal: 11,
            frames: vec![
                "libGLESv2_adreno.so".to_owned(),
                "/vendor/lib64/egl/libgsl.so".to_owned(),
                "lib name with spaces.so".to_owned(),
                String::new(),
            ],
            pss_mib: 900,
            rss_mib: 5_000_000,
            importance: "foreground_service".to_owned(),
        }
        .checked()
        .unwrap();
        assert_eq!(exit.frames, ["libGLESv2_adreno.so", "?", "?", "?"]);
        assert_eq!(exit.signal, 11);
        // Its memory stays a number within a terabyte, its importance a known word.
        assert_eq!((exit.pss_mib, exit.rss_mib), (900, 1 << 20));
        assert_eq!(exit.importance, "foreground_service");
        let many = PhoneExit {
            reason: "low_memory".to_owned(),
            signal: 999,
            frames: vec!["libc.so".to_owned(); 50],
            importance: "very important; rm".to_owned(),
            ..PhoneExit::default()
        }
        .checked()
        .unwrap();
        assert_eq!((many.signal, many.frames.len()), (0, 8));
        assert!(many.importance.is_empty());
        for junk in ["", "LOW_MEMORY", "low_memory; rm", "crash_native\n"] {
            let exit = PhoneExit {
                reason: junk.to_owned(),
                ..PhoneExit::default()
            };
            assert!(exit.checked().is_none(), "{junk:?}");
        }
        let dir = tempfile::tempdir().unwrap();
        assert!(PhoneExit::read(dir.path()).is_none());
        std::fs::write(dir.path().join(EXIT_REASON_FILE), r#"{"reason":"anr"}"#).unwrap();
        assert_eq!(PhoneExit::read(dir.path()).unwrap().reason, "anr");
        std::fs::write(dir.path().join(EXIT_REASON_FILE), "x".repeat(20_000)).unwrap();
        assert!(PhoneExit::read(dir.path()).is_none());
    }
}

#[cfg(test)]
mod launcher_exit_tests {
    use super::*;

    #[test]
    fn the_launchers_own_exit_keeps_only_names() {
        let exit: LauncherExit = serde_json::from_value(serde_json::json!({
            "reason": "anr",
            "signal": 0,
            "frames": [],
            "javaFrames": ["android.os.MessageQueue.nativePollOnce", "to.fenek.launcher.X.y", "/data/app/secret"],
            "exception": "java.lang.IllegalStateException: with a message"
        }))
        .unwrap();
        let exit = exit.checked().expect("valid");
        assert_eq!(exit.java_frames[2], "?");
        assert_eq!(exit.exception, None, "a message never passes");
        assert!(!exit.quiet(), "an ANR is the launcher's to fix");
        assert!(exit.text().contains("    at to.fenek.launcher.X.y"));
        let junk: LauncherExit =
            serde_json::from_value(serde_json::json!({ "reason": "nope" })).unwrap();
        assert_eq!(junk.checked(), None);
        for (importance, quiet) in [("cached", true), ("service", true), ("foreground", false)] {
            let exit: LauncherExit = serde_json::from_value(
                serde_json::json!({ "reason": "resources", "importance": importance }),
            )
            .unwrap();
            let exit = exit.checked().unwrap();
            assert_eq!(exit.quiet(), quiet, "{importance}");
            assert!(exit.text().contains(importance));
        }
        for reason in ["low_memory", "freezer", "package_updated"] {
            let exit: LauncherExit =
                serde_json::from_value(serde_json::json!({ "reason": reason })).unwrap();
            assert!(exit.checked().unwrap().quiet(), "{reason}");
        }
    }
}
