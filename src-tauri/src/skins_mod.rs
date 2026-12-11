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
pub const MOD_VERSION: &str = "1.0.42";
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
    loader.is_some() && crate::launch::server::opens_worlds(game) && guarded_build(game, loader)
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
            && crate::launch::server::opens_worlds(game);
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
        && crate::launch::server::opens_worlds(game);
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
    build(Target::Fabric, "26.4.1-rc-1", &["26.4.1-rc-1"]),
    build(Target::Agent, "26.4.1-rc-1", &["26.4.1-rc-1"]),
    // Releases the slot held, kept once it moved on (mod/mc-kept).
    build(Target::Fabric, "26.4", &["26.4"]),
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
/// skins-mod-v1.0.42 (its signed stable list): SHA-256 and sizes, except the LabyMod jar, which
/// each launcher release moves to the jar the stable list carries then (the public
/// build's skins mod check compares it with the jar built from the release's tag).
/// A new mod version is a new release and a new table; an entry that is not filled
/// in is never used.
pub const JARS: &[Jar] = &[
    Jar {
        games: &["26.4.1-rc-1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4.1-rc-1-1.0.42.jar",
        sha256: "0d8abe1ce196887274d12ad4988bf579aa6533f8c1f8016243eb1d63828bce57",
        size: 280676,
    },
    Jar {
        games: &["26.4.1-rc-1"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4.1-rc-1-1.0.42.jar",
        sha256: "144359c9d100460e366a126777e0f6a0299617338e2a9e8d990b47997a37e977",
        size: 290129,
    },
    Jar {
        games: &["26.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4-1.0.41.jar",
        sha256: "43604dcc83e87789c6303741669e9542ea090c3d0abda8cb2a84474a526048f3",
        size: 280669,
    },
    Jar {
        games: &["26.4"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4-1.0.41.jar",
        sha256: "cea9f62992d00ec2816f13130d32c44e50787832332753af819389bf9e1ea5a5",
        size: 290124,
    },
    Jar {
        games: BAND_26_1_26_3,
        target: Target::Fabric,
        file: "fenekskins-fabric-26.1-26.3-1.0.41.jar",
        sha256: "151b5263ac8865a5e18cbea34b81a4fce5934e4b80ccd54045b2743307e8a913",
        size: 280507,
    },
    Jar {
        games: BAND_26_1_26_3,
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.1-26.3-1.0.41.jar",
        sha256: "74fccd13bb8509d10f05c155a3debabd801085f14b378a5579d011724ce64135",
        size: 276818,
    },
    Jar {
        games: BAND_26_1_26_3,
        target: Target::Forge,
        file: "fenekskins-forge-26.1-26.3-1.0.41.jar",
        sha256: "882f03046d4348c0d8dc6b3be08420623f06a1759d2e4e15fe3a783e988960ea",
        size: 277116,
    },
    Jar {
        games: BAND_26_1_26_3,
        target: Target::Agent,
        file: "fenekskins-agent-26.1-26.3-1.0.41.jar",
        sha256: "ad28151608856ae98692c5f04dd2a3a155bb2b9657dae7c20dd9a8112f77f44c",
        size: 289675,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.11-1.0.41.jar",
        sha256: "b35e5b85f073baeaa4dde0f6f1b60054da3a56c86a75ff36c31713d4657fafa1",
        size: 279185,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.11-1.0.41.jar",
        sha256: "9f9acb31a1d76e5caa59008d406ee810d89f18fc16770bc5d94c449720c442d5",
        size: 274420,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.11-1.0.41.jar",
        sha256: "da0e61a8f8bd819335135ef6c359c218ccc7453b77db9203a49f983f850880e5",
        size: 274728,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.11-1.0.41.jar",
        sha256: "3c314e18389a71e41a3b273643656bcf4b4c29ef10437f263a11ef62ad92945b",
        size: 465725,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.9-1.21.10-1.0.41.jar",
        sha256: "c35bf5c59d67f17815d0efe064e51abeed259a00aa565177afd09d21293a9a5e",
        size: 275628,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.9-1.21.10-1.0.41.jar",
        sha256: "1d16961fca3ec74c2e2fb52ea521434f41bf334559d7be545f70b65bcdb81358",
        size: 270926,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.9-1.21.10-1.0.41.jar",
        sha256: "2084a49485e24f972af5ef852fd609e0e34884c4db3984bc9779f1f4100313c0",
        size: 271228,
    },
    Jar {
        games: &["1.21.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.10-1.0.41.jar",
        sha256: "aaa3a64a3ffd9a597d75895d4a00ccdc5ff556876480a4e5af13a89e79d656c1",
        size: 465042,
    },
    Jar {
        games: &["1.21.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.9-1.0.41.jar",
        sha256: "5d07e450da05dc36c32ee7c25b263461f85afca3484d29502ac4ca647e653666",
        size: 465042,
    },
    Jar {
        games: BAND_1_21_5_1_21_8,
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.5-1.21.8-1.0.41.jar",
        sha256: "5b29ee0a0dbe4375b067fe587162d8414dcd95d9d88dea3027e62b0ccf3a0bae",
        size: 274368,
    },
    Jar {
        games: BAND_1_21_5_1_21_8,
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.5-1.21.8-1.0.41.jar",
        sha256: "8c9cda38658aaf18175d33dc4231cc5971159df4c64beb59fed5f90626992f30",
        size: 269607,
    },
    Jar {
        games: BAND_1_21_5_1_21_8,
        target: Target::Forge,
        file: "fenekskins-forge-1.21.5-1.21.8-1.0.41.jar",
        sha256: "5afd682bd9a34cb07417bf47ed83ca9e0453c09d3d2de041edea9a9380f1ab5b",
        size: 269908,
    },
    Jar {
        games: &["1.21.8"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.8-1.0.41.jar",
        sha256: "a06330ba73083fec0551383eb40e1c2a581faed106b2fec3d84d6f3f66063137",
        size: 463973,
    },
    Jar {
        games: &["1.21.7"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.7-1.0.41.jar",
        sha256: "45df382447036b3a1825806cde029c7862ea8636f1a5dcd4e53c90305e574e85",
        size: 463978,
    },
    Jar {
        games: &["1.21.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.6-1.0.41.jar",
        sha256: "0a4f3b4cb49d3dfc86896a3816ad8203db4c3b6e32139617c93e8d75dccbfe5b",
        size: 463983,
    },
    Jar {
        games: &["1.21.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.5-1.0.41.jar",
        sha256: "3e110ee7363ee8ba7c429046f72d194baa2796a273e54daa85beb79a80f993cf",
        size: 463997,
    },
    Jar {
        games: BAND_1_21_2_1_21_4,
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.2-1.21.4-1.0.41.jar",
        sha256: "73cf9505f1fefdef313d59930c37eddebca1265607ef2f7bef3d4e707c2f4976",
        size: 274411,
    },
    Jar {
        games: BAND_1_21_2_1_21_4,
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.2-1.21.4-1.0.41.jar",
        sha256: "f44c5ced3e1d27e075c231d496c468be30c795f2cdcbeba23d0aefdb2eb04978",
        size: 269648,
    },
    Jar {
        games: BAND_1_21_2_1_21_4,
        target: Target::Forge,
        file: "fenekskins-forge-1.21.2-1.21.4-1.0.41.jar",
        sha256: "d3a7eed681a5ff96ccaadd0caafca72a53d4d56746391302210ee08b6a4ee22f",
        size: 269945,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.4-1.0.41.jar",
        sha256: "ee23621c968991af7ebd76de709da2dccce5a2f748c42513d20e92d8cff43478",
        size: 463996,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::LabyMod,
        file: "fenekskins-labymod-1.21.4-1.0.41.jar",
        sha256: "e3fb5b610f58efe44eb38cbdcd875a692d99eab710b586c54e22ff295572bf50",
        size: 460539,
    },
    Jar {
        games: &["1.21.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.3-1.0.41.jar",
        sha256: "53592243cf7a7b820d40c97e691d54e4c7ab3c5a33c45d9e3f454f62380874dc",
        size: 464002,
    },
    Jar {
        games: &["1.21.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.2-1.0.41.jar",
        sha256: "65b7d62e9e49e8bbdf8f3173dc1b0b6e3578a578abc0ae9abbcb17674d97e2b5",
        size: 464011,
    },
    Jar {
        games: BAND_1_20_2_1_21_1,
        target: Target::Fabric,
        file: "fenekskins-fabric-1.20.2-1.21.1-1.0.41.jar",
        sha256: "055d62af11a09bc69b14e36b9d55b4aafab1fbf0aedbcd5ac91fb7de3468574c",
        size: 277880,
    },
    Jar {
        games: BAND_1_20_5_1_21_1,
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.5-1.21.1-1.0.41.jar",
        sha256: "3db5273359c1808c0250790a196ed6502de25d2479fdd5790087f6e40bc7ca29",
        size: 273117,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.1-1.0.41.jar",
        sha256: "33ac42286e45a0ac11f54953e2a85b03192c57d73e874657314793f1ee4c5d8d",
        size: 273412,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.1-1.0.41.jar",
        sha256: "f50193b90f8f6ad784863f4755c765d0465b4e39de01ea3f26cb44d78bb068e2",
        size: 467614,
    },
    Jar {
        games: &["1.21"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21-1.0.41.jar",
        sha256: "09b603b7317125b61c2d994e315ff385390376d5549cc49b3ae4b26a2fcb5977",
        size: 467614,
    },
    Jar {
        games: &["1.20.6", "1.21"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.6-1.21-1.0.41.jar",
        sha256: "a36241f039bf482785184a1a4a85dba70724cdfd8cbb4745b4eba3d1d6479d3b",
        size: 279019,
    },
    Jar {
        games: &["1.20.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.6-1.0.41.jar",
        sha256: "41f4cac7a204d339e2333c7ef795816ec42c8a9837f43e4247832f52a1f2cae1",
        size: 467630,
    },
    Jar {
        games: &["1.20.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.5-1.0.41.jar",
        sha256: "5db1091a96e40b351b8676b277b5dcdb9efdf806644c50452eab793f3b42546a",
        size: 467642,
    },
    Jar {
        games: BAND_1_20_2_1_20_4,
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.2-1.20.4-1.0.41.jar",
        sha256: "6dec5784f2767746ddf1c2e88809b0869fcbf46c1bbc2efaf313de16cb3cce40",
        size: 279723,
    },
    Jar {
        games: BAND_1_20_2_1_20_4,
        target: Target::Forge,
        file: "fenekskins-forge-1.20.2-1.20.4-1.0.41.jar",
        sha256: "b2ad5e8c4351fb89f45fdf426ff3da8cc707a708f564a1eea696806edb78fc05",
        size: 279892,
    },
    Jar {
        games: &["1.20.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.4-1.0.41.jar",
        sha256: "e6961b23700bce81dda67320080c12dc790bdcb72070ce45c2342b6238836162",
        size: 467658,
    },
    Jar {
        games: &["1.20.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.3-1.0.41.jar",
        sha256: "7f977946df5009a5407e570454deaa3a340814e4d6b2aaed6fc1454179a8750b",
        size: 467659,
    },
    Jar {
        games: &["1.20.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.2-1.0.41.jar",
        sha256: "02af3d8d49d009654688374dfac1405b59c7874bb066a14fc39c9abb192a3768",
        size: 467632,
    },
    Jar {
        games: BAND_1_15_2_1_20_1,
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15.2-1.20.1-1.0.41.jar",
        sha256: "ccbf75c8e112dc7fc08547a34ffd094c5d3598890ae5860cf19718ad93e2294a",
        size: 283259,
    },
    Jar {
        games: BAND_1_17_1_1_20_1,
        target: Target::Forge,
        file: "fenekskins-forge-1.17.1-1.20.1-1.0.41.jar",
        sha256: "1b159b3bf5f8a5a05c828630b848eba3d1d04d8c92e5b8ebfc6b6079e74de462",
        size: 276554,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Forge,
        file: "fenekskins-forge-1.16.5-1.0.41.jar",
        sha256: "841fb8d3dfe99dfe96b8f9f5d3d2cd99812f17c6337c59eaf254c7349c5860ea",
        size: 279344,
    },
    Jar {
        games: &["1.20.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.1-1.0.41.jar",
        sha256: "d76025c7cba56b847c30672b189f9a5dc9d203aa906f9877ed29af7575904bbb",
        size: 469760,
    },
    Jar {
        games: &["1.20"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20-1.0.41.jar",
        sha256: "d0ac7b476ff41d35f1b0ca26b465784ea1f96e64fc904acfa20c8afa22cea282",
        size: 469759,
    },
    Jar {
        games: &["1.19.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.4-1.0.41.jar",
        sha256: "bc68e17c975b5bb223f81267cb580e847164e7dc2ed3f9447e7306669ed91c09",
        size: 469752,
    },
    Jar {
        games: &["1.19.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.3-1.0.41.jar",
        sha256: "1ad050f0c82984b0e0fb29d7d02b8fdeae78b768fe8a62e8ac88d05659f3fdd0",
        size: 469750,
    },
    Jar {
        games: &["1.19.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.2-1.0.41.jar",
        sha256: "24379ebe6a958ca567e097d6b6723c0b4a275a51c69dd50bb95b3b85086836c7",
        size: 469733,
    },
    Jar {
        games: &["1.19.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.1-1.0.41.jar",
        sha256: "2ed3379de5aa786911fa91dbc008637907991cbb995459d84f6a35ab229fbfea",
        size: 469731,
    },
    Jar {
        games: &["1.19"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19-1.0.41.jar",
        sha256: "7180e5e8bdce5724d6b236cb22fc1418da696cc43b5ecab5e789882f01ff591f",
        size: 469097,
    },
    Jar {
        games: &["1.18.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.2-1.0.41.jar",
        sha256: "adbcf58b1aa1742872e25a92ecaab6b0f8b3bd92f03a701d30282868eac78ab9",
        size: 469091,
    },
    Jar {
        games: &["1.18.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.1-1.0.41.jar",
        sha256: "c9101ee0cbfc2b7cbc958ba98886cd62693fe6adbf6ca0e34075ab697252420a",
        size: 469098,
    },
    Jar {
        games: &["1.18"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18-1.0.41.jar",
        sha256: "6c64991eb5eaad005752b2e1f52d7f044c865c0a90b782ecfebce75912c1da3a",
        size: 469099,
    },
    Jar {
        games: &["1.17.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17.1-1.0.41.jar",
        sha256: "b7f54cfcf9fa0af1d7b75dd3d64c8c0087e7573a812d9c6a84faa933a06985a4",
        size: 469087,
    },
    Jar {
        games: &["1.17"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17-1.0.41.jar",
        sha256: "72ce43b81221868b61c25525ca77e93067faa9c0764e1484e1536acdfafcaca9",
        size: 469085,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.5-1.0.41.jar",
        sha256: "201002c5191e90b3778864e331591debb65033c8ffed775326f5cb56c55d37b4",
        size: 467631,
    },
    Jar {
        games: &["1.16.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.4-1.0.41.jar",
        sha256: "5e46fe0204a2e04b28057993f82d83115f502df7db3c60e042e292cde0200cda",
        size: 467631,
    },
    Jar {
        games: &["1.16.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.3-1.0.41.jar",
        sha256: "5e993aa9b305abf341544cdc837b3491ca5b56d2c2812d7d77d911b53060bf6e",
        size: 467630,
    },
    Jar {
        games: &["1.16.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.2-1.0.41.jar",
        sha256: "accde72669717649df8821358d42c6c75ff5ceaf7e816858d6c24d215e202f81",
        size: 467630,
    },
    Jar {
        games: &["1.16.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.1-1.0.41.jar",
        sha256: "0f5d63a87fb768f767e0754fa014ee848edbb8320e135d9204bada28eebccb3c",
        size: 467629,
    },
    Jar {
        games: &["1.16"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16-1.0.41.jar",
        sha256: "4285ecec7a07c0be3df297ae1eb99e470fdd3598d2ec80aface3a4b1d32ba5bd",
        size: 467629,
    },
    Jar {
        games: BAND_1_15_2_1_16_4,
        target: Target::Forge,
        file: "fenekskins-forge-1.15.2-1.16.4-1.0.41.jar",
        sha256: "4dcb0a389e2ec75d5c2b87f4b3a879d2699383bfc70340c5355b0b400b3549dd",
        size: 271209,
    },
    Jar {
        games: &["1.15.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.2-1.0.41.jar",
        sha256: "8f0ca08123f7e7599af2980fc6c83c72257ba8257c9f7ecf46ccd4a73944e2d8",
        size: 463035,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15-1.15.1-1.0.41.jar",
        sha256: "6d7ec717d620a5d7296f854f7446a721068eed9c052e6ad7ad16edaebbbc168c",
        size: 270667,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15-1.15.1-1.0.41.jar",
        sha256: "bddf8fc3036817c091522da98d32f39d5ff8536cca0528659616942e40f9301b",
        size: 271211,
    },
    Jar {
        games: &["1.15.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.1-1.0.41.jar",
        sha256: "fa8f522a3ad4d2e8825d93f5bca885c9116cff25659b712b4c4314ca33dba998",
        size: 463037,
    },
    Jar {
        games: &["1.15"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15-1.0.41.jar",
        sha256: "e084d8a72b3d0fc3c06b28d08c5d73b99cbabfc723fdc6eac3cf1c88e0a141d4",
        size: 463038,
    },
    Jar {
        games: BAND_1_14_1_14_4,
        target: Target::Fabric,
        file: "fenekskins-fabric-1.14-1.14.4-1.0.41.jar",
        sha256: "ba59be7a5e75d2914429b60bdfcae91f1dd5b91dc2f15283c346b17415a94e13",
        size: 270331,
    },
    Jar {
        games: BAND_1_14_2_1_14_4,
        target: Target::Forge,
        file: "fenekskins-forge-1.14.2-1.14.4-1.0.41.jar",
        sha256: "a3897cc64b38c13b1e412d1364072362d146815952e8117115d7475a88ea499f",
        size: 270960,
    },
    Jar {
        games: &["1.14.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.4-1.0.41.jar",
        sha256: "d36c5f61577b23d2b1314ac76c1671373e6a2455dea60c320320ca9c148707cd",
        size: 462553,
    },
    Jar {
        games: &["1.14.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.3-1.0.41.jar",
        sha256: "ad58bd7cb59c9c277e383af612778766bb92bb4d7959d7d4272a1e25748a5e63",
        size: 462557,
    },
    Jar {
        games: &["1.14.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.2-1.0.41.jar",
        sha256: "a92032ea27188d5e77cc8747243c2e3cbb71472b136fcd8109a1d66baa204ddc",
        size: 462562,
    },
    Jar {
        games: &["1.14.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.1-1.0.41.jar",
        sha256: "46fb952e4f3bd077060a84c66a57345c6e851db97815df7e0e53d332fbbaaca2",
        size: 462560,
    },
    Jar {
        games: &["1.14"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14-1.0.41.jar",
        sha256: "c5c26488c694a5ff9ad5e701e46324c46dea408ade21c2e52d8e7db858f5fc66",
        size: 462564,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.13.2-1.0.41.jar",
        sha256: "a6e83ca80e769927d1d849af3135bae1094d2785315465b5b4c62bfda8587386",
        size: 249284,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.13.2-1.0.41.jar",
        sha256: "d91bee741b376a94a2fd4fde72f5a2e67ca19b63f7da077cd4adb6c843481f29",
        size: 426538,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.12.2-1.0.41.jar",
        sha256: "775797f64c9cf2d9fbf8760d497c9cdc86573294a86337b8d603c76dbf9e6f41",
        size: 263128,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.12.2-1.0.41.jar",
        sha256: "df81909994ce2b55fefd19fe20448927479b2e2fdfea8bceaf940b306a75836c",
        size: 431218,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.11.2-1.0.41.jar",
        sha256: "704bda338cad3a54a4940735b7fab7c675c66a12ecf9f6a27561655afae8ff4f",
        size: 260121,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.11.2-1.0.41.jar",
        sha256: "83f14045854f888a4c250b7aa4cce795d34a57bedf2551dbce9b3f7bd41adaee",
        size: 431262,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.10.2-1.0.41.jar",
        sha256: "ece43a3ed92b28da568a9a4d0e35367a2668a1a2288afe807037379fc2bbdda2",
        size: 260122,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.10.2-1.0.41.jar",
        sha256: "0bb5ee4c2a10cc1506a88f40246fe8e1d923cba29ff9f0b850bb9fbb375f70ff",
        size: 431268,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.9.4-1.0.41.jar",
        sha256: "fc5a4f774903b06f22875f786f6a9f66b2f86ca633f492b8cd4a2d912a6e7494",
        size: 260118,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.9.4-1.0.41.jar",
        sha256: "295734ca781928da118a740f1ffdd4c16750b21e179f98cc8ed12e30e0932daf",
        size: 431270,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Forge,
        file: "fenekskins-forge-1.8.9-1.0.41.jar",
        sha256: "da7cbe66a2d84abd2aba58fd5a1717089a2d5d91f10e547aa6e9490d64a91977",
        size: 260106,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.8.9-1.0.41.jar",
        sha256: "e35e32ff8a1a1a32c654dd400a413b1a208a0dd51c135454ba767981d4660ef1",
        size: 431178,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.7.10-1.0.41.jar",
        sha256: "a00b6404ed593c172adb53dfb2c7eff5e06e745c0a9cff5b2d6cd1cd20c6f5f0",
        size: 263661,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.7.10-1.0.41.jar",
        sha256: "5f7ee09f68b743a6de34ee33bb5190aee8b271f7f571658997f3a6b3d2fb9cbf",
        size: 431385,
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
    file: "fenekskins-frames-1.0.10.jar",
    sha256: "6f8d5068f774788541f008bd8e5e18bcb308fba363dc93c59694906ae3c3ad89",
    size: 156003,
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
