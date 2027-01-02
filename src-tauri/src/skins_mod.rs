//! Fenek Skins in the game (stage 8).
//!
//! When an installation starts, the launcher adds its skins mod: the jar for
//! the game version and loader goes into `<game>/mods/` (Fabric, Quilt,
//! NeoForge, Forge), or the Java agent is passed with `-javaagent` (no loader).
//! The jars are this repository's GitHub release `skins-mod-v<version>`, which
//! players download only from upd.lapi.sh, never from GitHub, and are pinned by
//! SHA-256 and size: here in [`JARS`], or in the signed list
//! on upd.lapi.sh ([`list`]), which brings a newer mod version without a new
//! launcher. Those two are the only lists of what may reach a game. A jar is downloaded once into [`MANAGED_DIR`], shared by
//! every installation, and checked again each time before it is used.
//!
//! Nothing here can stop a launch: a jar that cannot be had means the game
//! starts without it. In `mods/` only the launcher's own files
//! (`fenekskins-*.jar`) are ever written or removed. Nothing about the
//! player is logged.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;

use sha2::{Digest as _, Sha256 as Sha256Hasher};
use uuid::Uuid;

use crate::download::transport::HttpTransport;
use crate::download::{
    CancelToken, Digest, DownloadRequest, Executor, ExecutorConfig, NoProgress,
    resolve_managed_path,
};
use crate::loader::LoaderKind;
use crate::net::SourcePolicy;
use crate::storage::paths::{DataRoot, Sha256};

/// The mod's version these jars are (`mod/VERSION`).
pub const MOD_VERSION: &str = "1.0.79";
/// The first mod version that writes `menu` for `-Dfenekskins.probe` when the
/// game shows its menu, then closes the game. Agents start the mod only
/// with the first skin, but a search needs a loader, whose jars all probe.
pub const PROBE_FROM: Option<&str> = Some("0.8.5");

/// What a chosen skins mod jar supports for a specific game version and loader
///
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub probe: bool,
    pub touch: bool,
    pub guard: bool,
    pub world_probe: bool,
    pub parental: bool,
}

/// Whether `version` is `from` or later.
fn version_at_least(version: &str, from: Option<&str>) -> bool {
    from.is_some_and(|from| {
        mod_meta::compare(version, from).is_some_and(|o| o != std::cmp::Ordering::Less)
    })
}

/// Whether the skins mod in a game of `game` says when the menu is shown.
pub fn probes(game: &str) -> bool {
    probes_with(list::active(None).as_ref(), game)
}

/// Like [`probes`], against a specific verified signed list when present.
pub fn probes_with(listed: Option<&list::List>, game: &str) -> bool {
    if let Some(list) = usable_list(listed) {
        let mut matched = list
            .jars
            .iter()
            .filter(|j| j.games.iter().any(|g| g == game))
            .peekable();
        if matched.peek().is_some() {
            return matched.any(|j| match j.features.as_deref() {
                Some(flags) => flags.iter().any(|f| f == "probe"),
                None => version_at_least(&list.version, PROBE_FROM),
            });
        }
        return version_at_least(&list.version, PROBE_FROM);
    }
    version_at_least(MOD_VERSION, PROBE_FROM)
}

/// The first mod version that says what the player could see for themselves on a
/// phone (stage 4: in water, flying, riding, a living thing under the
/// crosshair) for `-Dfenekskins.touch`; the touch controls show their buttons
/// by it. `None` until a release that does is pinned.
pub const TOUCH_FROM: Option<&str> = Some("0.8.6");
/// The property and the run's file it names (`<run>/touch`), read by the game
/// screen (`GameActivity.kt`).
pub const TOUCH_PROPERTY: &str = "fenekskins.touch";
pub const TOUCH_FILE: &str = "touch";

/// Whether the active skins mod says the player's state to the touch controls.
pub fn touches() -> bool {
    touches_with(list::active(None).as_ref())
}

/// Like [`touches`], against a specific verified signed list when present.
pub fn touches_with(listed: Option<&list::List>) -> bool {
    if let Some(list) = usable_list(listed) {
        let has_explicit = list.jars.iter().any(|j| j.features.is_some());
        if has_explicit {
            return list.jars.iter().any(|j| {
                j.features
                    .as_deref()
                    .is_some_and(|flags| flags.iter().any(|f| f == "touch"))
            });
        }
        return version_at_least(&list.version, TOUCH_FROM);
    }
    version_at_least(MOD_VERSION, TOUCH_FROM)
}

/// The first mod version with the guard of "Stop the broken thing" (variant C,
/// [`crate::guard`]): 0.8.8, the release that brought it.
pub const GUARD_FROM: Option<&str> = Some("0.8.8");
/// `-Dfenekskins.skins=off`: the mod is in the game only for the guard, as the
/// installation's skins are off, and draws no skin.
pub const SKINS_OFF: &str = "-Dfenekskins.skins=off";
/// Bands whose jars had no guard before [`GUARD_ALL_FROM`]: before 1.16.5, where the game
/// ticks things otherwise (Forge 1.7.10 to 1.12.2 have it from [`LEGACY_GUARD_FROM`], agents
/// from [`AGENT_GUARD_FROM`]).
const UNGUARDED: &[&str] = &[
    "1.15.2-1.16.4",
    "1.15-1.15.1",
    "1.14-1.14.4",
    "1.14.2-1.14.4",
    "1.13.2",
    "1.12.2",
    "1.11.2",
    "1.10.2",
    "1.9.4",
    "1.8.9",
    "1.7.10",
];

/// The first mod version whose Forge jars for 1.7.10 to 1.12.2 have the guard, as a
/// coremod (stage 5): 0.8.9, the release that brought it.
pub const LEGACY_GUARD_FROM: Option<&str> = Some("0.8.9");
/// Those Forge builds' labels.
const LEGACY_FORGE: &[&str] = &["1.12.2", "1.11.2", "1.10.2", "1.9.4", "1.8.9", "1.7.10"];

/// The first mod version whose guard runs in 1.16 (stage 5): its log goes through
/// Log4j, which 1.16 has (SLF4J came with 1.17), for Forge 1.16.5, and its Fabric jar for
/// 1.15.2 to 1.20.1 guards 1.16 to 1.16.5, where the level ticks each tickable block
/// entity itself: 0.8.9, the release that brought it.
pub const GUARD_1_16_FROM: Option<&str> = Some("0.8.9");

/// The first mod version whose Java agents from 1.16 on and from 1.7.10 to 1.12.2, the game
/// with no loader, have the guard (stage 5): `GuardAgent` swaps the ticks' calls as the loaders' Mixins
/// redirect them. Not under OptiFine: 0.8.9, the release that brought it.
pub const AGENT_GUARD_FROM: Option<&str> = Some("0.8.9");

/// The first mod version whose every jar has the guard, 1.13.2 to 1.15.2 included, but
/// LabyMod's agent. Not in [`FEATURES_FROM`]: a list going back below it only takes the guard
/// away from those releases.
pub const GUARD_ALL_FROM: Option<&str> = Some("1.0.81");

/// Whether the pinned mod is `from` or later.
fn released(from: Option<&str>) -> bool {
    version_at_least(MOD_VERSION, from)
}

/// Capabilities of the jar that [`choose`] selects for this game and loader.
pub fn capabilities_for(
    listed: Option<&list::List>,
    game: &str,
    loader: Option<LoaderKind>,
) -> Capabilities {
    choose(JARS, listed, game, loader)
        .map(|pick| pick.capabilities)
        .unwrap_or_default()
}

/// Whether the active mod's jar for this game and loader has the guard: a loader's jar
/// from 1.17 on, in 1.16 from [`GUARD_1_16_FROM`] (Forge 1.16.5's ticks block entities
/// from the level itself), Forge's 1.7.10 to 1.12.2 jars from [`LEGACY_GUARD_FROM`], and the
/// agents from 1.16 on and from 1.7.10 to 1.12.2 from [`AGENT_GUARD_FROM`]; every jar from
/// [`GUARD_ALL_FROM`].
pub fn guards(game: &str, loader: Option<LoaderKind>) -> bool {
    guards_with(list::active(None).as_ref(), game, loader)
}

/// Like [`guards`], against a specific verified signed list when present.
pub fn guards_with(listed: Option<&list::List>, game: &str, loader: Option<LoaderKind>) -> bool {
    capabilities_for(listed, game, loader).guard
}

fn agent_guarded_label(label: &str) -> bool {
    let mut parts = label.split(['.', '-']).map(str::parse::<u32>);
    match (parts.next(), parts.next()) {
        (Some(Ok(1)), Some(Ok(minor))) => (16..=21).contains(&minor) || (7..=12).contains(&minor),
        (Some(Ok(major)), _) => major >= 26,
        _ => false,
    }
}

/// The agent of a release from 1.16 on or from 1.7.10 to 1.12.2 (`GuardTargets` in its jar:
/// remapped to the obfuscated names up to 1.21.11, read as they are from 26.1) for the game
/// with no loader.
fn agent_guarded_build(game: &str, loader: Option<LoaderKind>) -> bool {
    let Some(build) = Build::find(game, loader).filter(|b| b.target == Target::Agent) else {
        return false;
    };
    loader.is_none() && agent_guarded_label(build.label)
}

/// A loader's jar with the guard in 1.16: Forge's for 1.16.5, and Fabric's for 1.15.2 to
/// 1.20.1 in 1.16 to 1.16.5, whose own Mixin config sends the level's tick of a tickable
/// block entity through the guard.
fn guarded_1_16_build(game: &str, loader: Option<LoaderKind>) -> bool {
    game.starts_with("1.16") && has_guard(game, loader)
}

/// Forge's 1.7.10 to 1.12.2 jars, whose coremod guards the world's ticks.
fn legacy_guarded_build(game: &str, loader: Option<LoaderKind>) -> bool {
    Build::find(game, loader)
        .is_some_and(|build| build.target == Target::Forge && LEGACY_FORGE.contains(&build.label))
}

fn guarded_build(game: &str, loader: Option<LoaderKind>) -> bool {
    !game.starts_with("1.15") && !game.starts_with("1.16") && has_guard(game, loader)
}

/// A jar of ours with the guard from [`GUARD_ALL_FROM`]: any loader's, and the agent for the
/// game with no loader (never under OptiFine, nor LabyMod's).
fn any_guarded_build(game: &str, loader: Option<LoaderKind>) -> bool {
    Build::find(game, loader).is_some_and(|build| !build.target.is_agent() || loader.is_none())
}

/// Whether the jar for this game and loader has the guard's hooks at all.
fn has_guard(game: &str, loader: Option<LoaderKind>) -> bool {
    Build::find(game, loader)
        .is_some_and(|build| !build.target.is_agent() && !UNGUARDED.contains(&build.label))
}

/// The first mod version with the parental control in the game: the minutes
/// left above the hotbar and the game closing itself when play time ends
/// (`-Dfenekskins.parental`), and the safe chat (`-Dfenekskins.chatguard`). Until a
/// release that has them is pinned ([`MOD_VERSION`]), the launcher alone ends the game.
pub const PARENTAL_FROM: Option<&str> = Some("0.9.0");
/// The properties and the run's files they name (`<run>/parental`, `<run>/chat-guard`).
pub const PARENTAL_PROPERTY: &str = "fenekskins.parental";
pub const PARENTAL_FILE: &str = "parental";
pub const CHAT_GUARD_PROPERTY: &str = "fenekskins.chatguard";
pub const CHAT_GUARD_FILE: &str = "chat-guard";

/// The first mod version with the parental control in the jars before 1.20.2 (1.7.10 to
/// 1.20.1, with a loader or as the agent): 0.9.1, the release that brought it.
pub const PARENTAL_OLD_FROM: Option<&str> = Some("0.9.1");

/// Whether the active mod's jar for this game and loader has the parental control: from
/// [`PARENTAL_FROM`] in the jars from 1.20.2 on, from [`PARENTAL_OLD_FROM`] in every jar.
pub fn parental_in_game(game: &str, loader: Option<LoaderKind>) -> bool {
    parental_in_game_with(list::active(None).as_ref(), game, loader)
}

/// Like [`parental_in_game`], against a specific verified signed list when present.
pub fn parental_in_game_with(
    listed: Option<&list::List>,
    game: &str,
    loader: Option<LoaderKind>,
) -> bool {
    capabilities_for(listed, game, loader).parental
}

/// Whether LabyMod may run this game under the parental control: our agent
/// was seen working inside LabyMod there (the signed list's `parental`), and the
/// launcher has the agent's LabyMod jar for it, built in or from the signed list, with
/// the parental control in it.
pub fn labymod_under_parental(game: &str) -> bool {
    labymod_under_parental_with(list::active(None).as_ref(), game)
}

/// Like [`labymod_under_parental`], against a specific verified signed list when present.
pub fn labymod_under_parental_with(listed: Option<&list::List>, game: &str) -> bool {
    labymod_under_parental_in(JARS, listed, game)
}

/// Like [`labymod_under_parental_with`], with `table` as the built-in jars.
fn labymod_under_parental_in(table: &[Jar], listed: Option<&list::List>, game: &str) -> bool {
    let laby = Some(LoaderKind::LabyMod);
    Target::for_game(game, laby).is_some_and(Target::is_agent)
        && choose(table, listed, game, laby).is_some_and(|pick| pick.capabilities.parental)
}

/// A build whose oldest release is 1.20.2 or later.
fn parental_build(label: &str) -> bool {
    let first = label.split('-').next().unwrap_or("");
    let mut parts = first.split('.').map(str::parse::<u32>);
    match (parts.next(), parts.next(), parts.next()) {
        (Some(Ok(1)), Some(Ok(minor)), patch) => {
            minor > 20 || (minor == 20 && matches!(patch, Some(Ok(p)) if p >= 2))
        }
        (Some(Ok(major)), _, _) => major >= 26,
        _ => false,
    }
}

/// The first mod version that writes `world` for `-Dfenekskins.probe.world` once the
/// game's own server has run that many seconds of ticks in the world Quick Play opened
/// ("Find the culprit in this world"): 0.8.8, the release that brought it.
pub const WORLD_PROBE_FROM: Option<&str> = Some("0.8.8");
pub const WORLD_PROBE_PROPERTY: &str = "fenekskins.probe.world";

/// The first mod version whose loaders' jars before 1.20, which has no Quick Play, open the
/// world themselves from the menu (`-Dfenekskins.probe.open`) and count its ticks. Not in
/// [`FEATURES_FROM`]: a list going back below it only takes this search away.
pub const WORLD_OPEN_FROM: Option<&str> = Some("1.0.81");
pub const WORLD_OPEN_PROPERTY: &str = "fenekskins.probe.open";

/// Whether a crash search can play a world of this game: Quick Play opens one (1.20 on),
/// or the mod does (before), and the active mod's jar for the loader counts the world's
/// ticks.
pub fn probes_worlds(game: &str, loader: Option<LoaderKind>) -> bool {
    probes_worlds_with(list::active(None).as_ref(), game, loader)
}

/// Like [`probes_worlds`], against a specific verified signed list when present.
pub fn probes_worlds_with(
    listed: Option<&list::List>,
    game: &str,
    loader: Option<LoaderKind>,
) -> bool {
    capabilities_for(listed, game, loader).world_probe
}

fn world_probe_build(game: &str, loader: Option<LoaderKind>) -> bool {
    loader.is_some()
        && crate::launch::server::opens_worlds(game, loader)
        && guarded_build(game, loader)
}

/// A loader's jar for a game before 1.20, from [`WORLD_OPEN_FROM`].
fn world_open_build(game: &str, loader: Option<LoaderKind>) -> bool {
    loader.is_some()
        && !crate::launch::server::quick_play(game)
        && Build::find(game, loader).is_some_and(|build| !build.target.is_agent())
}

fn builtin_capabilities(game: &str, loader: Option<LoaderKind>) -> Capabilities {
    let build = Build::find(game, loader);
    Capabilities {
        probe: released(PROBE_FROM),
        touch: released(TOUCH_FROM),
        guard: released(GUARD_FROM)
            && (guarded_build(game, loader)
                || (released(LEGACY_GUARD_FROM) && legacy_guarded_build(game, loader))
                || (released(GUARD_1_16_FROM) && guarded_1_16_build(game, loader))
                || (released(AGENT_GUARD_FROM) && agent_guarded_build(game, loader))
                || (released(GUARD_ALL_FROM) && any_guarded_build(game, loader))),
        world_probe: (released(WORLD_PROBE_FROM) && world_probe_build(game, loader))
            || (released(WORLD_OPEN_FROM) && world_open_build(game, loader)),
        parental: build.is_some_and(|b| {
            (released(PARENTAL_FROM) && parental_build(b.label)) || released(PARENTAL_OLD_FROM)
        }),
    }
}

fn label_from_file<'a>(file: &'a str, target: &str, version: &str) -> Option<&'a str> {
    file.strip_prefix(PREFIX)?
        .strip_prefix(target)?
        .strip_prefix('-')?
        .strip_suffix(JAR_SUFFIX)?
        .strip_suffix(version)?
        .strip_suffix('-')
}

fn listed_capabilities(
    list: &list::List,
    jar: &list::ListedJar,
    game: &str,
    loader: Option<LoaderKind>,
) -> Capabilities {
    let version = list.version.as_str();
    if let Some(flags) = jar.features.as_deref() {
        let has = |name: &str| flags.iter().any(|f| f == name);
        let shared_1_15 = !version_at_least(version, GUARD_ALL_FROM)
            && game.starts_with("1.15")
            && jar.games.iter().any(|g| !g.starts_with("1.15"));
        let guard = has("guard")
            && (jar.target != "agent" || loader.is_none())
            && !shared_1_15
            && (jar.target == "agent"
                || !game.starts_with("1.16")
                || version_at_least(version, GUARD_1_16_FROM));
        let world_probe = has("world-probe")
            && loader.is_some()
            && jar.target != "agent"
            && jar.target != "labymod"
            && (crate::launch::server::opens_worlds(game, loader)
                || (version_at_least(version, WORLD_OPEN_FROM)
                    && !crate::launch::server::quick_play(game)));
        return Capabilities {
            probe: has("probe"),
            touch: has("touch"),
            guard,
            world_probe,
            parental: has("parental"),
        };
    }

    // Older signed list without explicit `features`: evaluate thresholds against the
    // list's own version and `(jar.target, label, game)` rather than compiled-in tables.
    let label = label_from_file(&jar.file, &jar.target, version).unwrap_or(game);
    let is_agent = jar.target == "agent";
    let is_labymod = jar.target == "labymod";
    let unguarded = UNGUARDED.contains(&label);
    let legacy_forge = jar.target == "forge" && LEGACY_FORGE.contains(&label);
    let guard = version_at_least(version, GUARD_FROM)
        && if is_agent {
            version_at_least(version, AGENT_GUARD_FROM)
                && loader.is_none()
                && agent_guarded_label(label)
        } else if is_labymod {
            false
        } else {
            (!game.starts_with("1.15") && !game.starts_with("1.16") && !unguarded)
                || (version_at_least(version, LEGACY_GUARD_FROM) && legacy_forge)
                || (version_at_least(version, GUARD_1_16_FROM)
                    && game.starts_with("1.16")
                    && !unguarded)
        };
    let world_probe = version_at_least(version, WORLD_PROBE_FROM)
        && loader.is_some()
        && !is_agent
        && !is_labymod
        && !unguarded
        && !game.starts_with("1.15")
        && !game.starts_with("1.16")
        && crate::launch::server::opens_worlds(game, loader);
    let parental = (version_at_least(version, PARENTAL_FROM) && parental_build(label))
        || version_at_least(version, PARENTAL_OLD_FROM);
    Capabilities {
        probe: version_at_least(version, PROBE_FROM),
        touch: version_at_least(version, TOUCH_FROM),
        guard,
        world_probe,
        parental,
    }
}

/// The first mod version whose agent runs under OptiFine on its own: before it,
/// LaunchWrapper's class loader could not reach the agent's classes on Java 9 and
/// later, so an older jar is never given to OptiFine.
pub const OPTIFINE_FROM: &str = "0.8.0";
/// Where players get a release's jars: `<RELEASES><version>/<file>` on our
/// update server, which CI fills from the GitHub release.
const RELEASES: &str = "https://upd.lapi.sh/skins-mod/";
/// Verified jars, relative to DATA_ROOT; shared by every installation.
pub const MANAGED_DIR: &str = "shared/fenekskins";
/// Every jar of ours starts with this and ends with [`JAR_SUFFIX`].
const PREFIX: &str = "fenekskins-";
/// The mod's names before 1.0.0 (renamed 2026-11-20), recognized only so
/// a launch removes such a jar from `mods/` and the old managed folder: two
/// skins mods side by side would stop the loader. Never written, listed or read
/// as a jar. Goes after 2026-12-20, once the test machines and game test roots
/// that ran a pre-1.0.0 launcher have launched once with 1.0.0.
const OLD_PREFIX: &str = "launcherskins-";
const OLD_MANAGED_DIR: &str = "shared/launcherskins";
const JAR_SUFFIX: &str = ".jar";
/// No jar of ours is anywhere near this; a larger entry is refused.
pub const MAX_JAR_BYTES: u64 = 16 * 1024 * 1024;
/// The longest a launch waits for a missing jar before it starts without it.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(45);

/// What a jar plugs into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// Fabric; the same jar runs on Quilt.
    Fabric,
    NeoForge,
    Forge,
    /// The Java agent, for the game without a loader.
    Agent,
    /// The same agent in Mojang's names, for LabyMod, which runs the game under
    /// those names; passed as `-javaagent` like [`Target::Agent`].
    LabyMod,
}

impl Target {
    /// OptiFine on its own takes no mods: it runs the agent, as the game with no
    /// loader does (from mod [`OPTIFINE_FROM`] on).
    pub fn for_loader(loader: Option<LoaderKind>) -> Option<Self> {
        Some(match loader {
            None | Some(LoaderKind::OptiFine) => Self::Agent,
            Some(LoaderKind::Fabric | LoaderKind::Quilt) => Self::Fabric,
            Some(LoaderKind::NeoForge) => Self::NeoForge,
            Some(LoaderKind::Forge) => Self::Forge,
            // No build of ours runs on Legacy Fabric, LiteLoader, Ornithe or
            // ModLoader, nor is one checked on Cleanroom or lwjgl3ify
            //
            Some(
                LoaderKind::LegacyFabric
                | LoaderKind::LiteLoader
                | LoaderKind::Cleanroom
                | LoaderKind::Lwjgl3ify
                | LoaderKind::Ornithe
                | LoaderKind::OrnitheQuilt
                | LoaderKind::Babric
                | LoaderKind::ModLoader
                // LabyMod runs the agent where it was checked: see
                // `for_game`.
                | LoaderKind::LabyMod,
            ) => {
                return None;
            }
        })
    }

    /// The target that serves this game version and loader. NeoForge for 1.20.1
    /// is still Forge and runs Forge's jar.
    pub fn for_game(game: &str, loader: Option<LoaderKind>) -> Option<Self> {
        // LabyMod runs the game without a mod loader: the agent, where it was seen
        // working inside LabyMod (the signed list's word).
        if loader == Some(LoaderKind::LabyMod) {
            return crate::loader::labymod::agent_checked(game).then_some(Self::LabyMod);
        }
        Some(match Self::for_loader(loader)? {
            Self::NeoForge if game == "1.20.1" => Self::Forge,
            target => target,
        })
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fabric => "fabric",
            Self::NeoForge => "neoforge",
            Self::Forge => "forge",
            Self::Agent => "agent",
            Self::LabyMod => "labymod",
        }
    }

    /// Passed as `-javaagent`, not put in `mods/`.
    pub fn is_agent(self) -> bool {
        matches!(self, Self::Agent | Self::LabyMod)
    }
}

/// Which build of the mod serves which game versions, by target: one jar each,
/// named `fenekskins-<target>-<label>-<mod version>.jar`. Releases whose game
/// code is the same share a build (mod/settings.gradle). The Java agent of a
/// release with obfuscated names (before 26.1) is built for that release alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Build {
    pub target: Target,
    pub label: &'static str,
    pub games: &'static [&'static str],
}

const fn build(target: Target, label: &'static str, games: &'static [&'static str]) -> Build {
    Build {
        target,
        label,
        games,
    }
}

/// Game versions that share a build (mod/builds.json).
const BAND_26_1_26_3: &[&str] = &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"];
const BAND_1_21_5_1_21_8: &[&str] = &["1.21.5", "1.21.6", "1.21.7", "1.21.8"];
const BAND_1_21_2_1_21_4: &[&str] = &["1.21.2", "1.21.3", "1.21.4"];
const BAND_1_20_2_1_21_1: &[&str] = &[
    "1.20.2", "1.20.3", "1.20.4", "1.20.5", "1.20.6", "1.21", "1.21.1",
];
const BAND_1_20_5_1_21_1: &[&str] = &["1.20.5", "1.20.6", "1.21", "1.21.1"];
const BAND_1_20_2_1_20_4: &[&str] = &["1.20.2", "1.20.3", "1.20.4"];
const BAND_1_15_2_1_20_1: &[&str] = &[
    "1.15.2", "1.16", "1.16.1", "1.16.2", "1.16.3", "1.16.4", "1.16.5", "1.17", "1.17.1", "1.18",
    "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4", "1.20", "1.20.1",
];
const BAND_1_17_1_1_20_1: &[&str] = &[
    "1.17.1", "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4", "1.20",
    "1.20.1",
];
const BAND_1_15_2_1_16_4: &[&str] = &["1.15.2", "1.16.1", "1.16.2", "1.16.3", "1.16.4"];
const BAND_1_14_1_14_4: &[&str] = &["1.14", "1.14.1", "1.14.2", "1.14.3", "1.14.4"];
const BAND_1_14_2_1_14_4: &[&str] = &["1.14.2", "1.14.3", "1.14.4"];

pub const BUILDS: &[Build] = &[
    // The newest test build only, a snapshot, pre-release or release candidate:
    // a new one replaces it.
    build(Target::Fabric, "26.4.1", &["26.4.1"]),
    build(Target::Agent, "26.4.1", &["26.4.1"]),
    // Releases the slot held, kept once it moved on (mod/mc-kept).
    build(Target::Fabric, "26.4", &["26.4"]),
    build(Target::NeoForge, "26.4", &["26.4"]),
    build(Target::Forge, "26.4", &["26.4"]),
    build(Target::Agent, "26.4", &["26.4"]),
    build(Target::Fabric, "26.1-26.3", BAND_26_1_26_3),
    build(Target::NeoForge, "26.1-26.3", BAND_26_1_26_3),
    build(Target::Forge, "26.1-26.3", BAND_26_1_26_3),
    build(Target::Agent, "26.1-26.3", BAND_26_1_26_3),
    build(Target::Fabric, "1.21.11", &["1.21.11"]),
    build(Target::NeoForge, "1.21.11", &["1.21.11"]),
    build(Target::Forge, "1.21.11", &["1.21.11"]),
    build(Target::Agent, "1.21.11", &["1.21.11"]),
    build(Target::Fabric, "1.21.9-1.21.10", &["1.21.9", "1.21.10"]),
    build(Target::NeoForge, "1.21.9-1.21.10", &["1.21.9", "1.21.10"]),
    build(Target::Forge, "1.21.9-1.21.10", &["1.21.9", "1.21.10"]),
    build(Target::Agent, "1.21.10", &["1.21.10"]),
    build(Target::Agent, "1.21.9", &["1.21.9"]),
    build(Target::Fabric, "1.21.5-1.21.8", BAND_1_21_5_1_21_8),
    build(Target::NeoForge, "1.21.5-1.21.8", BAND_1_21_5_1_21_8),
    build(Target::Forge, "1.21.5-1.21.8", BAND_1_21_5_1_21_8),
    build(Target::Agent, "1.21.8", &["1.21.8"]),
    build(Target::Agent, "1.21.7", &["1.21.7"]),
    build(Target::Agent, "1.21.6", &["1.21.6"]),
    build(Target::Agent, "1.21.5", &["1.21.5"]),
    build(Target::Fabric, "1.21.2-1.21.4", BAND_1_21_2_1_21_4),
    build(Target::NeoForge, "1.21.2-1.21.4", BAND_1_21_2_1_21_4),
    build(Target::Forge, "1.21.2-1.21.4", BAND_1_21_2_1_21_4),
    build(Target::Agent, "1.21.4", &["1.21.4"]),
    // The agent in Mojang's names, inside LabyMod.
    build(Target::LabyMod, "1.21.4", &["1.21.4"]),
    build(Target::Agent, "1.21.3", &["1.21.3"]),
    build(Target::Agent, "1.21.2", &["1.21.2"]),
    // From 1.20.2 the skin is a PlayerSkin: Fabric (intermediary names) runs one jar
    // from 1.20.2 to 1.21.1.
    build(Target::Fabric, "1.20.2-1.21.1", BAND_1_20_2_1_21_1),
    build(Target::NeoForge, "1.20.5-1.21.1", BAND_1_20_5_1_21_1),
    build(Target::Forge, "1.21.1", &["1.21.1"]),
    build(Target::Agent, "1.21.1", &["1.21.1"]),
    build(Target::Agent, "1.21", &["1.21"]),
    build(Target::Forge, "1.20.6-1.21", &["1.20.6", "1.21"]),
    build(Target::Agent, "1.20.6", &["1.20.6"]),
    build(Target::Agent, "1.20.5", &["1.20.5"]),
    // Forge runs 1.20.2 to 1.20.4 with SRG names, which keep their numbers across them.
    build(Target::NeoForge, "1.20.2-1.20.4", BAND_1_20_2_1_20_4),
    build(Target::Forge, "1.20.2-1.20.4", BAND_1_20_2_1_20_4),
    build(Target::Agent, "1.20.4", &["1.20.4"]),
    build(Target::Agent, "1.20.3", &["1.20.3"]),
    build(Target::Agent, "1.20.2", &["1.20.2"]),
    // Fabric runs 1.15.2 to 1.20.1 with intermediary names, Forge 1.17.1 to 1.20.1 with
    // SRG names; neither changes for what the mod uses, so one jar serves each range.
    build(Target::Fabric, "1.15.2-1.20.1", BAND_1_15_2_1_20_1),
    // NeoForge for 1.20.1 is still Forge and runs Forge's jar.
    build(Target::Forge, "1.17.1-1.20.1", BAND_1_17_1_1_20_1),
    build(Target::Forge, "1.16.5", &["1.16.5"]),
    build(Target::Agent, "1.20.1", &["1.20.1"]),
    build(Target::Agent, "1.20", &["1.20"]),
    build(Target::Agent, "1.19.4", &["1.19.4"]),
    build(Target::Agent, "1.19.3", &["1.19.3"]),
    build(Target::Agent, "1.19.2", &["1.19.2"]),
    build(Target::Agent, "1.19.1", &["1.19.1"]),
    build(Target::Agent, "1.19", &["1.19"]),
    build(Target::Agent, "1.18.2", &["1.18.2"]),
    build(Target::Agent, "1.18.1", &["1.18.1"]),
    build(Target::Agent, "1.18", &["1.18"]),
    build(Target::Agent, "1.17.1", &["1.17.1"]),
    build(Target::Agent, "1.17", &["1.17"]),
    build(Target::Agent, "1.16.5", &["1.16.5"]),
    build(Target::Agent, "1.16.4", &["1.16.4"]),
    build(Target::Agent, "1.16.3", &["1.16.3"]),
    build(Target::Agent, "1.16.2", &["1.16.2"]),
    build(Target::Agent, "1.16.1", &["1.16.1"]),
    build(Target::Agent, "1.16", &["1.16"]),
    build(Target::Forge, "1.15.2-1.16.4", BAND_1_15_2_1_16_4),
    build(Target::Agent, "1.15.2", &["1.15.2"]),
    build(Target::Fabric, "1.15-1.15.1", &["1.15", "1.15.1"]),
    build(Target::Forge, "1.15-1.15.1", &["1.15", "1.15.1"]),
    build(Target::Agent, "1.15.1", &["1.15.1"]),
    build(Target::Agent, "1.15", &["1.15"]),
    build(Target::Fabric, "1.14-1.14.4", BAND_1_14_1_14_4),
    build(Target::Forge, "1.14.2-1.14.4", BAND_1_14_2_1_14_4),
    build(Target::Agent, "1.14.4", &["1.14.4"]),
    build(Target::Agent, "1.14.3", &["1.14.3"]),
    build(Target::Agent, "1.14.2", &["1.14.2"]),
    build(Target::Agent, "1.14.1", &["1.14.1"]),
    build(Target::Agent, "1.14", &["1.14"]),
    build(Target::Forge, "1.13.2", &["1.13.2"]),
    build(Target::Agent, "1.13.2", &["1.13.2"]),
    build(Target::Forge, "1.12.2", &["1.12.2"]),
    build(Target::Agent, "1.12.2", &["1.12.2"]),
    build(Target::Forge, "1.11.2", &["1.11.2"]),
    build(Target::Agent, "1.11.2", &["1.11.2"]),
    build(Target::Forge, "1.10.2", &["1.10.2"]),
    build(Target::Agent, "1.10.2", &["1.10.2"]),
    build(Target::Forge, "1.9.4", &["1.9.4"]),
    build(Target::Agent, "1.9.4", &["1.9.4"]),
    // Forge 1.8.9 shares 1.12.2's game names; 1.7.10 hooks the player itself.
    build(Target::Forge, "1.8.9", &["1.8.9"]),
    build(Target::Agent, "1.8.9", &["1.8.9"]),
    build(Target::Forge, "1.7.10", &["1.7.10"]),
    build(Target::Agent, "1.7.10", &["1.7.10"]),
];

impl Build {
    /// The build for this game version and loader, if the mod has one.
    pub fn find(game: &str, loader: Option<LoaderKind>) -> Option<&'static Build> {
        let target = Target::for_game(game, loader)?;
        BUILDS
            .iter()
            .find(|b| b.target == target && b.games.contains(&game))
    }

    /// Its jar's name for a mod version.
    pub fn file(&self, mod_version: &str) -> String {
        format!(
            "{PREFIX}{}-{}-{mod_version}{JAR_SUFFIX}",
            self.target.as_str(),
            self.label
        )
    }
}

/// The jar a launch uses: from [`JARS`] or from the signed [`list::List`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub file: String,
    pub sha256: String,
    pub size: u64,
    pub url: String,
    pub version: String,
    pub capabilities: Capabilities,
}

impl Pick {
    fn of(jar: &Jar, capabilities: Capabilities) -> Self {
        Self {
            file: jar.file.to_owned(),
            sha256: jar.sha256.to_owned(),
            size: jar.size,
            url: jar.url(),
            version: release_of(jar.file).unwrap_or(MOD_VERSION).to_owned(),
            capabilities,
        }
    }

    /// Its place under DATA_ROOT.
    fn managed(&self) -> String {
        format!("{MANAGED_DIR}/{}", self.file)
    }
}

/// Every feature's first mod version. The launcher turns each on by the pinned
/// [`MOD_VERSION`], so a list going back stops at the newest of them: it may undo a bad
/// release, never take away the parental control or the guard the launcher counts on.
const FEATURES_FROM: &[Option<&str>] = &[
    PROBE_FROM,
    TOUCH_FROM,
    GUARD_FROM,
    LEGACY_GUARD_FROM,
    GUARD_1_16_FROM,
    AGENT_GUARD_FROM,
    PARENTAL_FROM,
    PARENTAL_OLD_FROM,
    WORLD_PROBE_FROM,
];

/// The oldest mod version a list may go back to.
pub fn rollback_floor() -> semver::Version {
    FEATURES_FROM
        .iter()
        .flatten()
        .filter_map(|v| semver::Version::parse(v).ok())
        .max()
        .unwrap_or_else(|| semver::Version::new(0, 0, 0))
}

/// Returns `listed` when it is eligible to override the built-in jars: at least
/// [`MOD_VERSION`], or a deliberate rollback at or above [`rollback_floor`] of a
/// version no older than [`MOD_VERSION`] (outside audit 2026-11-28, lead 36: a
/// rollback replayed after a fixed version is built in is ignored).
fn usable_list(listed: Option<&list::List>) -> Option<&list::List> {
    let list = listed?;
    let version = |v: &str| semver::Version::parse(v).ok();
    let (Some(listed), Some(built_in)) = (version(&list.version), version(MOD_VERSION)) else {
        return None;
    };
    let rollback = list
        .replaces
        .as_deref()
        .and_then(version)
        .is_some_and(|replaces| built_in <= replaces && listed >= rollback_floor());
    (listed >= built_in || rollback).then_some(list)
}

/// The jar for this game version and loader: the signed list's when it is of
/// a mod version not older than the built-in one (or goes back on purpose, to
/// no older than [`rollback_floor`]), else the built-in one. A list going back
/// gives only its own jars.
pub fn choose(
    table: &[Jar],
    listed: Option<&list::List>,
    game: &str,
    loader: Option<LoaderKind>,
) -> Option<Pick> {
    let optifine = loader == Some(LoaderKind::OptiFine);
    let reaches = |version: &str| {
        !optifine
            || matches!(
                (semver::Version::parse(version), semver::Version::parse(OPTIFINE_FROM)),
                (Ok(version), Ok(from)) if version >= from
            )
    };
    let builtin = || {
        find_in(table, game, loader)
            .filter(|_| reaches(MOD_VERSION))
            .map(|jar| Pick::of(jar, builtin_capabilities(game, loader)))
    };
    let Some(list) = usable_list(listed) else {
        return builtin();
    };
    let target = Target::for_game(game, loader)?;
    let from_list = list
        .find(game, target)
        .filter(|_| reaches(&list.version))
        .map(|jar| Pick {
            file: jar.file.clone(),
            sha256: jar.sha256.clone(),
            size: jar.size,
            url: list.url(jar),
            version: list.version.clone(),
            capabilities: listed_capabilities(list, jar, game, loader),
        });
    if list.replaces.is_some() {
        from_list
    } else {
        from_list.or_else(builtin)
    }
}

/// One jar of the release.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Jar {
    /// The exact game versions it is for, as in [`BUILDS`].
    pub games: &'static [&'static str],
    pub target: Target,
    /// Its name in the release, in `mods/` and in [`MANAGED_DIR`].
    pub file: &'static str,
    /// Lowercase hex, from the release's SHA256SUMS.
    pub sha256: &'static str,
    pub size: u64,
}

impl Jar {
    /// Its download address: the folder of the release its name ends with, as the frame
    /// counter can be of another release than the mod's jars.
    pub fn url(&self) -> String {
        format!(
            "{RELEASES}{}/{}",
            release_of(self.file).unwrap_or_default(),
            self.file
        )
    }

    /// Whether the entry is filled in and sane: a SHA-256, a size within
    /// bounds and a name of ours. Placeholders are not.
    pub fn pinned(&self) -> bool {
        self.sha256.len() == Sha256::HEX_LEN
            && self
                .sha256
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            && (1..=MAX_JAR_BYTES).contains(&self.size)
            && is_ours(self.file)
            && release_of(self.file).is_some()
            && self
                .file
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'.' | b'-'))
    }
}

/// The release a jar's name ends with (`fenekskins-frames-1.0.3.jar`: `1.0.3`).
fn release_of(file: &str) -> Option<&str> {
    let version = file.strip_suffix(JAR_SUFFIX)?.rsplit('-').next()?;
    let parts: Vec<&str> = version.split('.').collect();
    (parts.len() == 3
        && parts
            .iter()
            .all(|part| (1..=4).contains(&part.len()) && part.bytes().all(|b| b.is_ascii_digit())))
    .then_some(version)
}

/// Every jar the launcher may add to a game: one per entry of [`BUILDS`], in
/// the same order, each for the game versions of its build (the Fabric jar
/// also serves Quilt). Game versions match exactly; other versions get nothing.
///
/// `sha256` (lowercase hex) and `size` (bytes) come from the release
/// skins-mod-v1.0.79 (its signed stable list): SHA-256 and sizes, except the LabyMod jar, which
/// each launcher release moves to the jar the stable list carries then (the public
/// build's skins mod check compares it with the jar built from the release's tag).
/// A new mod version is a new release and a new table; an entry that is not filled
/// in is never used.
pub const JARS: &[Jar] = &[
    Jar {
        games: &["26.4.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4.1-1.0.79.jar",
        sha256: "605a818aa4fda40c1912333c67568de55e0a92ebe8fe7f2cd71984f69cc2c3f7",
        size: 325501,
    },
    Jar {
        games: &["26.4.1"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4.1-1.0.79.jar",
        sha256: "e0ab5ec0d3d1be82cd92f77902d06892ecc588f873a92db7ea78c64f4a27ff60",
        size: 332719,
    },
    Jar {
        games: &["26.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4-1.0.79.jar",
        sha256: "980d2e68152da1eaf6cf4453fc9baa8bdfd3656eaeeaa5e20d27fafabc7ffa22",
        size: 325498,
    },
    Jar {
        games: &["26.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.4-1.0.79.jar",
        sha256: "9c97ec9355e9f7732e2fdb219918bca6ba6c76a415ae0f3ebece37ab541fc835",
        size: 321826,
    },
    Jar {
        games: &["26.4"],
        target: Target::Forge,
        file: "fenekskins-forge-26.4-1.0.79.jar",
        sha256: "0ffc2bb0dcf68a78b28593f1d833054c8d6881c44ad7da283ae806ef595475e6",
        size: 322122,
    },
    Jar {
        games: &["26.4"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4-1.0.79.jar",
        sha256: "7e5029b1d669be901272eba26cd12ea42f5b668bebe170aee27ff417d9f3b450",
        size: 332719,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.1-26.3-1.0.79.jar",
        sha256: "80e1229de484576b24c456f5c6c3e2d0986be0e98c655356f9492ccc88d155c6",
        size: 324234,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.1-26.3-1.0.79.jar",
        sha256: "52311ea4560c964fe00fe4151f5ea5a7c853210c331969da4c7a947cfae890be",
        size: 320565,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Forge,
        file: "fenekskins-forge-26.1-26.3-1.0.79.jar",
        sha256: "6bb4e953457a986b69a5a9afe4d3629b401e0a6e83988109c8bfa9b2dabb8f93",
        size: 320860,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Agent,
        file: "fenekskins-agent-26.1-26.3-1.0.79.jar",
        sha256: "55a7bdee4822f4eb47cc637a51eb868a4086af3d65df142fd10a4eb8ac622c3f",
        size: 332294,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.11-1.0.79.jar",
        sha256: "75ea1d7ea735f8e49b96327fc1c69d625cd641e9b21369bf8e30387e183f701f",
        size: 320546,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.11-1.0.79.jar",
        sha256: "98cb9ed1c7bc1f1b483b5fd4bf3a7d58d1e284cfca0ceef18e957c66a1716b14",
        size: 315143,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.11-1.0.79.jar",
        sha256: "23a04371f6e755e6c28190c9df2b8b6c2c45d208cad9d00d047cc6f32918e71b",
        size: 315450,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.11-1.0.79.jar",
        sha256: "bcd3cff4837a4557b04dd0f02b6d93bb889374a58af8208cf055d5daf5f2885c",
        size: 505927,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.9-1.21.10-1.0.79.jar",
        sha256: "4bc460cf4110e7b7edc37ab46e7d428109725a9dbdb4013c34fef6beeb93be3c",
        size: 314868,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.9-1.21.10-1.0.79.jar",
        sha256: "4e2d2106cd377aa671eb93a80c24149b2e1ea369e24f8504fbaf430fac240d56",
        size: 309609,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.9-1.21.10-1.0.79.jar",
        sha256: "2b6240bae83263ec23e7f1f2ea5f2d5cb1d1d4e5808a41393267855d62fc0eab",
        size: 309909,
    },
    Jar {
        games: &["1.21.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.10-1.0.79.jar",
        sha256: "b042130829c4c2349132a0e5afc581349c51e26ec147304d85d2f8f5c8271eb8",
        size: 504359,
    },
    Jar {
        games: &["1.21.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.9-1.0.79.jar",
        sha256: "0fea2436fbb3cdc9feb4a6c589de9c45bd9b54e036e5328aa4f2dab341e59f86",
        size: 504360,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.5-1.21.8-1.0.79.jar",
        sha256: "ae4179d7f8a2674d276ea0422ab34aec0d705d6aad81c1422e64ef2f1d585cc8",
        size: 313561,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.5-1.21.8-1.0.79.jar",
        sha256: "0f822e6d5f7544022aba5f3a031d59f9d8233542b1b7950bfe1f30409f84713d",
        size: 308235,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.5-1.21.8-1.0.79.jar",
        sha256: "015d76eb8098bea95c3c0ba58161686640c2c3fc69caddece1ba703fc6b0c106",
        size: 308535,
    },
    Jar {
        games: &["1.21.8"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.8-1.0.79.jar",
        sha256: "14c854ed0bc9b6a10588924eea7acef9c69b08125e24f4ccf2b42d91bcce52b9",
        size: 503216,
    },
    Jar {
        games: &["1.21.7"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.7-1.0.79.jar",
        sha256: "c769b27ea67d8d74b05f80a12c359257d1efac174b4f86a0b629a40572580acd",
        size: 503223,
    },
    Jar {
        games: &["1.21.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.6-1.0.79.jar",
        sha256: "2ab61dff86499dd346d608aba14523b38698300075365ba7a9e90b0c496c7aba",
        size: 503229,
    },
    Jar {
        games: &["1.21.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.5-1.0.79.jar",
        sha256: "09defe03f9e16ffb43e9cfb6e393d865f6b23d56e4aee3564cdaf8dd6554d340",
        size: 503249,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.2-1.21.4-1.0.79.jar",
        sha256: "83308631d2188453b3efdfd124725e111116c71992ab7dd747d27a95385a1024",
        size: 313608,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.2-1.21.4-1.0.79.jar",
        sha256: "08454e0b318f0cc3a572fe9f756b8762866f5bd54bab404952939bd3e6009c1f",
        size: 308299,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.2-1.21.4-1.0.79.jar",
        sha256: "dc360cc2e4d1d10c7197ae69b806314fde0a689f6f4643ee3bc510a7a2eb0fbc",
        size: 308596,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.4-1.0.79.jar",
        sha256: "7287e5bfff5ea0a3fc136a19bc69d768472978c2d512354d096c8aa83431778b",
        size: 503267,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::LabyMod,
        file: "fenekskins-labymod-1.21.4-1.0.79.jar",
        sha256: "a2c8b345259b24e76ca4e694155781b63a6c917a890e85c80d9db732b44ce288",
        size: 499601,
    },
    Jar {
        games: &["1.21.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.3-1.0.79.jar",
        sha256: "7702b72dbe1fc3c5cd04140806402f99257dbb21d5b0910a3a7a8f6433bb5853",
        size: 503282,
    },
    Jar {
        games: &["1.21.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.2-1.0.79.jar",
        sha256: "0cacb0e3b7a65d46456126526f887f81bb1a6533feb88a39755234f67dc3327d",
        size: 503281,
    },
    Jar {
        games: &[
            "1.20.2", "1.20.3", "1.20.4", "1.20.5", "1.20.6", "1.21", "1.21.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.20.2-1.21.1-1.0.79.jar",
        sha256: "3979dd1151e2b8c8e077790fa3b0092c2841ec499b9ab59ac68eff3ad736a2c2",
        size: 320516,
    },
    Jar {
        games: &["1.20.5", "1.20.6", "1.21", "1.21.1"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.5-1.21.1-1.0.79.jar",
        sha256: "c507c861d9b497b2494a1f83f0a75ddccada4e0261fbce714893a2a871fdfa46",
        size: 315219,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.1-1.0.79.jar",
        sha256: "d9d855265028f8755b5c2bb9c51ae46f082bfe95534ee4741932de103cb37907",
        size: 315511,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.1-1.0.79.jar",
        sha256: "3c07927ca1f54d515e739d8ad46f7cff14ead3fbf4899f0f0c3e24ea877f0ffc",
        size: 508672,
    },
    Jar {
        games: &["1.21"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21-1.0.79.jar",
        sha256: "695dc0c687be563980966fe6c2a00941b7de8eb47f2dbd4e1c334a14290542ee",
        size: 508671,
    },
    Jar {
        games: &["1.20.6", "1.21"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.6-1.21-1.0.79.jar",
        sha256: "9ca9ab3c2d877f2bfd8886d2e58e0957a952235f9c4dbddbfbd1e2288c73d09b",
        size: 321856,
    },
    Jar {
        games: &["1.20.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.6-1.0.79.jar",
        sha256: "4c261a0052e1d140783243f442a0fcaced0bd7de3b7664c3632dabf1806ffc6b",
        size: 508680,
    },
    Jar {
        games: &["1.20.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.5-1.0.79.jar",
        sha256: "97a6bacc0755ca133e9f0410635465abb361844d5f0d0e76cc3598364f00ac52",
        size: 508699,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.2-1.20.4-1.0.79.jar",
        sha256: "12ffeb38e5d5b80915cadbb7187d142e75ebc49ed1929fcd28d5142c97a8ca61",
        size: 322536,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.2-1.20.4-1.0.79.jar",
        sha256: "3381e3bd140e1dd8a05e2005244e0668fba16997b09c5ebd227d66ac28dd72a0",
        size: 322688,
    },
    Jar {
        games: &["1.20.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.4-1.0.79.jar",
        sha256: "93f8f16d7ecde73f62c0f834bd452bff8d6cd027d1b590162053d2f38a0ae77c",
        size: 508718,
    },
    Jar {
        games: &["1.20.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.3-1.0.79.jar",
        sha256: "3cfcef4e4930d2dc25a4f5ad452aa4380c07aecae656343d0d9d4471139dd933",
        size: 508718,
    },
    Jar {
        games: &["1.20.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.2-1.0.79.jar",
        sha256: "6fdaa04fc974b4136f057ffdf5d49954be9e0e87228d766d2f9f22ad8a9925c5",
        size: 508695,
    },
    Jar {
        games: &[
            "1.15.2", "1.16", "1.16.1", "1.16.2", "1.16.3", "1.16.4", "1.16.5", "1.17", "1.17.1",
            "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4", "1.20",
            "1.20.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15.2-1.20.1-1.0.79.jar",
        sha256: "c4c1eb4600eaf7b4e3cbcdb298f2ebe16b85a88e80787376a0466a22b59fea99",
        size: 323274,
    },
    Jar {
        games: &[
            "1.17.1", "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4",
            "1.20", "1.20.1",
        ],
        target: Target::Forge,
        file: "fenekskins-forge-1.17.1-1.20.1-1.0.79.jar",
        sha256: "b002971d73bece57632d7ec76a4687943a6ad1d2df8445395816e11d9915efd7",
        size: 317954,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Forge,
        file: "fenekskins-forge-1.16.5-1.0.79.jar",
        sha256: "e33d0ccf348dee36ac169e4e686ac1bb90e58bf5ca58a84204cf1d3adfb7d1e6",
        size: 321296,
    },
    Jar {
        games: &["1.20.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.1-1.0.79.jar",
        sha256: "3a00ad398414fc6295f520a780a395ccb957930ab0797a0794073120c8cb268c",
        size: 510108,
    },
    Jar {
        games: &["1.20"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20-1.0.79.jar",
        sha256: "5dba50935b31b1e4dfc25a2fee777bbc9aadfef1348a25cb292965d2ba4f0c3f",
        size: 510107,
    },
    Jar {
        games: &["1.19.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.4-1.0.79.jar",
        sha256: "5e7018b70d6a7909fd9eba859e7116256bf3168e4cdb1cd57542f3746cbaad0c",
        size: 510098,
    },
    Jar {
        games: &["1.19.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.3-1.0.79.jar",
        sha256: "b9ee455552aebdf451b3eb609b61b2165c7cd44d5d19479cac77e915fac1db90",
        size: 510087,
    },
    Jar {
        games: &["1.19.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.2-1.0.79.jar",
        sha256: "8b09bb164feb164a4d84fe5797a674fc29178611bac7907f8ed3fe4d2204b3dd",
        size: 510098,
    },
    Jar {
        games: &["1.19.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.1-1.0.79.jar",
        sha256: "92f08b264bf316ea5ae7beaf5c76363744642d1e083b0f23ed3b475899f962a9",
        size: 510096,
    },
    Jar {
        games: &["1.19"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19-1.0.79.jar",
        sha256: "4b9a835264aee504579aa697061da06706b47c3cdfd5dc16d5be4cc6097c8aab",
        size: 509441,
    },
    Jar {
        games: &["1.18.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.2-1.0.79.jar",
        sha256: "394b319bf960e754dc03c6de4e8bbeef3c64bf443471a7dfe9098bbb63365a92",
        size: 509435,
    },
    Jar {
        games: &["1.18.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.1-1.0.79.jar",
        sha256: "853e5c4b79a2e260b6883ca159124b75949f90e072b0c36aea425e1f035c1e25",
        size: 509433,
    },
    Jar {
        games: &["1.18"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18-1.0.79.jar",
        sha256: "e9827521bd80df0c33ab89901f61fee3daa4c44f02c75515d48e3708d8a2af7d",
        size: 509434,
    },
    Jar {
        games: &["1.17.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17.1-1.0.79.jar",
        sha256: "46df3d27e3b60af943fff94d32567fc98e0de71e44c17f9d8d9c923959b7b456",
        size: 509422,
    },
    Jar {
        games: &["1.17"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17-1.0.79.jar",
        sha256: "e2919562f513ae20eec86cee994c6148f72288e8fd9e6dfbf6e67349b940e421",
        size: 509426,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.5-1.0.79.jar",
        sha256: "2b1cb486220c2ad1ad7b9f12bfb6f0fea759234ecc021296f8c58e59af8023f9",
        size: 507717,
    },
    Jar {
        games: &["1.16.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.4-1.0.79.jar",
        sha256: "868b297fa0f249f88604797237942cb01410812859f9f3fcbb558046f0e7ef5c",
        size: 507717,
    },
    Jar {
        games: &["1.16.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.3-1.0.79.jar",
        sha256: "cc1a5492abc962af2da8f888d7513a822f886043352292ae172a235f01de42ae",
        size: 507713,
    },
    Jar {
        games: &["1.16.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.2-1.0.79.jar",
        sha256: "682a96eb1940954e0f0ba85ce31d28fb01dacfe22c2a6c67053dab7a2472129c",
        size: 507713,
    },
    Jar {
        games: &["1.16.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.1-1.0.79.jar",
        sha256: "af093896f0954875bdef9ea5b1db8faf77330f85c239ed45096c6d5e6d26ffcc",
        size: 507719,
    },
    Jar {
        games: &["1.16"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16-1.0.79.jar",
        sha256: "f755d6a42b1ed7fb9fc5cde4d730f84a47e67350e2f72bea0fbfb00bf2fa4856",
        size: 507719,
    },
    Jar {
        games: &["1.15.2", "1.16.1", "1.16.2", "1.16.3", "1.16.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15.2-1.16.4-1.0.79.jar",
        sha256: "dd932dccace2bb2d173848923ff7a40497a8673a3e09e8e117d42e2d81a74da0",
        size: 312797,
    },
    Jar {
        games: &["1.15.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.2-1.0.79.jar",
        sha256: "c94de08291dee83fde6801d9cb85619c4f603b9151e3fbfd1dbdae4daabbf213",
        size: 503089,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15-1.15.1-1.0.79.jar",
        sha256: "a76b7c77e8175f7b7d03d0dd831570bae503b956ce94a8301f31fa352809c591",
        size: 310640,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15-1.15.1-1.0.79.jar",
        sha256: "04005e71d707d4c7de1de204a5cb28baa98fab911f22968f9af91b0279c1a950",
        size: 312794,
    },
    Jar {
        games: &["1.15.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.1-1.0.79.jar",
        sha256: "e17b513bb23f466f308f6b5d12ed7f45295e10638f05bdfc90964569da3e9715",
        size: 503108,
    },
    Jar {
        games: &["1.15"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15-1.0.79.jar",
        sha256: "c5f64b4fb7a1eb44cef8e92a453707da3f288cfc9c89934000c41ac45bf8f3c1",
        size: 503109,
    },
    Jar {
        games: &["1.14", "1.14.1", "1.14.2", "1.14.3", "1.14.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.14-1.14.4-1.0.79.jar",
        sha256: "e9ff6c806190bb149ff22e9513364afbf547eb176e073047e9905f77571b172b",
        size: 310283,
    },
    Jar {
        games: &["1.14.2", "1.14.3", "1.14.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.14.2-1.14.4-1.0.79.jar",
        sha256: "69265e1b61ece252b97556ce46fee7ddcc54f2ac1056d7e5d52cbbd11de7c2f0",
        size: 312537,
    },
    Jar {
        games: &["1.14.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.4-1.0.79.jar",
        sha256: "62f12cee263f31822c3ebef253e27d9f86609d6de1ad074a357838aa68e31ec1",
        size: 502591,
    },
    Jar {
        games: &["1.14.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.3-1.0.79.jar",
        sha256: "790f681fd45981b7ed6f97a3a67154414f1efbb50efe29a3f906df6549ed4889",
        size: 502603,
    },
    Jar {
        games: &["1.14.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.2-1.0.79.jar",
        sha256: "e522f330776eee82554289c1861fd18c59a70458d76d2222b25648fc1c8b8891",
        size: 502609,
    },
    Jar {
        games: &["1.14.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.1-1.0.79.jar",
        sha256: "09fee7dd9134f7bce41e023d19d0073fdaf5e8652726f767a3a8909809d6fd07",
        size: 502607,
    },
    Jar {
        games: &["1.14"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14-1.0.79.jar",
        sha256: "af51ace948e1127c8f43556522fb9339df9e24f4e9a9c8eb9d58055b38ed6e02",
        size: 502605,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.13.2-1.0.79.jar",
        sha256: "ad64322a53cbae8e6f8171323df1d29f277a10bc02d873101f5252cef4c992fc",
        size: 295657,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.13.2-1.0.78.jar",
        sha256: "c4458f4904b0bd11311a372ba4fe6c09855fc1b23b91ca26f981b9a11b19d036",
        size: 469580,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.12.2-1.0.79.jar",
        sha256: "41060be3e7847514d0fad7a55db7f33ce9f6b0d4f2a2cbe791e411a666f6ac60",
        size: 313037,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.12.2-1.0.78.jar",
        sha256: "16963a90a0253b556fc0708a169f3fe3e137403fead04c8bb996257bb47b70a6",
        size: 475572,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.11.2-1.0.79.jar",
        sha256: "cf4d620b6ca2fcd9aa2cba047c3156689af29a2224992490c1f805c10e0de47c",
        size: 309700,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.11.2-1.0.78.jar",
        sha256: "374b6a4a19267196f04b79acb59ef9dbeec488b6adedeb3aa6affc16b4b23616",
        size: 475616,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.10.2-1.0.79.jar",
        sha256: "cf5ba4053742a8daaab26225f93bf779a807128efe54fab794c2beaf3331f1e8",
        size: 309701,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.10.2-1.0.78.jar",
        sha256: "292360ffc6544bf46547fce9ad76b1cb485042969486e477929ba76b5d11201d",
        size: 475641,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.9.4-1.0.79.jar",
        sha256: "7ab5f1096fe5572305474577075e73b920ddcc4f3f34d46f15b8e436a04ee9c5",
        size: 309739,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.9.4-1.0.78.jar",
        sha256: "0052f43b839bde741c61f6460bf49437abe595b04525e25d0aacade5d85394aa",
        size: 475653,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Forge,
        file: "fenekskins-forge-1.8.9-1.0.79.jar",
        sha256: "b63d392759af59644aa8a68b846460e1573b4b251d325a141da1f8e1cccf1a20",
        size: 308853,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.8.9-1.0.78.jar",
        sha256: "56ed675fa89d7d24d1cc9eac5a824b557b9635918399e84d7404aae1a8d4c77b",
        size: 474684,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.7.10-1.0.79.jar",
        sha256: "3cf278ad41d7ef4ae157de54b61d0fc8f2f85b0e1df39614a3cabf2f516e079f",
        size: 315188,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.7.10-1.0.78.jar",
        sha256: "3126a03a05413e8d5ccbaf00a9a476c0da2ce3e445837a0144bc1c6b40be926c",
        size: 476992,
    },
];

/// The jar for this game version and loader, if there is a pinned one.
pub fn find(game: &str, loader: Option<LoaderKind>) -> Option<&'static Jar> {
    find_in(JARS, game, loader)
}

fn find_in<'a>(table: &'a [Jar], game: &str, loader: Option<LoaderKind>) -> Option<&'a Jar> {
    let target = Target::for_game(game, loader)?;
    table
        .iter()
        .find(|j| j.games.contains(&game) && j.target == target && j.pinned())
}

/// The mod version a game of this release and loader would start with now.
pub fn coming(
    listed: Option<&list::List>,
    game: &str,
    loader: Option<LoaderKind>,
) -> Option<String> {
    choose(JARS, listed, game, loader).map(|pick| pick.version)
}

/// `fenekskins-*.jar`, in any case (Windows names are case-insensitive).
pub fn is_ours(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.len() > PREFIX.len() + JAR_SUFFIX.len()
        && lower.starts_with(PREFIX)
        && lower.ends_with(JAR_SUFFIX)
}

/// A temporary file an interrupted write of ours left (see `storage::atomic`).
fn is_our_temp(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(&format!(".{PREFIX}")) && lower.contains(".jar.tmp-")
}

/// A jar or temporary file of the mod under its name before 1.0.0
/// ([`OLD_PREFIX`]): only ever removed.
pub fn was_ours(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    (lower.len() > OLD_PREFIX.len() + JAR_SUFFIX.len()
        && lower.starts_with(OLD_PREFIX)
        && lower.ends_with(JAR_SUFFIX))
        || (lower.starts_with(&format!(".{OLD_PREFIX}")) && lower.contains(".jar.tmp-"))
}

/// The API address a test build passes to the mod
/// (`LAUNCHER_SKINS_URL`, as in `skins::base`). A release build passes none
/// and the mod uses its own default, `https://skins.lapi.sh`.
pub fn mod_api() -> Option<&'static str> {
    option_env!("LAUNCHER_SKINS_URL").and_then(api_value)
}

/// An http(s) URL of printable ASCII, so it is one JVM argument.
fn api_value(raw: &str) -> Option<&str> {
    let raw = raw.trim();
    let url = url::Url::parse(raw).ok()?;
    (matches!(url.scheme(), "https" | "http")
        && url.host_str().is_some()
        && raw.len() <= 256
        && raw.bytes().all(|b| b.is_ascii_graphic()))
    .then_some(raw)
}

/// The file at `path`, if it is a regular file with the jar's size and hash.
/// The bytes returned are the ones checked.
fn read_verified(path: &Path, jar: &Pick) -> Option<Vec<u8>> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() != jar.size {
        return None;
    }
    let mut bytes = Vec::with_capacity(usize::try_from(jar.size).ok()?);
    std::fs::File::open(path)
        .ok()?
        .take(jar.size + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let expected = Sha256::parse(&jar.sha256).ok()?;
    (bytes.len() as u64 == jar.size
        && hex::encode(Sha256Hasher::digest(&bytes)) == expected.as_str())
    .then_some(bytes)
}

/// The jar's verified bytes from [`MANAGED_DIR`], downloading it first when
/// it is missing or damaged and a transport is given.
async fn managed_bytes(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    jar: &Pick,
    cancel: &CancelToken,
) -> Option<Vec<u8>> {
    let path = resolve_managed_path(root, &jar.managed()).ok()?;
    let check = |path: PathBuf| {
        let jar = jar.clone();
        async move {
            tokio::task::spawn_blocking(move || read_verified(&path, &jar))
                .await
                .ok()
                .flatten()
        }
    };
    if let Some(bytes) = check(path.clone()).await {
        return Some(bytes);
    }
    let transport = transport?;
    let request = DownloadRequest {
        source: SourcePolicy::SkinsMod,
        url: SourcePolicy::SkinsMod.check(&jar.url).ok()?,
        path: jar.managed(),
        size: jar.size,
        digest: Digest::Sha256(Sha256::parse(&jar.sha256).ok()?),
        label: Some(jar.file.clone()),
    };
    let executor = Executor::new(transport.clone(), root.clone(), ExecutorConfig::default());
    let job = Uuid::new_v4();
    let run = executor.run(job, vec![request], cancel, &NoProgress);
    if tokio::time::timeout(DOWNLOAD_TIMEOUT, run).await.is_err() {
        // Cut off mid-run: its staging folder is not cleaned up by the run.
        let _ = tokio::fs::remove_dir_all(root.download_staging(job)).await;
        return None;
    }
    // Checked again: what the game gets is what was verified.
    check(path).await
}

/// Makes `mods` hold exactly `keep` of the launcher's jars: our other jars
/// (old versions, other loaders) and our stale temporary files are removed,
/// `keep` is written atomically unless the same file is there already.
/// Directories and every file not named like ours are left alone; `mods` is
/// created only to hold `keep`.
fn sync_mods(mods: &Path, keep: Option<(&Pick, &[u8])>) -> std::io::Result<()> {
    // A link or junction the game left as its mods folder is never followed.
    if !crate::sandbox::plain_way(mods, Path::new("x")) {
        return Err(std::io::Error::other("the mods folder is a link"));
    }
    if keep.is_some() {
        std::fs::create_dir_all(mods)?;
    }
    let entries = match std::fs::read_dir(mods) {
        Ok(entries) => entries,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && keep.is_none() => return Ok(()),
        Err(e) => return Err(e),
    };
    let keep_name = keep.map(|(jar, _)| jar.file.as_str());
    let mut failed = None;
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if Some(name) == keep_name || !(is_ours(name) || is_our_temp(name) || was_ours(name)) {
            continue;
        }
        // Not followed: a link is removed itself, a directory never.
        let path = entry.path();
        match std::fs::symlink_metadata(&path) {
            Ok(m) if m.is_dir() => continue,
            Ok(_) => {}
            Err(e) => {
                failed.get_or_insert(e);
                continue;
            }
        }
        if let Err(e) = std::fs::remove_file(&path) {
            failed.get_or_insert(e);
        }
    }
    let Some((jar, bytes)) = keep else {
        return failed.map_or(Ok(()), Err);
    };
    let target = mods.join(&jar.file);
    if let Some(error) = failed {
        // Two versions of the mod side by side would stop the loader; better
        // none of ours this time.
        if std::fs::symlink_metadata(&target).is_ok_and(|m| !m.is_dir()) {
            let _ = std::fs::remove_file(&target);
        }
        return Err(error);
    }
    if read_verified(&target, jar).is_some() {
        return Ok(());
    }
    if std::fs::symlink_metadata(&target).is_ok_and(|m| m.file_type().is_symlink()) {
        std::fs::remove_file(&target)?;
    }
    crate::storage::atomic::write(&target, bytes)
}

/// The frame counter of "Smooth play" (`mod/agents/frames`): one Java agent
/// for every release and loader, from its own release folder ([`release_of`]).
pub const FRAMES: Jar = Jar {
    games: &[],
    target: Target::Agent,
    file: "fenekskins-frames-1.0.66.jar",
    sha256: "ee79274b414ccbca648cb8c52c52b339d85ea24d1ab11e0987845230a425d0a7",
    size: 156144,
};

/// The verified frame counter for `-javaagent:<jar>=<file>`, downloaded first when it
/// is missing. `None` when it is not pinned, cannot be had, or its path has a `=`.
pub async fn frames_agent(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    cancel: &CancelToken,
) -> Option<PathBuf> {
    frames_agent_of(&FRAMES, root, transport, cancel).await
}

async fn frames_agent_of(
    jar: &Jar,
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    cancel: &CancelToken,
) -> Option<PathBuf> {
    if !jar.pinned() {
        return None;
    }
    let pick = Pick::of(jar, Capabilities::default());
    managed_bytes(root, transport, &pick, cancel).await?;
    resolve_managed_path(root, &pick.managed())
        .ok()
        .filter(|path| path.to_str().is_some_and(|p| !p.contains('=')))
}

/// What the launch needs to know about the installation.
pub struct Setup<'a> {
    pub game_version: &'a str,
    pub loader: Option<LoaderKind>,
    /// The installation's switch.
    pub enabled: bool,
    pub game_dir: &'a Path,
    /// The signed list kept for the player's update channel, checked.
    pub listed: Option<&'a list::List>,
}

/// The skins mod for one launch.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Prepared {
    /// The mod is in `mods/`, or the agent below is passed.
    pub active: bool,
    /// The verified agent jar for `-javaagent` (no loader).
    pub agent: Option<PathBuf>,
    /// The mod version actually prepared for this launch when [`Self::active`] is true.
    pub version: Option<String>,
    /// Capabilities of the jar actually prepared for this launch.
    pub capabilities: Capabilities,
    /// A fixed message for the log when the game starts without the mod
    /// although it should have it.
    pub problem: Option<&'static str>,
}

/// Brings the installation's `mods/` and the agent in line with its switch.
/// Never fails: problems end up in [`Prepared::problem`].
pub async fn prepare(
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    setup: &Setup<'_>,
    cancel: &CancelToken,
) -> Prepared {
    prepare_with(JARS, root, transport, setup, cancel).await
}

async fn prepare_with(
    table: &[Jar],
    root: &DataRoot,
    transport: Option<&HttpTransport>,
    setup: &Setup<'_>,
    cancel: &CancelToken,
) -> Prepared {
    let jar = setup
        .enabled
        .then(|| choose(table, setup.listed, setup.game_version, setup.loader))
        .flatten();
    let bytes = match &jar {
        Some(jar) => managed_bytes(root, transport, jar, cancel).await,
        None => None,
    };
    let mut prepared = Prepared::default();
    // A cancelled launch leaves `mods/` as it was.
    if cancel.is_cancelled() {
        return prepared;
    }
    // Jars under the old name are never used again (see [`OLD_PREFIX`]); a
    // link there is removed itself, not followed.
    if let Ok(old) = resolve_managed_path(root, OLD_MANAGED_DIR) {
        let _ = tokio::fs::remove_dir_all(old).await;
    }
    if jar.is_some() && bytes.is_none() {
        prepared.problem = Some("Fenek Skins could not be downloaded; the game starts without it");
    }
    // `mods/` holds our jar only with a loader that takes mods; otherwise ours are
    // removed and the agent is passed instead.
    let agent = Target::for_game(setup.game_version, setup.loader).is_some_and(Target::is_agent);
    let keep = match (agent, &jar, bytes.as_ref()) {
        (false, Some(jar), Some(bytes)) => Some((jar.clone(), bytes.clone())),
        _ => None,
    };
    let mods = setup.game_dir.join("mods");
    let wanted = keep.is_some();
    let synced = tokio::task::spawn_blocking(move || {
        sync_mods(
            &mods,
            keep.as_ref().map(|(jar, bytes)| (jar, bytes.as_slice())),
        )
    })
    .await;
    match synced {
        Ok(Ok(())) => prepared.active = wanted,
        _ => {
            prepared.problem = Some(if wanted {
                "Fenek Skins could not be put into the mods folder; the game starts without it"
            } else {
                "An old copy of Fenek Skins could not be removed from the mods folder"
            });
        }
    }
    if agent && let (Some(jar), Some(_)) = (&jar, &bytes) {
        match resolve_managed_path(root, &jar.managed()) {
            // `-javaagent:<jar>=<options>`: a path with `=` would be cut there.
            Ok(path) if path.to_str().is_some_and(|p| !p.contains('=')) => {
                prepared.agent = Some(path);
                prepared.active = true;
            }
            _ => {
                prepared.problem = Some(
                    "Fenek Skins cannot start from a data folder whose path contains '='; \
                     the game starts without it",
                );
            }
        }
    }
    if prepared.active
        && let Some(jar) = jar
    {
        prepared.version = Some(jar.version);
        prepared.capabilities = jar.capabilities;
    }
    prepared
}

pub mod list;

#[cfg(test)]
mod tests;
