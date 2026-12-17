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
pub const MOD_VERSION: &str = "1.0.56";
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
    build(Target::Fabric, "26.4.1-rc-3", &["26.4.1-rc-3"]),
    build(Target::Agent, "26.4.1-rc-3", &["26.4.1-rc-3"]),
    // Releases the slot held, kept once it moved on (mod/mc-kept).
    build(Target::Fabric, "26.4", &["26.4"]),
    build(Target::NeoForge, "26.4", &["26.4"]),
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
/// skins-mod-v1.0.56 (its signed stable list): SHA-256 and sizes, except the LabyMod jar, which
/// each launcher release moves to the jar the stable list carries then (the public
/// build's skins mod check compares it with the jar built from the release's tag).
/// A new mod version is a new release and a new table; an entry that is not filled
/// in is never used.
pub const JARS: &[Jar] = &[
    Jar {
        games: &["26.4.1-rc-3"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4.1-rc-3-1.0.56.jar",
        sha256: "0e6b82cba5d855a116406d895fb60e5dbadd883d991be85074717aa62b812026",
        size: 292740,
    },
    Jar {
        games: &["26.4.1-rc-3"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4.1-rc-3-1.0.56.jar",
        sha256: "7a85b3c3effa825e74af71383d3a12f4d43f7e86c281b9df3c9ec9ac6e566ed6",
        size: 300271,
    },
    Jar {
        games: &["26.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.4-1.0.56.jar",
        sha256: "a029b652c9404815c2690cbc97b6b98e45688cdbbcb118a3ab1fa621e8c4054c",
        size: 292734,
    },
    Jar {
        games: &["26.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.4-1.0.56.jar",
        sha256: "fac1ab31843b8fa83208a31cbc998106c1dc5a510bf892f05d36e09e5c4f220b",
        size: 288672,
    },
    Jar {
        games: &["26.4"],
        target: Target::Agent,
        file: "fenekskins-agent-26.4-1.0.56.jar",
        sha256: "e8bb594631bcd6fd95b1236b2257b679b45aefe175e3c6d5071fea149c0b4983",
        size: 300266,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Fabric,
        file: "fenekskins-fabric-26.1-26.3-1.0.56.jar",
        sha256: "7ea5c680993e9ec8a9f2d35462ae4361b6cff6649c07a0f91b2416b34a576bd9",
        size: 291444,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-26.1-26.3-1.0.56.jar",
        sha256: "9bb061151c0040f1d3a546172afc038079bef6509bbc552bc274aeb84a182427",
        size: 287387,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Forge,
        file: "fenekskins-forge-26.1-26.3-1.0.56.jar",
        sha256: "854c67c512996b01dd65189cb1e8a44848ca1def1f1df02f5d06ba5b7075f71d",
        size: 287685,
    },
    Jar {
        games: &["26.1", "26.1.1", "26.1.2", "26.2", "26.3"],
        target: Target::Agent,
        file: "fenekskins-agent-26.1-26.3-1.0.56.jar",
        sha256: "921129dc53bd5825dc96dcffce41ac9437d65e9bba210ac421daf848cb8a924d",
        size: 299813,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.11-1.0.56.jar",
        sha256: "a34cf6356d920404a9aa2bf5d018fc5a5668d0f42c0681d27fee59b219bd4003",
        size: 289826,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.11-1.0.56.jar",
        sha256: "ac2aaff414ecdc79ed186e7527c08e524c417d9e317ffd2dd4a8afa3fcf8dbaa",
        size: 284990,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.11-1.0.56.jar",
        sha256: "9b6c359debdc442ea579135aea4c83e1bb85c43568a3c03651fa383d206ec77b",
        size: 285297,
    },
    Jar {
        games: &["1.21.11"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.11-1.0.56.jar",
        sha256: "42e09d9653d19bcc0ab5c14a01e6a881591dfecc5a0be9abdd87cb65743861ec",
        size: 475900,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.9-1.21.10-1.0.56.jar",
        sha256: "ec0b72c199243254b124d6780e67857f5f268e17a0203010b8cfa79e273712ca",
        size: 285797,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.9-1.21.10-1.0.56.jar",
        sha256: "d77dc5bcbd936f36a0e62454d947d839d313653360c7cc21ea6ae46d952f0a2e",
        size: 281042,
    },
    Jar {
        games: &["1.21.9", "1.21.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.9-1.21.10-1.0.56.jar",
        sha256: "eb9224a0fdbd5dcb8573a4d88d29d91cfb495c3f2912e97bc3f9959eb8e3c6bd",
        size: 281341,
    },
    Jar {
        games: &["1.21.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.10-1.0.56.jar",
        sha256: "26c23a3434a8b19160ba6863aeae5431a2428e92c096f680a4e6597ca3ce6651",
        size: 475218,
    },
    Jar {
        games: &["1.21.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.9-1.0.56.jar",
        sha256: "4992e1296849c794f7433498971f408834ba23a45ec80af5c88fe32ef2b571ef",
        size: 475218,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.5-1.21.8-1.0.56.jar",
        sha256: "3b09519e0d24f0aa76e3431d301a774fcfd6cd612a33c1042675f40dee5eafce",
        size: 284539,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.5-1.21.8-1.0.56.jar",
        sha256: "a3860b505a5a963080d78e64981ef78bcaaa25dfcf05141d29541d04ea37e25b",
        size: 279717,
    },
    Jar {
        games: &["1.21.5", "1.21.6", "1.21.7", "1.21.8"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.5-1.21.8-1.0.56.jar",
        sha256: "a19e822929aed4e8b7415ea2095db233c5eb5c4cc2da87d1f0343ac3ca097217",
        size: 280017,
    },
    Jar {
        games: &["1.21.8"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.8-1.0.56.jar",
        sha256: "1c90e2af0f0ffc142397c42de67a1cb7d3608ccafd9eeb87a84a1b1ce3eadeee",
        size: 474159,
    },
    Jar {
        games: &["1.21.7"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.7-1.0.56.jar",
        sha256: "925c27c8bb5c52023702d3aba5f42e4107ad1321f02ba630a93905f7bf4b5f3c",
        size: 474157,
    },
    Jar {
        games: &["1.21.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.6-1.0.56.jar",
        sha256: "b251855674cfb58cd4fd2a2c5a421fbc9e12b5316a9d701402543e305b19bdb3",
        size: 474163,
    },
    Jar {
        games: &["1.21.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.5-1.0.56.jar",
        sha256: "6860e6cdd9509deb8649d74ced58526f839b76dee5c62d01a59e9a5c42951207",
        size: 474178,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.21.2-1.21.4-1.0.56.jar",
        sha256: "91789bb7ff5090dcf665b9a2c4fda7becc858ba0bc328b9fd918d75c8741310c",
        size: 284587,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.21.2-1.21.4-1.0.56.jar",
        sha256: "840efc8398d4db2623590cd0c9631aca42a737763668091f82b7bdf7c61bf1ac",
        size: 279769,
    },
    Jar {
        games: &["1.21.2", "1.21.3", "1.21.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.2-1.21.4-1.0.56.jar",
        sha256: "315a864170b01d6776e1f66ae4f36798292e6f3cba98cad59172599250dfdf0e",
        size: 280065,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.4-1.0.56.jar",
        sha256: "315818692cab9181a928b61f376c946fd5c775c9e6b1c45cf8e472a78cd71338",
        size: 474179,
    },
    Jar {
        games: &["1.21.4"],
        target: Target::LabyMod,
        file: "fenekskins-labymod-1.21.4-1.0.56.jar",
        sha256: "064db15c305968fac4acd418759e3b6885aa0496013bad3d0e481adcafa96335",
        size: 470690,
    },
    Jar {
        games: &["1.21.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.3-1.0.56.jar",
        sha256: "13672f6f293d344d0b683792e1e148774600e97230b88b1f36a9e04bc4c93499",
        size: 474184,
    },
    Jar {
        games: &["1.21.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.2-1.0.56.jar",
        sha256: "574aeeed8e9ff2c344f35002b1413582409dea3856fa97e65cc7d0142e395e4a",
        size: 474193,
    },
    Jar {
        games: &[
            "1.20.2", "1.20.3", "1.20.4", "1.20.5", "1.20.6", "1.21", "1.21.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.20.2-1.21.1-1.0.56.jar",
        sha256: "1d954ad46bbe627711975e71215fe1d54ed09676674ec8f9f95107651891dbcb",
        size: 288061,
    },
    Jar {
        games: &["1.20.5", "1.20.6", "1.21", "1.21.1"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.5-1.21.1-1.0.56.jar",
        sha256: "32447149f3ea56ba5fd7c88b6006cbed3cb6ea849cc0419faf6d7844b0d4282e",
        size: 283233,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.21.1-1.0.56.jar",
        sha256: "22393b0e21a0cc19b086c009c3c8cda481d38bb956b7b8c22f152751174e7a00",
        size: 283527,
    },
    Jar {
        games: &["1.21.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21.1-1.0.56.jar",
        sha256: "3d7a1dfb9fe10dfd0591958fb624e83dc00084c57d98cae516a06a3a93daeafa",
        size: 477804,
    },
    Jar {
        games: &["1.21"],
        target: Target::Agent,
        file: "fenekskins-agent-1.21-1.0.56.jar",
        sha256: "ccdb2bf010efcb74e9c97294005f50cae3e265cd2cc3b580438331d5fb64aae5",
        size: 477803,
    },
    Jar {
        games: &["1.20.6", "1.21"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.6-1.21-1.0.56.jar",
        sha256: "738385091c6f8a7379f318858b7b5900553b6b4acc660cae4e2dcd8956205db5",
        size: 289191,
    },
    Jar {
        games: &["1.20.6"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.6-1.0.56.jar",
        sha256: "a4ecc9ed124d2e0d3244e78722b72be005d8355b3240301ade8b38236b93187e",
        size: 477819,
    },
    Jar {
        games: &["1.20.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.5-1.0.56.jar",
        sha256: "9e2d650c8459d16172bf2d2b6e79c03e26cd63e2feb25205b69c31f3c3ffce9c",
        size: 477831,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::NeoForge,
        file: "fenekskins-neoforge-1.20.2-1.20.4-1.0.56.jar",
        sha256: "00a0f63fe6e619ce767a32d9c4d40be77886820a5479b40769c2e657b995030b",
        size: 289901,
    },
    Jar {
        games: &["1.20.2", "1.20.3", "1.20.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.20.2-1.20.4-1.0.56.jar",
        sha256: "2ddb6425a26cc7d5d6519e9533e2134c78669945f2d8be20f0c300de1f467cbf",
        size: 290078,
    },
    Jar {
        games: &["1.20.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.4-1.0.56.jar",
        sha256: "a80f14622fca2ce0a61876944cc9a2cc7a1202cafa1fa4fd9b633199e6b15f6b",
        size: 477852,
    },
    Jar {
        games: &["1.20.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.3-1.0.56.jar",
        sha256: "addd4baff6c588f4fe10d6b90e1c0a606b5cd89d7dcad320e4c23ba9124c3c5d",
        size: 477852,
    },
    Jar {
        games: &["1.20.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.2-1.0.56.jar",
        sha256: "1b61b3c3f302534e6d4d354a4ca0d0abf21198aa7df808ddf011d64f3b326958",
        size: 477826,
    },
    Jar {
        games: &[
            "1.15.2", "1.16", "1.16.1", "1.16.2", "1.16.3", "1.16.4", "1.16.5", "1.17", "1.17.1",
            "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4", "1.20",
            "1.20.1",
        ],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15.2-1.20.1-1.0.56.jar",
        sha256: "0a3988c2ac6a385a21f565d30110d13f2ac9b9854d654babf0ecaeb448650a86",
        size: 293723,
    },
    Jar {
        games: &[
            "1.17.1", "1.18", "1.18.1", "1.18.2", "1.19", "1.19.1", "1.19.2", "1.19.3", "1.19.4",
            "1.20", "1.20.1",
        ],
        target: Target::Forge,
        file: "fenekskins-forge-1.17.1-1.20.1-1.0.56.jar",
        sha256: "4867c47905c91ccbb264df078865307c5948194775efc0dbef4782bed4b137dd",
        size: 288789,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Forge,
        file: "fenekskins-forge-1.16.5-1.0.56.jar",
        sha256: "09df760ea9c44d58cd1ea2cff9fbbdebc06c7b555daa4fe01f72b809b7b6a714",
        size: 291655,
    },
    Jar {
        games: &["1.20.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20.1-1.0.56.jar",
        sha256: "cb3e15d587e8ed7b3722a6d981f4c84fda4c7ff2f21abfae213275ddca291ee3",
        size: 480332,
    },
    Jar {
        games: &["1.20"],
        target: Target::Agent,
        file: "fenekskins-agent-1.20-1.0.56.jar",
        sha256: "3481409b0aea5cfb1531dfe082f162d9f77254720fc91cfe783970b53218c2ba",
        size: 480331,
    },
    Jar {
        games: &["1.19.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.4-1.0.56.jar",
        sha256: "d8d9dc1335425676b26952a822ebfd61e6957fe18713d1f78d98189844095362",
        size: 480318,
    },
    Jar {
        games: &["1.19.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.3-1.0.56.jar",
        sha256: "dd76b1e20680c913354c07d261d0a468a8f56e3ae6c2492ddbb62e80617eaea3",
        size: 480310,
    },
    Jar {
        games: &["1.19.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.2-1.0.56.jar",
        sha256: "cc074d83d99c962d44b246251a41a51704509816ebf147e5baed46b7b90615ce",
        size: 480308,
    },
    Jar {
        games: &["1.19.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19.1-1.0.56.jar",
        sha256: "637845e6282b2b4f63f92973afd9d4b4f529333a609dbf325d606d73d5a3fe3c",
        size: 480306,
    },
    Jar {
        games: &["1.19"],
        target: Target::Agent,
        file: "fenekskins-agent-1.19-1.0.56.jar",
        sha256: "7aef1dba26e01fdb89022f04804a64fd8f7047d508e7291edfd8c5789b4473f1",
        size: 479660,
    },
    Jar {
        games: &["1.18.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.2-1.0.56.jar",
        sha256: "29f9dd471cf1364f4432fe73437c50b1ebf2fa4e68fc07bd22f62441eb5cdf06",
        size: 479651,
    },
    Jar {
        games: &["1.18.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18.1-1.0.56.jar",
        sha256: "5ab602748d8c9f2a619f7d2e83bc82ffc4969a11270668704d705c45dd113264",
        size: 479659,
    },
    Jar {
        games: &["1.18"],
        target: Target::Agent,
        file: "fenekskins-agent-1.18-1.0.56.jar",
        sha256: "18ad1907f218147a1bda2aa068a92f1025b6f09af909b10a7341f09ca40b7c84",
        size: 479659,
    },
    Jar {
        games: &["1.17.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17.1-1.0.56.jar",
        sha256: "57e549f1f5ddbcbd2d30fe6c6c17e51ad2a454a509f0b1f18959a076804a206e",
        size: 479641,
    },
    Jar {
        games: &["1.17"],
        target: Target::Agent,
        file: "fenekskins-agent-1.17-1.0.56.jar",
        sha256: "30e973dd7a7e236f9b57b9ee6e53349c3650a9fb2332542074bb50b6876f0d2c",
        size: 479641,
    },
    Jar {
        games: &["1.16.5"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.5-1.0.56.jar",
        sha256: "78de84012655d2c93915c2b76bc947f28f331c11eccac8c69c977f11d54ecf63",
        size: 478089,
    },
    Jar {
        games: &["1.16.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.4-1.0.56.jar",
        sha256: "391e7e0f058edfbdf206a80cb1bdc4529f4768034088d52f8f9a7c419983260a",
        size: 478089,
    },
    Jar {
        games: &["1.16.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.3-1.0.56.jar",
        sha256: "1c966a5a704901c4c8be31e3b1849ff14495bdf1ffca87addce7a602b9b86d86",
        size: 478085,
    },
    Jar {
        games: &["1.16.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.2-1.0.56.jar",
        sha256: "3e46778dbb74d2725c116a2de57ae0a5f7cd96195edd1a8c32c906faa655f130",
        size: 478085,
    },
    Jar {
        games: &["1.16.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16.1-1.0.56.jar",
        sha256: "39778220be165057da1b6ff7210fb9dd21600c731a5a0ffb865dd3b6daa6e77f",
        size: 478089,
    },
    Jar {
        games: &["1.16"],
        target: Target::Agent,
        file: "fenekskins-agent-1.16-1.0.56.jar",
        sha256: "ce55998ced04c575916517c4b52ebb66427a7e64e471d7cf4f9ac908eb5f7b9d",
        size: 478089,
    },
    Jar {
        games: &["1.15.2", "1.16.1", "1.16.2", "1.16.3", "1.16.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15.2-1.16.4-1.0.56.jar",
        sha256: "46054758784a595bd7e8890b27ced8235d12af8964055d7ab4da8406258c082a",
        size: 283529,
    },
    Jar {
        games: &["1.15.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.2-1.0.56.jar",
        sha256: "3bba8f9b16f2b7bf18666c1c4db3cefbdfc406ce6d5016098fe9773b7c43c4d8",
        size: 473487,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.15-1.15.1-1.0.56.jar",
        sha256: "87bfba1157cf5029a618c2b0c55b33768ec6eec162b216722509bfe3cade9630",
        size: 281136,
    },
    Jar {
        games: &["1.15", "1.15.1"],
        target: Target::Forge,
        file: "fenekskins-forge-1.15-1.15.1-1.0.56.jar",
        sha256: "d941155bfb6b90e81d6b668610e2c9261cd2ab3b3b3b72bf9c910e6f751d630e",
        size: 283532,
    },
    Jar {
        games: &["1.15.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15.1-1.0.56.jar",
        sha256: "3b30fc982a28ccd66edd0461a6ad04f21c4e04fe052092fd17b9cc7031970aed",
        size: 473496,
    },
    Jar {
        games: &["1.15"],
        target: Target::Agent,
        file: "fenekskins-agent-1.15-1.0.56.jar",
        sha256: "d3239b939e9919b5d5d072727c20ec6bb09cde2f3bb7f596c333e7551c73e5fa",
        size: 473496,
    },
    Jar {
        games: &["1.14", "1.14.1", "1.14.2", "1.14.3", "1.14.4"],
        target: Target::Fabric,
        file: "fenekskins-fabric-1.14-1.14.4-1.0.56.jar",
        sha256: "967b93998692e37bd136440aabd09dcca367bbe08039a8f1967014e9d8ac0965",
        size: 280799,
    },
    Jar {
        games: &["1.14.2", "1.14.3", "1.14.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.14.2-1.14.4-1.0.56.jar",
        sha256: "cd7d84d7c4ebb62116ddf03190a8905bf4249ac9bdfe24dad40f4a1970cd0a2a",
        size: 283283,
    },
    Jar {
        games: &["1.14.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.4-1.0.56.jar",
        sha256: "1d592bf856037de0ee43aba64f95614aea8a11bd983101049a3060696089c670",
        size: 473010,
    },
    Jar {
        games: &["1.14.3"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.3-1.0.56.jar",
        sha256: "3de7d086d4ccfc9a9e500bcf2d976429fc9fb745d3cc206ffcae2a602a907594",
        size: 473011,
    },
    Jar {
        games: &["1.14.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.2-1.0.56.jar",
        sha256: "12a9ce8aac1663541622d0be248bbdce6697c02a3c471dcd74004f86f554d364",
        size: 473019,
    },
    Jar {
        games: &["1.14.1"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14.1-1.0.56.jar",
        sha256: "cf7d31263e918ceddcc210caf496678474199afa3a68d37b8ad5120a20d13f20",
        size: 473017,
    },
    Jar {
        games: &["1.14"],
        target: Target::Agent,
        file: "fenekskins-agent-1.14-1.0.56.jar",
        sha256: "eb87d9b6798a6080f08cf6d459f69f6cf6be0ebe128e5221916d2043245d59f0",
        size: 473022,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.13.2-1.0.56.jar",
        sha256: "c5823b73ed052f0e87bf0593ef1c776a621ad8df75ff20c48c5be8ffacc2addc",
        size: 259296,
    },
    Jar {
        games: &["1.13.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.13.2-1.0.56.jar",
        sha256: "f473462aaa0c2f49da9fbb43bddd2d6e415454124bcbf2b44a55524992e8f454",
        size: 436551,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.12.2-1.0.56.jar",
        sha256: "7b8ef2438ddbfef2de474ca600990ca8a162835ddd5b30be9a4b13e3bf43667c",
        size: 273152,
    },
    Jar {
        games: &["1.12.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.12.2-1.0.56.jar",
        sha256: "f90b50916f4dc401c718e1d6b0840dfcb460a7cfff3748e427f42dc53d0a8d2c",
        size: 441221,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.11.2-1.0.56.jar",
        sha256: "3b98d7424db087189650f2e9976b2e869cfba79ae1b737e1fb5f71118997463e",
        size: 270131,
    },
    Jar {
        games: &["1.11.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.11.2-1.0.56.jar",
        sha256: "1d12172ebad0b820a96ce7fd4f5fea7b50e5000d6c700a90c434bcc1a5bded9f",
        size: 441268,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Forge,
        file: "fenekskins-forge-1.10.2-1.0.56.jar",
        sha256: "71cfb55f8ffab077c225abf4af014caeb1784075c4f62d17864348761c4217fe",
        size: 270133,
    },
    Jar {
        games: &["1.10.2"],
        target: Target::Agent,
        file: "fenekskins-agent-1.10.2-1.0.56.jar",
        sha256: "512da60e48c36982a28f3d7ad6e4c88cbf328de4a5d0949f101e49dc0bddf49c",
        size: 441274,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Forge,
        file: "fenekskins-forge-1.9.4-1.0.56.jar",
        sha256: "2003f4cc3caa84a09a736ae10f493a0a448f95b8f59a7d85563474a03a23b2ee",
        size: 270129,
    },
    Jar {
        games: &["1.9.4"],
        target: Target::Agent,
        file: "fenekskins-agent-1.9.4-1.0.56.jar",
        sha256: "8d5c26f7510383acaf7ec7772e56fbd80a5588818806505e078691500752e225",
        size: 441276,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Forge,
        file: "fenekskins-forge-1.8.9-1.0.56.jar",
        sha256: "861fd1f8aa5dae3754c070d1f30fd926a8450e4630c5768120f2e7d082787e4b",
        size: 270116,
    },
    Jar {
        games: &["1.8.9"],
        target: Target::Agent,
        file: "fenekskins-agent-1.8.9-1.0.56.jar",
        sha256: "7527312933dd33c4031a2ff701d0b58734289f063b71461e04a76d302102d0c0",
        size: 441182,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Forge,
        file: "fenekskins-forge-1.7.10-1.0.56.jar",
        sha256: "dafa502479988c9e3cb2692c76dfa5112719c9d1341b71914e59e62a983b2a9d",
        size: 273770,
    },
    Jar {
        games: &["1.7.10"],
        target: Target::Agent,
        file: "fenekskins-agent-1.7.10-1.0.56.jar",
        sha256: "80c6134dc2fdd83c3d60d5403bbe6ab62f216beca0f6fa45202e581ba77832bb",
        size: 441390,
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
