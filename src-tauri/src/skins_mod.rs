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
pub const MOD_VERSION: &str = "1.0.71";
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
/// Bands whose jars have no guard: before 1.16.5, where the game ticks things otherwise
/// (Forge 1.7.10 to 1.12.2 have it from [`LEGACY_GUARD_FROM`], agents from [`AGENT_GUARD_FROM`]).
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
/// agents from 1.16 on and from 1.7.10 to 1.12.2 from [`AGENT_GUARD_FROM`].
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

/// Whether a crash search can play a world of this game: Quick Play opens one (1.20 on)
/// and the active mod's jar for the loader counts the world's ticks (its game layers in
/// Mojang's names, the same jars as the guard's).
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

fn builtin_capabilities(game: &str, loader: Option<LoaderKind>) -> Capabilities {
    let build = Build::find(game, loader);
    Capabilities {
        probe: released(PROBE_FROM),
        touch: released(TOUCH_FROM),
        guard: released(GUARD_FROM)
            && (guarded_build(game, loader)
                || (released(LEGACY_GUARD_FROM) && legacy_guarded_build(game, loader))
                || (released(GUARD_1_16_FROM) && guarded_1_16_build(game, loader))
                || (released(AGENT_GUARD_FROM) && agent_guarded_build(game, loader))),
        world_probe: released(WORLD_PROBE_FROM) && world_probe_build(game, loader),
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
        let shared_1_15 =
            game.starts_with("1.15") && jar.games.iter().any(|g| !g.starts_with("1.15"));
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
            && crate::launch::server::opens_worlds(game, loader);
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
/// skins-mod-v1.0.71 (its signed stable list): SHA-256 and sizes, except the LabyMod jar, which
/// each launcher release moves to the jar the stable list carries then (the public
/// build's skins mod check compares it with the jar built from the release's tag).
/// A new mod version is a new release and a new table; an entry that is not filled
/// in is never used.
pub const JARS: &[Jar] = &[
    Jar {
        games: &["26.4.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4.1-1.0.71.jar",
        sha256: "1ee6cfb1a30129f32608c279427d49a795ae0c42281ba5eae9a638d3fee30512",
        size: 314763,
    },
    Jar {
        games: &["26.4.1"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4.1-1.0.71.jar",
        sha256: "cc64c34215b253516430805baac0c4d4bfaef07b694e9195adfc552666feab6f",
        size: 321970,
    },
    Jar {
        games: &["26.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4-1.0.71.jar",
        sha256: "d1630d7381253774354eb7c274d9aa6f0054249699c090b510f78adbd279953e",
        size: 314760,
    },
    Jar {
        games: &["26.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.4-1.0.71.jar",
        sha256: "ed46efe164ccb94ef3cf49e1614ad614f53fa839eb20d4da69591c29ac817042",
        size: 311168,
    },
    Jar {
        games: &["26.4"],
        target: Target::Forge,
        file: "fenekskins-forge-26.4-1.0.71.jar",
        sha256: "7261791ced78b37b6dce3e45ab65a64dcd75994d5cf9920c89f00d48f406f892",
        size: 311453,
    },
    Jar {
        games: &["26.4"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4-1.0.71.jar",
        sha256: "9793d0e3401d0507d839021598ba14a6cc397dc57838d367ff9d5a62954e4821",
        size: 321970,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.1-26.3-1.0.71.jar",
        sha256: "cd92dc64729631207944bb6a4dbf7922f7c742eecaa69a21bbc44afcc4f6bb0d",
        size: 313510,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.1-26.3-1.0.71.jar",
        sha256: "6c0a187ae4717aded5518768856ae7025d53a8017cdc82fa004c78ec7c770983",
        size: 309921,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Forge,
        file: "fenekskins-forge-26.1-26.3-1.0.71.jar",
        sha256: "3a825b4b9b185425cdec8896b409d7a6215d97380340789353ad3c8ded498d40",
        size: 310204,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Agent,
        file: "fenekskins-agent-26.1-26.3-1.0.71.jar",
        sha256: "a179038fc9fa8a77603558399ef5709f783018d02c03125ae6ac9e1cf0fd6835",
        size: 321557,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.11-1.0.71.jar",
        sha256: "e3743080d33b879e98d247e7e6e7bf5d80494e93693cf0120c77184a6d61a737",
        size: 309679,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.11-1.0.71.jar",
        sha256: "69604b846dfcbf46d63c6677136021e3660afb5ce78379a05a0e7a0ef8037005",
        size: 304485,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.11-1.0.71.jar",
        sha256: "9cc6719f54546195b4f50db6baa7056e6bdab822772bcedb039e0f23d33197bd",
        size: 304792,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.11-1.0.71.jar",
        sha256: "cc04e38473a4accf3d99b1cb485b9f680e0a124a618578b00f82b5e54f3afcad",
        size: 495088,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.9-1.21.10-1.0.71.jar",
        sha256: "5ada37555c8d48b223db5b18e69449ef876796bd0a421448c146b603aef1d43d",
        size: 304905,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.9-1.21.10-1.0.71.jar",
        sha256: "71ce514856e6cbf1740973f35a258d59cdc068289a986469fb11815f702b4cf9",
        size: 299817,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.9-1.21.10-1.0.71.jar",
        sha256: "159c0310817f18ad0847a8698c36898c9fc48c2617e6ac0e546ba487824a16e9",
        size: 300118,
    },
    Jar {
        games: &["1.21.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.10-1.0.71.jar",
        sha256: "d9a1e6b2c74c4115ea99853e238d340c246ecaa7c30582b244b2e09f3b048778",
        size: 494408,
    },
    Jar {
        games: &["1.21.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.9-1.0.71.jar",
        sha256: "bb622e42fe833203c40662dc39989fbc93f94154609e33a978c74174c39323ba",
        size: 494408,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.5-1.21.8-1.0.71.jar",
        sha256: "24f93ee3583565372f011b718ea3dfffa4131da26ad8de24d1022814cbfe1582",
        size: 303598,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.5-1.21.8-1.0.71.jar",
        sha256: "8f1b9fb3e6e2bc360426580a03162e1f81f6c8b364850a7fad671139e67e07de",
        size: 298443,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.5-1.21.8-1.0.71.jar",
        sha256: "68adba3518bb41ed66e701e147f0b47668a9a4d8ed1eac286ecc2215e2425d35",
        size: 298744,
    },
    Jar {
        games: &["1.21.8"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.8-1.0.71.jar",
        sha256: "6e812ed650de9b212841b76a64db650a894c8ce12e42de97263b86033348532d",
        size: 493267,
    },
    Jar {
        games: &["1.21.7"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.7-1.0.71.jar",
        sha256: "57d57626797587c4ee035a3274a0b35288058a5eaeb0565f2fa41d98724bc45a",
        size: 493277,
    },
    Jar {
        games: &["1.21.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.6-1.0.71.jar",
        sha256: "81aa698582ea384064cd10c7cb7a32242cbda4dcd49e653ab25a074ad7966f18",
        size: 493283,
    },
    Jar {
        games: &["1.21.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.5-1.0.71.jar",
        sha256: "f9478a7273ee690ca76c4397434300b3525e4212d30b6522b3a7e5a8e50b2efa",
        size: 493296,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.2-1.21.4-1.0.71.jar",
        sha256: "f6b14427d07fb96d3023902bf89c660a631de07d04d450d991ddfbb083c5eb4f",
        size: 303644,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.2-1.21.4-1.0.71.jar",
        sha256: "f0a86059114f5de367eb44087de02700262821c6573895da0b6f24b13191bc3e",
        size: 298510,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.2-1.21.4-1.0.71.jar",
        sha256: "b4549465714682151e5b7e1b47801bcbc0c1f655bf7b242e5e494d653fb05b7a",
        size: 298806,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.4-1.0.71.jar",
        sha256: "7bbfa8f81fa9d679850695e5f81b273050272062386114f2ad30ad4e60080213",
        size: 493307,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::LabyMod,
        file: "fenekskins-labymod-1.21.4-1.0.71.jar",
        sha256: "323c8eee47182338703aa4257ffcbfd89b369b6147d2b4020ee86dfc44ac233e",
        size: 489747,
    },
    Jar {
        games: &["1.21.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.3-1.0.71.jar",
        sha256: "bf2d633768e8dda196d47feb24934614fd8fe0ed57fe0ec1d9a43c85174caa83",
        size: 493318,
    },
    Jar {
        games: &["1.21.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.2-1.0.71.jar",
        sha256: "f4d9f3f1e1b72c48a4f29d435009ef8cffafad080199d0b1fce44f9a19e9780f",
        size: 493323,
    },
    Jar {
        games: &[
            "1.20.2", "1.20.3", "1.20.4", "1.20.5", "1.20.6", "1.21", "1.21.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.20.2-1.21.1-1.0.71.jar",
        sha256: "3730930c2aa600986f36cf475626c7f00af86134878ccfabf3b18517de319002",
        size: 310542,
    },
    Jar {
        games: &["1.20.5", "1.20.6", "1.21", "1.21.1"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.5-1.21.1-1.0.71.jar",
        sha256: "2fbffef01f96962e617829ae15c886d7ab81a39052eb5c5ed37d27f492ae7b01",
        size: 305428,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.1-1.0.71.jar",
        sha256: "3c5d0b2d532401adc509f7939eab48efad897673d0eadc30d333532b6828047e",
        size: 305723,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.1-1.0.71.jar",
        sha256: "e60a0d847adc8f91ea3c340f398e0483b928f8870ca182070bcc9a3e7cc97421",
        size: 498697,
    },
    Jar {
        games: &["1.21"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21-1.0.71.jar",
        sha256: "50e38c8a1155f6962452c370d990b877757d7f925470f19584ec1e64af780186",
        size: 498696,
    },
    Jar {
        games: &["1.20.6", "1.21"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.6-1.21-1.0.71.jar",
        sha256: "e68f4969865436c3f0b0dbb5f0306a04600a705d131ae7c486610796a6531c15",
        size: 311857,
    },
    Jar {
        games: &["1.20.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.6-1.0.71.jar",
        sha256: "f78cbb47437d8cb434c73ced627fe76e94949077a596bbbb40d61fbad2507bc7",
        size: 498707,
    },
    Jar {
        games: &["1.20.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.5-1.0.71.jar",
        sha256: "43a373ec9f183f53325b0ec315ce378ab9bf2d1e7e3c3e36346b2113c4b1b63e",
        size: 498725,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.2-1.20.4-1.0.71.jar",
        sha256: "4c11f4fca47a6998171312a010604708b5786b1192e724f57fffbc6372efcc79",
        size: 312549,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.2-1.20.4-1.0.71.jar",
        sha256: "c8befb6283a39de8e9f062f330936868a4f27fd4d4009a8b2a02e5e0ea5f9345",
        size: 312729,
    },
    Jar {
        games: &["1.20.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.4-1.0.71.jar",
        sha256: "134ba563ee7e609adb4c97e4b281b3d17a01acd286560fdab0c2e4da9bb12bc9",
        size: 498737,
    },
    Jar {
        games: &["1.20.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.3-1.0.71.jar",
        sha256: "584647a37380a66b3efdf25aa9d1b656d4c27011f40e6b0b7c843c65e528bb67",
        size: 498737,
    },
    Jar {
        games: &["1.20.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.2-1.0.71.jar",
        sha256: "945e5b08f193c127795fb6f1b4ad4a0bd144700408b1cc74d4da3551dff35fb9",
        size: 498716,
    },
    Jar {
        games: &[
            "1.15.2", "1.16", "1.16.1", "1.16.2", "1.16.3", "1.16.4", "1.16.5", "1.17", "1.17.1",
            "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4", "1.20",
            "1.20.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15.2-1.20.1-1.0.71.jar",
        sha256: "c348919807121932086bb6466cc16781d396b731e85e1854c6026e9e8da9263c",
        size: 312735,
    },
    Jar {
        games: &[
            "1.17.1", "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4",
            "1.20", "1.20.1",
        ],
        target: Target::Forge,
        file: "fenekskins-forge-1.17.1-1.20.1-1.0.71.jar",
        sha256: "b2837ecde10c79724089b76502b9ed602ec564fa119651bc776355805683574e",
        size: 307643,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Forge,
        file: "fenekskins-forge-1.16.5-1.0.71.jar",
        sha256: "2c79b75f71d81ffd40a9c9d0787154cf91c4fba5c90116fac4e1272ac0d7461b",
        size: 310772,
    },
    Jar {
        games: &["1.20.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.1-1.0.71.jar",
        sha256: "a75ac6b3c759ca9093783c9eeb46ac86c29c076522ad9355464e2866c494bc61",
        size: 499516,
    },
    Jar {
        games: &["1.20"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20-1.0.71.jar",
        sha256: "7902cfe999d516688e95478898481f3cc0015e1c0e532065ebb02571a75c4e23",
        size: 499515,
    },
    Jar {
        games: &["1.19.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.4-1.0.71.jar",
        sha256: "426721ec1fb00879aa111aee4480ee6507111d0a15e1fcdc32abbc4653e044be",
        size: 499508,
    },
    Jar {
        games: &["1.19.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.3-1.0.71.jar",
        sha256: "d91f738b44d94dcf703bde48643d72d41658fec490ca3d511e2d98b0ab016dd5",
        size: 499496,
    },
    Jar {
        games: &["1.19.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.2-1.0.71.jar",
        sha256: "65b83ed8d8406cb57da536fc3ad5332f282b6907b6f4e6b768d66ea3448d9049",
        size: 499500,
    },
    Jar {
        games: &["1.19.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.1-1.0.71.jar",
        sha256: "e69b85a4f604a1ca0030978f032c23c321b41db1abac32f314ffe83a0307a31e",
        size: 499498,
    },
    Jar {
        games: &["1.19"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19-1.0.71.jar",
        sha256: "1189058a86dea2c960bbb2a6a4a5d3d65745d63e883f33f40c18f20f4b0e6a1d",
        size: 498847,
    },
    Jar {
        games: &["1.18.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.2-1.0.71.jar",
        sha256: "2c8ebd31b35da19d9a7216ab8954dd4f7154f02a49a74bb373f1c7963adb05c4",
        size: 498834,
    },
    Jar {
        games: &["1.18.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.1-1.0.71.jar",
        sha256: "4a510c2600dc9077e2be9f71710fe260a76ecf0e26ddc964cb9ff4c148708bf2",
        size: 498836,
    },
    Jar {
        games: &["1.18"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18-1.0.71.jar",
        sha256: "d41989121cfeff7b136f964f74d07be813e2effb780e49c12d1390ae30e6ddeb",
        size: 498836,
    },
    Jar {
        games: &["1.17.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17.1-1.0.71.jar",
        sha256: "9b6eb4ba426db086f65c45587d21c840ac2c1aadc4b5bb5e3f726d9c19a12e46",
        size: 498829,
    },
    Jar {
        games: &["1.17"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17-1.0.71.jar",
        sha256: "49248fe81755708c8a914dfce02df84e038a7780cac687d53ee64ccf2260128f",
        size: 498833,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.5-1.0.71.jar",
        sha256: "7f30a95a99ee04e7d0262746b582c8be39e920cadfdb621dcd8743815cbc4f1b",
        size: 497168,
    },
    Jar {
        games: &["1.16.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.4-1.0.71.jar",
        sha256: "b70aa898881d88f73acc3c9ee57fc3c101ed149599944d16e151ad8d211ac0f8",
        size: 497168,
    },
    Jar {
        games: &["1.16.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.3-1.0.71.jar",
        sha256: "2c8cac66db21de2f1f4c4cf63dfaab853abdcf89c90d7a72fe516db6fa477fea",
        size: 497166,
    },
    Jar {
        games: &["1.16.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.2-1.0.71.jar",
        sha256: "47e5bc3d4351c41e10c0a7d2e9b0cb934547a929bed9b0fed63355f964f2d206",
        size: 497166,
    },
    Jar {
        games: &["1.16.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.1-1.0.71.jar",
        sha256: "c3ef50a302172e5fdde7a82db9d0382e6bd35b4e8e8774647d3510b5afdd8b95",
        size: 497171,
    },
    Jar {
        games: &["1.16"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16-1.0.71.jar",
        sha256: "ac0f505cbca1dc59b26d08e24c5eaf2c574e7295f1784189eaf7810431966be7",
        size: 497171,
    },
    Jar {
        games: &["1.15.2", "1.16.1", "1.16.2", "1.16.3", "1.16.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15.2-1.16.4-1.0.71.jar",
        sha256: "5dbe3760bc521508035f18d6fd0b7761cec9f975eea6fcfb51d30c2736b827f4",
        size: 302301,
    },
    Jar {
        games: &["1.15.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.2-1.0.71.jar",
        sha256: "16a0e96629c40c38d64d1472423300c2b9495a95f0bcae0559a08d8dc81106a6",
        size: 492561,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15-1.15.1-1.0.71.jar",
        sha256: "98841779fb9be18f2fea40712d3f81bcbb10c637e659f303a2b427f9fb71f079",
        size: 300120,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15-1.15.1-1.0.71.jar",
        sha256: "685aa78ab612724eac433960eda8f8e08fe9f8ca66154a7eeb8294b20ee28cb1",
        size: 302302,
    },
    Jar {
        games: &["1.15.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.1-1.0.71.jar",
        sha256: "479e5e1e4f05b67b228b5b46a61a5f58a554ae03afddee5d4667b6e1f2fdb120",
        size: 492580,
    },
    Jar {
        games: &["1.15"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15-1.0.71.jar",
        sha256: "fcdc978b8da1a9045325c47c7b8bbfa9e36a584111e651016242ac29085853d1",
        size: 492580,
    },
    Jar {
        games: &["1.14", "1.14.1", "1.14.2", "1.14.3", "1.14.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.14-1.14.4-1.0.71.jar",
        sha256: "05ac0abdddd3c0b54f2de98b392b392d7bfc9db5f208b6b3e395dd35749f5559",
        size: 299763,
    },
    Jar {
        games: &["1.14.2", "1.14.3", "1.14.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.14.2-1.14.4-1.0.71.jar",
        sha256: "9f32f38018839f3a516e57a9b0ebd9bb743ceff3413ff275f09fadc64abca1c8",
        size: 302038,
    },
    Jar {
        games: &["1.14.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.4-1.0.71.jar",
        sha256: "1e3414e1634cd737f9d531b8670ca54027c8ccd1bf8d76c44ad238e727f48e9e",
        size: 492061,
    },
    Jar {
        games: &["1.14.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.3-1.0.71.jar",
        sha256: "9c586d6067c1ecc50c1692ac27c46c441ded66ee0214fdd6f08c28daeb09483e",
        size: 492076,
    },
    Jar {
        games: &["1.14.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.2-1.0.71.jar",
        sha256: "bdb55136eea61c7cb4381045c2bd477e6301105f2db7a77eeb8f5f41d6c76793",
        size: 492079,
    },
    Jar {
        games: &["1.14.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.1-1.0.71.jar",
        sha256: "3ac17a52362302ea7bf2041c6ad67c1e54e6aa8a61bcd5f44afdc950cc4cf947",
        size: 492078,
    },
    Jar {
        games: &["1.14"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14-1.0.71.jar",
        sha256: "32e8ce8270fd0ef07e660b945bf403eb18e9a5bb3a87cb68ad692f6f31e0aad9",
        size: 492076,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.13.2-1.0.71.jar",
        sha256: "b692dffe4f7ecdba2ebefad665f5c771c32a884bbfc7f6c38be715a56cb8a96e",
        size: 285703,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.13.2-1.0.71.jar",
        sha256: "9cc91690a6b701f2ca9f6b9a45984d9d6797e521eccb6b7e63c21c2b75dd6977",
        size: 462389,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.12.2-1.0.71.jar",
        sha256: "9ae85a31d813bb0c3b6f64997bbb649dd2daacc32ccf009b456b6e410736f8ff",
        size: 302752,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.12.2-1.0.71.jar",
        sha256: "6105fffcade0d3871190c9c08932675d159970969d73b59dd27c4e28157a5b14",
        size: 468216,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.11.2-1.0.71.jar",
        sha256: "e322507ee9175ccf2a3ab2430470ced5bd04565d17e7adef508ee70617d6efd4",
        size: 299473,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.11.2-1.0.71.jar",
        sha256: "646b92d38142f797a8396ed7413acd48acfb9811af0f396417cbd18c4dc20edd",
        size: 468264,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.10.2-1.0.71.jar",
        sha256: "9d962f8a798cdabf6f835584f30596f67f73769a99ea5c77700facc37f05af5a",
        size: 299474,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.10.2-1.0.71.jar",
        sha256: "49d95e665f195891fa6dc6a02a042a37350224a22ca35367d25ca66a9581fcb4",
        size: 468285,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.9.4-1.0.71.jar",
        sha256: "1f56923378737658ba534d30efc4c742c049604cd39ca0864331d4d27ee28df1",
        size: 299512,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.9.4-1.0.71.jar",
        sha256: "828b92d5f7c84bf8d7a34f39b7ef554106209c6de5cd88bf14454abe4a1351a6",
        size: 468301,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Forge,
        file: "fenekskins-forge-1.8.9-1.0.71.jar",
        sha256: "97023253f4c4f53de1fd7eee3bc92a4e5bfb154d5021b605f6a4703294fb4415",
        size: 298628,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.8.9-1.0.71.jar",
        sha256: "20d8144a27c19fb1bf10765d6d073c2bd7cbd826b27a232525bdb3915295022e",
        size: 467324,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.7.10-1.0.71.jar",
        sha256: "5642df69e7d09271c22242b5f62081890a68b19ca1cbecfe61b18d5ca13d1a13",
        size: 304911,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.7.10-1.0.71.jar",
        sha256: "dbfa274fb701ba853c4c2b455aaaf960d45c12823bfb6af3a0b00ca21a112647",
        size: 469640,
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
