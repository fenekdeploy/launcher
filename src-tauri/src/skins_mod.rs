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
pub const MOD_VERSION: &str = "1.0.67";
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
/// skins-mod-v1.0.67 (its signed stable list): SHA-256 and sizes, except the LabyMod jar, which
/// each launcher release moves to the jar the stable list carries then (the public
/// build's skins mod check compares it with the jar built from the release's tag).
/// A new mod version is a new release and a new table; an entry that is not filled
/// in is never used.
pub const JARS: &[Jar] = &[
    Jar {
        games: &["26.4.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4.1-1.0.67.jar",
        sha256: "200acf6178e672bc974190e72a6f9356f417c2e8955ba22b0f4dde295bf6182d",
        size: 299685,
    },
    Jar {
        games: &["26.4.1"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4.1-1.0.67.jar",
        sha256: "6ba1f25e3f4f1a69e95b515d141cd6f898fe2516f94d7ab9923f8a298d69502d",
        size: 307850,
    },
    Jar {
        games: &["26.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4-1.0.67.jar",
        sha256: "6ec491f2e6721f4a482824b79f84dfd362bb4d5a779c2112651048912559772f",
        size: 299683,
    },
    Jar {
        games: &["26.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.4-1.0.67.jar",
        sha256: "dc0576926b0cebef1fb0eadb9ed863e32cc2eaf43223d57f81560fe20aa33cd6",
        size: 296202,
    },
    Jar {
        games: &["26.4"],
        target: Target::Forge,
        file: "fenekskins-forge-26.4-1.0.67.jar",
        sha256: "6a8e04d3148205be9dd09450c1dce19a30c96e4e883e520626e94d8b6b0142f6",
        size: 296487,
    },
    Jar {
        games: &["26.4"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4-1.0.67.jar",
        sha256: "58991debfd555ea49863bed461e77df69fbeb18959b86bdc49e4644489db2837",
        size: 307850,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.1-26.3-1.0.67.jar",
        sha256: "4b2301ba267833681f667a96555df0d6c97efd656b04dc38dc631770293ea308",
        size: 298432,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.1-26.3-1.0.67.jar",
        sha256: "6c4e3c4b366929c457b18d0bd5d36c47cd5b2d0ec2f62a36fe3874408719d125",
        size: 294955,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Forge,
        file: "fenekskins-forge-26.1-26.3-1.0.67.jar",
        sha256: "606f8c3e38c330c45bc45fb5fdad2110d5a307e419228537bd60b9b7f5effcac",
        size: 295238,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Agent,
        file: "fenekskins-agent-26.1-26.3-1.0.67.jar",
        sha256: "1e8e12c41b26299ce6f3a0304e8a2ba1c9fe57d2176d41fc2b565e019b861bcd",
        size: 307437,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.11-1.0.67.jar",
        sha256: "5196164726314240d731349ce17ffef88aa493149df3519d6dacfa71e783bff7",
        size: 296873,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.11-1.0.67.jar",
        sha256: "da6d9ddfb0b6ece013ff36cf9347dcf433c169f0e7c49d2c14d2d2ca9349eafc",
        size: 291913,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.11-1.0.67.jar",
        sha256: "c7e40b49f2356a247756decbc1682b44e413bb3b0c31026b37c40cfb6089bb6e",
        size: 292219,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.11-1.0.67.jar",
        sha256: "ae53d858d89fe5a9b23a0976c414568955a81551040509e6f1847855232f5881",
        size: 482209,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.9-1.21.10-1.0.67.jar",
        sha256: "cf9590f2a1e3e514f55f5735cc6943040952a48ea1829d22b7f42f487773af7e",
        size: 292100,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.9-1.21.10-1.0.67.jar",
        sha256: "f062ebbf9c9210ed8dbbe4887ed2006b194d091b4a11fe6a8e6b38cc148e2f26",
        size: 287246,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.9-1.21.10-1.0.67.jar",
        sha256: "5002f21b88e832a8288a29982c2112f119da3a542fee9f9815ffc32aba4df25e",
        size: 287547,
    },
    Jar {
        games: &["1.21.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.10-1.0.67.jar",
        sha256: "06218fbe66c36f4bf4b219f1657eb6f80dfa22eafa896b5056f2a9317de77a4e",
        size: 481533,
    },
    Jar {
        games: &["1.21.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.9-1.0.67.jar",
        sha256: "1e12748b2823350562cd26434298ec0c3bb5ff8ea1de8a49353f50a4fc13b61c",
        size: 481534,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.5-1.21.8-1.0.67.jar",
        sha256: "7434167af0a1606834e48d5ed2c478cbbca7b35c6606d80be992cc18cf5ba456",
        size: 290794,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.5-1.21.8-1.0.67.jar",
        sha256: "9d9ae190e084a9dbe21492baca25a6c94fe78f6e92dff2d4154ca6007523c530",
        size: 285873,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.5-1.21.8-1.0.67.jar",
        sha256: "d6353b8f21792a5bf3cb32b006470ad1fe35a3417b869dba6cd74b81acbb8321",
        size: 286173,
    },
    Jar {
        games: &["1.21.8"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.8-1.0.67.jar",
        sha256: "3d6b2b1e0191ea7c3d35f6eb37434ddc43e578c0e58713ad123fc49a9afebf98",
        size: 480402,
    },
    Jar {
        games: &["1.21.7"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.7-1.0.67.jar",
        sha256: "ed4600ae024a89d0aab433ea83de9b9eabe7213fda2cd966a60e7991836cba62",
        size: 480405,
    },
    Jar {
        games: &["1.21.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.6-1.0.67.jar",
        sha256: "df14114972e8089e2cb0500fda68e59ae37276ae6e4638109463d786c6667e8e",
        size: 480410,
    },
    Jar {
        games: &["1.21.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.5-1.0.67.jar",
        sha256: "81f0ec7efbb3b38a2abeb25e6418ab610558d0821b22fdb20987b83c29aefad4",
        size: 480424,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.2-1.21.4-1.0.67.jar",
        sha256: "b41496621936bc95212375de94160e6460b412474fd4461d596231985b6ca3e5",
        size: 290839,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.2-1.21.4-1.0.67.jar",
        sha256: "a74197090b16b5e962d0040877deeaa60d302fd4dbb014b3d200ce829e0c2e93",
        size: 285937,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.2-1.21.4-1.0.67.jar",
        sha256: "be701e28a89037dc7e5df39ae9d43e9239e19043923ced03be6b132eb1a3c8f9",
        size: 286233,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.4-1.0.67.jar",
        sha256: "9b56efd6afc33aaf84013b7857c02d07ec7dd714bc49b307003cb3bee3f420df",
        size: 480436,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::LabyMod,
        file: "fenekskins-labymod-1.21.4-1.0.67.jar",
        sha256: "79b382fa3c17da174713a0c37cff32defcc6dd66521fe24b079c4feaf6ac389d",
        size: 476890,
    },
    Jar {
        games: &["1.21.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.3-1.0.67.jar",
        sha256: "615945fd6c441e06b0300cfc3118a1cb44d424b5fbb762ae961e410c886466b7",
        size: 480439,
    },
    Jar {
        games: &["1.21.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.2-1.0.67.jar",
        sha256: "11bd986913515abddbc0db967da9f9a4e9d087e46a11997c8ab1a607cfb73f31",
        size: 480447,
    },
    Jar {
        games: &[
            "1.20.2", "1.20.3", "1.20.4", "1.20.5", "1.20.6", "1.21", "1.21.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.20.2-1.21.1-1.0.67.jar",
        sha256: "79baa7869c6612d5c93ec5e0d48f92b820d2c8bb33821a363c50565411286755",
        size: 297734,
    },
    Jar {
        games: &["1.20.5", "1.20.6", "1.21", "1.21.1"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.5-1.21.1-1.0.67.jar",
        sha256: "1a7bcdbd643c220a9e4134e4273caa0728a3367f3c637cd3de76e8de82f689ad",
        size: 292855,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.1-1.0.67.jar",
        sha256: "c52e722209321961a6d005a400c37d4a8750a18df1e2996ef91fe9be0cca519c",
        size: 293147,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.1-1.0.67.jar",
        sha256: "0a6bc5bb55796d9278bcc5c3b7b7b0aa31734e51f7771df1e98e2ec5e6ff488b",
        size: 485821,
    },
    Jar {
        games: &["1.21"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21-1.0.67.jar",
        sha256: "e2802a2d3df42f1c23ab50ae21404f5c022b36a7280c03d0087505aa530c5ad5",
        size: 485821,
    },
    Jar {
        games: &["1.20.6", "1.21"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.6-1.21-1.0.67.jar",
        sha256: "041da043a67d6cf443120ffe301482f561d760dea704853f06169c890a133772",
        size: 299001,
    },
    Jar {
        games: &["1.20.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.6-1.0.67.jar",
        sha256: "6a1f5f381cf93647fda0c570bb32ead75ce5527458572d0191b755ab7e7c8ef6",
        size: 485834,
    },
    Jar {
        games: &["1.20.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.5-1.0.67.jar",
        sha256: "b26aabd8a9748a1c3c58128b71554434cf754d1bb91062140d730bce74b1a692",
        size: 485848,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.2-1.20.4-1.0.67.jar",
        sha256: "0d845dcca09becaddaf6b4fd4766ea183bdeea5ee72baf9412dfa9468c4bc6a2",
        size: 299694,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.2-1.20.4-1.0.67.jar",
        sha256: "1dc0fed6929dc6f4cc131b2b1a7d3be66531b0dc0ca749df89cc94fdeac54f49",
        size: 299834,
    },
    Jar {
        games: &["1.20.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.4-1.0.67.jar",
        sha256: "566b3dc59356f64d34dd899cae84e70454eda97e2979be1cfddb51b185e9c45b",
        size: 485861,
    },
    Jar {
        games: &["1.20.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.3-1.0.67.jar",
        sha256: "ae9b2890dc08cdeb2a296c7abe56026a231e5767e4ba0020afed442c7d485c03",
        size: 485861,
    },
    Jar {
        games: &["1.20.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.2-1.0.67.jar",
        sha256: "9083c319163d9b1a7ce04a7ab6674f4241afbe5d51bb46b969fc2f63c87e595e",
        size: 485837,
    },
    Jar {
        games: &[
            "1.15.2", "1.16", "1.16.1", "1.16.2", "1.16.3", "1.16.4", "1.16.5", "1.17", "1.17.1",
            "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4", "1.20",
            "1.20.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15.2-1.20.1-1.0.67.jar",
        sha256: "1f3fafde0b356583ac67474bd605ad1aaf08c96d377574bd9d57e5983ad115f4",
        size: 299961,
    },
    Jar {
        games: &[
            "1.17.1", "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4",
            "1.20", "1.20.1",
        ],
        target: Target::Forge,
        file: "fenekskins-forge-1.17.1-1.20.1-1.0.67.jar",
        sha256: "b8b8e4673556c8a028da98c6f4b8198b6f5756a7c3cd90e05c07ec5511b2100a",
        size: 294934,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Forge,
        file: "fenekskins-forge-1.16.5-1.0.67.jar",
        sha256: "939f571e6a1ed3417856eaea6c860a2a19f4a2de6e988f61dd3c267a22b92c13",
        size: 297892,
    },
    Jar {
        games: &["1.20.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.1-1.0.67.jar",
        sha256: "e318a016b1c3344f6e0ea46a886ad69d5403df99bcdb208ae8150b94860bfe4a",
        size: 486640,
    },
    Jar {
        games: &["1.20"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20-1.0.67.jar",
        sha256: "f6a6b8f91756179af4fb67a0e4f5108cdd10acbb478d54a85b4f09ffa948d9d3",
        size: 486639,
    },
    Jar {
        games: &["1.19.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.4-1.0.67.jar",
        sha256: "eb0dacc25787e3e14b617a67ebf26ed40a1811017c64f5730137ca14950a9482",
        size: 486624,
    },
    Jar {
        games: &["1.19.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.3-1.0.67.jar",
        sha256: "ae3bad051435090edb6ab268b141370dbde97a56085ab2016433b58c47ed6e5f",
        size: 486619,
    },
    Jar {
        games: &["1.19.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.2-1.0.67.jar",
        sha256: "d9ec230cded00a44bd400e6671c15462b8c61167bd0bbcab0ee09df344260e40",
        size: 486627,
    },
    Jar {
        games: &["1.19.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.1-1.0.67.jar",
        sha256: "f64f0da53b624a631354093706e29c5db024e03fb2d98eb30226299bbc7b7cf2",
        size: 486624,
    },
    Jar {
        games: &["1.19"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19-1.0.67.jar",
        sha256: "587770cb374e2eb257f472588440562b6b03bf20a8f2e09e038fbc23eed30df4",
        size: 485969,
    },
    Jar {
        games: &["1.18.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.2-1.0.67.jar",
        sha256: "29eb3901779a9c1fdc722170de5af5825130e6c97d73e15ae71d3e17f5a81376",
        size: 485953,
    },
    Jar {
        games: &["1.18.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.1-1.0.67.jar",
        sha256: "c024535cae5a1a6c7950f147e0f83826ae6b3b81cf8267342d381d61bc645164",
        size: 485959,
    },
    Jar {
        games: &["1.18"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18-1.0.67.jar",
        sha256: "14e6bebbf5ab235631003308cdd41e783a9ec0d77db5e567eaf36cef1e758db1",
        size: 485960,
    },
    Jar {
        games: &["1.17.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17.1-1.0.67.jar",
        sha256: "832269528cecbd8d24231c5a636db9bdf16163048301ab217d96fd4f798f4920",
        size: 485959,
    },
    Jar {
        games: &["1.17"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17-1.0.67.jar",
        sha256: "690d3cedccde13bfef56dc59ca28cd677fae50234e089f8659ee359447eae07b",
        size: 485962,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.5-1.0.67.jar",
        sha256: "cc57b49cde59c10700e9b7905ee9363ad2568f24ffcd07e99f5c2050d1e62217",
        size: 484327,
    },
    Jar {
        games: &["1.16.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.4-1.0.67.jar",
        sha256: "a2fd64774af02fe5515b008f7921d0abe81548a4fe6437b83a8b53e2a63adcbb",
        size: 484327,
    },
    Jar {
        games: &["1.16.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.3-1.0.67.jar",
        sha256: "0b09d7cbee9c5269c099e0a5eb01be5dec3dc53e4a130fdd530ee466483a53cc",
        size: 484326,
    },
    Jar {
        games: &["1.16.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.2-1.0.67.jar",
        sha256: "34c3f0103eaab73a9ce94a99f8a5d2c87ea16a3955ff64e3a1c9d90a9b6af050",
        size: 484326,
    },
    Jar {
        games: &["1.16.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.1-1.0.67.jar",
        sha256: "b1796467a5e54925662ad3d08bca07f346869e93db7d5f9dc73a0fe9946bf8cf",
        size: 484331,
    },
    Jar {
        games: &["1.16"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16-1.0.67.jar",
        sha256: "1da9aa248864637048d326d730954a13f4f8fa3dbdb271c6d8fb20de2b518bf2",
        size: 484331,
    },
    Jar {
        games: &["1.15.2", "1.16.1", "1.16.2", "1.16.3", "1.16.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15.2-1.16.4-1.0.67.jar",
        sha256: "c0377bd3a4a404dab2155a5c5388032c29d34709829553c0b1503f622cb08812",
        size: 289770,
    },
    Jar {
        games: &["1.15.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.2-1.0.67.jar",
        sha256: "b6c464181cf93955308aa56033ca3d2f6f911c710fa8041321860c9c8c4fcfa3",
        size: 479729,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15-1.15.1-1.0.67.jar",
        sha256: "7084d6f541d60d8d95637906063736bb91a5261845d2a4553e5dacb377578175",
        size: 287374,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15-1.15.1-1.0.67.jar",
        sha256: "b8962b071733028e43cff1217868324370425292b5586af9060d259e0e8f4f06",
        size: 289771,
    },
    Jar {
        games: &["1.15.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.1-1.0.67.jar",
        sha256: "0e909fcb6073c5cbd4134e1ce09db9f45f87964636b9d7895ecfbc4638f750de",
        size: 479739,
    },
    Jar {
        games: &["1.15"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15-1.0.67.jar",
        sha256: "c513074488463e32631252d28162939605d083f32cc2e02c3d592e74e4c5b07d",
        size: 479739,
    },
    Jar {
        games: &["1.14", "1.14.1", "1.14.2", "1.14.3", "1.14.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.14-1.14.4-1.0.67.jar",
        sha256: "f51b7717cb04bfa64550242c9d8ae01e617492e1a5ae6676182487f149149a32",
        size: 287017,
    },
    Jar {
        games: &["1.14.2", "1.14.3", "1.14.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.14.2-1.14.4-1.0.67.jar",
        sha256: "be248dde817a07af8d4432178bc53fe777929cff7320a1bbfbd3fa03a2e17383",
        size: 289506,
    },
    Jar {
        games: &["1.14.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.4-1.0.67.jar",
        sha256: "36d087df157df050362c82a23ac2daf9d9c0b7fa350b4f4518ec34fd29d7a0ef",
        size: 479226,
    },
    Jar {
        games: &["1.14.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.3-1.0.67.jar",
        sha256: "582f55136efd870a8871e5c1cc7b120951cc2a8a2072811ff5fe5ccff47b937b",
        size: 479232,
    },
    Jar {
        games: &["1.14.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.2-1.0.67.jar",
        sha256: "9be2b8e893f940897c4c22d9d0df9ed239d85d24a8a92984457df426f4dd4ded",
        size: 479237,
    },
    Jar {
        games: &["1.14.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.1-1.0.67.jar",
        sha256: "70fa6312f09e587158cd5431fd31a0909ed26ece08067c6181ce7940e68a1587",
        size: 479235,
    },
    Jar {
        games: &["1.14"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14-1.0.67.jar",
        sha256: "755fea86ad7f86f917c3639521f67595442520da2a38cb3bd3eeda07bd8de171",
        size: 479241,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.13.2-1.0.67.jar",
        sha256: "f77fe43e1439f01ef242c02705c6c38f359b51a26689bdd5e3d24627710e3f5c",
        size: 267006,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.13.2-1.0.67.jar",
        sha256: "94b3b9c9363dbd1ecf97aea471d9f7b27e184a79877e19f4f53533acc24a2312",
        size: 443458,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.12.2-1.0.67.jar",
        sha256: "1a1a54433682635f5e83b60721381c08548a8cad176a13c300945b50a3b3de53",
        size: 281924,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.12.2-1.0.67.jar",
        sha256: "2540019bd0ada6689351adcd2f65b3f20c8e1bbaa5f02d3a40926d754e9eac5d",
        size: 448128,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.11.2-1.0.67.jar",
        sha256: "e9871184e39e7538bc915bae2b2b9c6cd68c73ba6781b332dd473c5d200aaaa0",
        size: 278836,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.11.2-1.0.67.jar",
        sha256: "7e6f3ce1f92de8a490b63d668aa5db01284057045b38c64891c078f6868802e7",
        size: 448174,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.10.2-1.0.67.jar",
        sha256: "29e158507c09462654863ec97e340a5b0b312cfda8773e9eb8732e273239a376",
        size: 278837,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.10.2-1.0.67.jar",
        sha256: "15300f45d544ca2f9379abc6c3883cfc5198f9d46d317980423664001937a325",
        size: 448182,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.9.4-1.0.67.jar",
        sha256: "f4e377a20a14355fa2f205683afa85d4dbc8ceb7bf44f54ca8bce104e96f6658",
        size: 278834,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.9.4-1.0.67.jar",
        sha256: "d42b55fc0163ba3900e380cfac5a80e91985ba2404253a5b17aa5b065ed0dbba",
        size: 448180,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Forge,
        file: "fenekskins-forge-1.8.9-1.0.67.jar",
        sha256: "c4c2d628ab2d80f1861db5749d6affb1b2bf8ec781215e8a15666aee1d8696f3",
        size: 278820,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.8.9-1.0.67.jar",
        sha256: "dbe1a8dba8589c556d8559907d16b10e3048a987050f8863cc8b9c78efbd3c66",
        size: 448096,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.7.10-1.0.67.jar",
        sha256: "8360426aecc2c6cc3dc10a6e1c6d012169a84ff483514f5a183ddc2dffcb56db",
        size: 282519,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.7.10-1.0.67.jar",
        sha256: "fe3e282990f5312d0485916f33c4c8f02ba5bf6e1f6eaa54b06182c7b765ef5d",
        size: 448281,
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
