//! Links from the website into the launcher: `fenek://<kind>/<slug>` opens a
//! project's page in Mods, the same project the site shows at `/<kind>/<slug>/` (under
//! `/<tag>/` in other languages); `fenek://server/<number>` opens a server in
//! Servers, the one a friend shared (its catalog number, or an ad's after `a`, as the
//! site's `/server/<number>/`);
//! `fenek://share/<code>` opens a pack a friend shared by its code;
//! `fenek://open/<screen>` opens one of a few screens a help guide shows, by
//! a name from a fixed list; `fenek://play/<number>[/<build>][?from=<word>]` opens a
//! catalog server to play with one of its builds, and `--play <number>
//! [--build <build>]` on the command line does the same from a shortcut;
//! `fenek://instance/<id>[?k=<key>]` opens one of the player's installations, and with
//! its key from the installation's own shortcut starts its game (`instance_link`),
//! as `--instance <id>` does from a Linux shortcut or a Steam tile;
//! `fenek://version/<id>` opens the new-installation form with that game version chosen,
//! as the site's "Almost there!" after a version's download asks (its id as in Mojang's
//! list; the form picks it only when the version list has it);
//! `fenek://invite/<code>` opens who invites the player by their own link, with
//! "Add as a friend" to press;
//! `fenek://film/<slug>` opens the window that makes a Studio mod's filming world.
//!
//! Any web page, chat or letter can hold such a link, so a link is input from a
//! stranger: it only opens a screen. Installing, starting the game or changing anything
//! stays a button inside the launcher. A link holds a kind from a fixed list and a
//! catalog slug or a game version's id, nothing else (no addresses, paths or arguments);
//! the page it opens is read from our catalog or the version list, never from the link. Links carry no secrets, since on
//! Windows and Linux another program can take the scheme over; the one key, an
//! installation's in its own shortcut, starts only that installation's game, which any
//! program on the computer could start anyway.
//!
//! The link reaches the launcher as a command-line argument (Windows, Linux: a second
//! start hands its arguments to the running launcher through single-instance) or as an
//! Apple event (macOS, `RunEvent::Opened`). Either way it is kept here until the
//! interface takes it (`site_link_take`), so a link that starts the launcher waits for
//! the window, and a newer link replaces an older one that was not taken yet.

use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, Runtime};

/// The scheme the installers register: `fenek://`.
pub const SCHEME: &str = "fenek";
/// Tells the interface that a link waits (no payload: it takes the link by command).
pub const READY_EVENT: &str = "site-link://ready";
/// Longer links are refused unread.
const MAX_LINK: usize = 200;
/// Links taken in a minute at most; more are dropped (a page that fires links in a
/// loop cannot keep pulling the window forward).
const MAX_PER_MINUTE: usize = 10;
const MINUTE: Duration = Duration::from_secs(60);

/// What a link opens: a catalog project of one kind, by its slug, or a server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SiteLink {
    /// The Mods section (`ModsKind`): `mod`, `modpack`, `resourcepack`, `shader`,
    /// `datapack` or `world`; or `server`, with the server's number as the slug; or
    /// `share`, with a pack's code (`K7QM3XRP`) as the slug; or `open`, with a screen
    /// from `SCREENS` as the slug.
    pub kind: &'static str,
    pub slug: String,
    /// `play`: the build named, 1 to 4; none for the server's main one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub build: Option<u8>,
    /// `play`: where the link was put, a word of `froms` in
    /// shared/server-builds.json, or `shortcut` for the command line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<&'static str>,
    /// `instance`: start the installation's game, not only open it. Set by the core
    /// once the key matched, or for a start from the command line.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub start: bool,
    /// `instance`: turn "Smooth play" on before its game starts. Only the uninstaller's
    /// help asks for it (`uninstall_help`), never a link.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub smooth: bool,
    /// `help`: the crash whose window opens, with the fix to press.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub crash: Option<crate::uninstall_help::Asked>,
    /// `help`: the way to the place the topic is about.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub way: Option<crate::help_guide::Way>,
    /// `help`: the ID of the mod the topic is about; never sent on.
    #[serde(skip)]
    pub about: Option<String>,
    /// `instance`: the key the link carried, until `arrive` compares it; never sent on.
    #[serde(skip)]
    key: Option<String>,
}

impl SiteLink {
    /// A friend's invite to the launcher.
    pub fn is_invite(&self) -> bool {
        self.kind == INVITE
    }

    pub(crate) fn new(kind: &'static str, slug: String) -> Self {
        Self {
            kind,
            slug,
            build: None,
            from: None,
            start: false,
            smooth: false,
            crash: None,
            way: None,
            about: None,
            key: None,
        }
    }
}

/// The kind of a server's link; never one the friends service sends (`of_section`).
const SERVER: &str = "server";
/// The kind of a shared pack's link, `fenek://share/<code>`: the code a friend
/// gave (`mods::share`); it opens the pack to look at, never installs it.
const SHARE: &str = "share";
/// The kind of a help guide's link, `fenek://open/<screen>`.
const OPEN: &str = "open";
/// The kind of a server's link to play with its build.
const PLAY: &str = "play";
/// The kind of an installation's link.
pub const INSTANCE: &str = "instance";
/// The kind of a start by the uninstaller's help (`uninstall_help`): a topic of its
/// list, only from the command line.
pub const HELP: &str = "help";
/// The kind of a game version's link: the new-installation form with it chosen.
const VERSION: &str = "version";
/// The kind of a player's invite link: the code of `fenek.to/i/<code>`. It opens
/// a question, never adds anyone.
const INVITE: &str = "invite";
/// The kind of a Studio mod's filming world link: the window that makes one, with
/// its button to press.
const FILM: &str = "film";
/// Where a link to play says it was put (shared/server-builds.json `froms`).
const FROMS: &[&str] = &["site", "discord", "youtube", "telegram", "vk", "qr"];
/// A play started from the command line: a shortcut or the owner's own button.
const SHORTCUT: &str = "shortcut";
/// The screens a help guide opens (`shared/help-guide.json` `launcher`,
/// `src/lib/siteLinks.ts` OPEN_SCREENS). Opening one changes nothing.
const SCREENS: &[&str] = &[
    "installations",
    "new-installation",
    "installation-settings",
    "mods",
    "accounts",
    "worlds",
    "skins",
    "servers",
    "friends",
    "settings",
    "settings-feed",
    "settings-privacy",
    "settings-voice",
    "themes",
    "earn",
    "backups",
    // The big screen; the launcher's own Steam tile opens it too.
    BIG_SCREEN,
];

/// A shared server's number (`src/lib/serverShare.ts` `SHARED_SERVER`): the catalog's,
/// or an ad's after `a`.
fn server_number(text: &str) -> bool {
    let digits = text.strip_prefix('a').unwrap_or(text);
    !digits.is_empty()
        && digits.len() <= 12
        && !digits.starts_with('0')
        && digits.bytes().all(|b| b.is_ascii_digit())
}

/// A catalog server's number: digits, no ad's.
fn catalog_number(text: &str) -> bool {
    !text.starts_with('a') && server_number(text)
}

/// A build's number, 1 to 4.
fn build_number(text: &str) -> Option<u8> {
    match text {
        "1" => Some(1),
        "2" => Some(2),
        "3" => Some(3),
        "4" => Some(4),
        _ => None,
    }
}

/// `<number>[/<build>]` and `from=<word>` of a link to play. A word not on the list
/// is left out; any other query refuses the link.
fn play(name: &str, query: Option<&str>) -> Option<SiteLink> {
    let (number, build) = match name.split_once('/') {
        Some((number, build)) => (number, Some(build_number(build)?)),
        None => (name, None),
    };
    if !catalog_number(number) {
        return None;
    }
    let from = match query {
        None => None,
        Some(query) => {
            let word = query.strip_prefix("from=")?;
            if word.is_empty() || !word.bytes().all(|b| b.is_ascii_lowercase()) {
                return None;
            }
            FROMS
                .iter()
                .chain(std::iter::once(&SHORTCUT))
                .find(|from| **from == word)
                .copied()
        }
    };
    Some(SiteLink {
        build,
        from,
        ..SiteLink::new(PLAY, number.to_owned())
    })
}

/// `<id>` and `k=<key>` of an installation's link. A malformed key or any other query
/// refuses the link.
fn instance(name: &str, query: Option<&str>) -> Option<SiteLink> {
    let id: crate::storage::paths::InstanceId = name.parse().ok()?;
    let key = match query {
        None => None,
        Some(query) => {
            let key = query.strip_prefix("k=")?;
            if !crate::instance_link::key_shape(key) {
                return None;
            }
            Some(key.to_owned())
        }
    };
    Some(SiteLink {
        from: Some(SHORTCUT),
        key,
        ..SiteLink::new(INSTANCE, id.to_string())
    })
}

/// `--instance <id> [--from shortcut|steam]` among a start's arguments, as an
/// installation's link that starts its game. A start from a link never takes them.
pub fn instance_in_args(args: &[String]) -> Option<SiteLink> {
    let start = crate::instance_link::in_args(args)?;
    Some(SiteLink {
        from: Some(start.from.word()),
        start: true,
        ..SiteLink::new(INSTANCE, start.id.to_string())
    })
}

/// `--help-with <topic> [<mod>]`, as the uninstaller starts the launcher: what the player's answer
/// there needs. A start from a link never takes it.
pub fn help_in_args(args: &[String]) -> Option<SiteLink> {
    if from_link(args) {
        return None;
    }
    crate::uninstall_help::topic_in_args(args).map(|(topic, about)| SiteLink {
        about,
        ..SiteLink::new(HELP, topic.to_owned())
    })
}

/// `--from steam` with no installation: the launcher's own Steam tile, which
/// opens the big screen. A start from a link never takes it.
pub fn launcher_tile_in_args(args: &[String]) -> Option<SiteLink> {
    if from_link(args) || args.iter().skip(1).any(|arg| arg == "--instance") {
        return None;
    }
    let at = args.iter().skip(1).position(|arg| arg == "--from")? + 1;
    (args.get(at + 1).map(String::as_str) == Some(crate::instance_link::From::Steam.word()))
        .then(|| SiteLink::new(OPEN, BIG_SCREEN.to_owned()))
}

/// The big screen's name among `SCREENS`.
const BIG_SCREEN: &str = "big-screen";

/// The link's kind (the site's address part, `site/src/catalog.ts` `KIND_PATH`) and
/// the Mods section it opens.
const KINDS: &[(&str, &str)] = &[
    ("mod", "mod"),
    ("modpack", "modpack"),
    ("resourcepack", "resourcepack"),
    ("shader", "shader"),
    ("datapack", "datapack"),
    ("map", "world"),
];

/// A catalog slug as the site writes it (`site/src/catalog.ts` `SLUG`).
fn slug(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit())
        && bytes
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// A game version's id as Mojang's list names them (`1.21.9`, `26.4-rc-1`, `25w45a`,
/// `b1.7.3`): letters, digits, dots, hyphens and underscores, a letter or digit first.
fn version_id(text: &str) -> bool {
    let bytes = text.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
}

/// Whether `text` starts with the scheme (any case), as the system hands it over.
fn ours(text: &str) -> bool {
    text.get(..SCHEME.len() + 1)
        .is_some_and(|start| start.eq_ignore_ascii_case(&format!("{SCHEME}:")))
}

/// Reads `fenek://<kind>/<slug>` (one closing slash allowed). Anything else, a query,
/// a fragment, an escape, a user, a port or a third part, is refused.
pub fn parse(text: &str) -> Option<SiteLink> {
    if text.len() > MAX_LINK || !text.is_ascii() || !ours(text) {
        return None;
    }
    let rest = text[SCHEME.len() + 1..].strip_prefix("//")?;
    // Only a link to play has a query, and only `from`.
    let (rest, query) = match rest.split_once('?') {
        Some((rest, query)) => (rest, Some(query)),
        None => (rest, None),
    };
    let rest = rest.strip_suffix('/').unwrap_or(rest);
    let (kind, name) = rest.split_once('/')?;
    if kind == PLAY {
        return play(name, query);
    }
    if kind == INSTANCE {
        return instance(name, query);
    }
    if query.is_some() {
        return None;
    }
    if kind == SHARE {
        return crate::mods::share::read_code(name).map(|code| SiteLink::new(SHARE, code));
    }
    if kind == INVITE {
        return crate::friends::invite::read_code(name).map(|code| SiteLink::new(INVITE, code));
    }
    if kind == OPEN {
        let screen = SCREENS.iter().find(|screen| **screen == name)?;
        return Some(SiteLink::new(OPEN, (*screen).to_owned()));
    }
    if kind == SERVER {
        return server_number(name).then(|| SiteLink::new(SERVER, name.to_owned()));
    }
    if kind == FILM {
        return slug(name).then(|| SiteLink::new(FILM, name.to_owned()));
    }
    if kind == VERSION {
        return version_id(name).then(|| SiteLink::new(VERSION, name.to_owned()));
    }
    let (_, section) = KINDS.iter().find(|(k, _)| *k == kind)?;
    slug(name).then(|| SiteLink::new(section, name.to_owned()))
}

/// The server a phone's link to play names when it goes by a short name: the
/// name, to be asked for its catalog number; None for a link with a number or no link to
/// play.
pub fn play_name(text: &str) -> Option<&str> {
    let rest = text.strip_prefix("fenek://play/")?;
    let target = rest.split(['/', '?']).next()?;
    (!catalog_number(target) && crate::monitor::write::short_ok(target)).then_some(target)
}

/// The same link to play with the server's number in place of its name.
pub fn with_number(text: &str, name: &str, number: &str) -> Option<SiteLink> {
    let rest = text.strip_prefix("fenek://play/")?.strip_prefix(name)?;
    if !rest.is_empty() && !rest.starts_with(['/', '?']) {
        return None;
    }
    parse(&format!("fenek://play/{number}{rest}"))
}

/// A project by its Mods section and slug, as the friends service sends what the
/// player sent from the website, or as a notification names it.
pub fn of_section(section: &str, name: &str) -> Option<SiteLink> {
    let (_, section) = KINDS.iter().find(|(_, s)| *s == section)?;
    slug(name).then(|| SiteLink::new(section, name.to_owned()))
}

/// Whether a start came from a link: then its other arguments are not the player's
/// (a link can smuggle words into the command line) and none of them is honoured.
pub fn from_link(args: &[String]) -> bool {
    args.iter().any(|arg| ours(arg))
}

/// The link among a start's arguments, when it is one the launcher opens.
pub fn in_args(args: &[String]) -> Option<SiteLink> {
    args.iter().find(|arg| ours(arg)).and_then(|arg| parse(arg))
}

/// `--play <number> [--build <build>]` among a start's arguments (a shortcut, or an
/// owner's own button), as a link to play. A start from a link never takes them.
pub fn play_in_args(args: &[String]) -> Option<SiteLink> {
    if from_link(args) {
        return None;
    }
    let value = |flag: &str| {
        let at = args.iter().skip(1).position(|arg| arg == flag)? + 1;
        args.get(at + 1).map(String::as_str)
    };
    let number = value("--play").filter(|number| catalog_number(number))?;
    let mut link = play(number, None)?;
    if args.iter().any(|arg| arg == "--build") {
        link.build = Some(build_number(value("--build")?)?);
    }
    link.from = Some(SHORTCUT);
    Some(link)
}

/// The link waiting for the interface, and when links were taken.
#[derive(Default)]
pub struct SiteLinks {
    waiting: Mutex<Option<SiteLink>>,
    taken: Mutex<VecDeque<Instant>>,
}

impl SiteLinks {
    /// Keeps `link` unless too many came this minute; true when it was kept.
    pub fn offer(&self, link: SiteLink, now: Instant) -> bool {
        {
            let Ok(mut taken) = self.taken.lock() else {
                return false;
            };
            while taken
                .front()
                .is_some_and(|at| now.duration_since(*at) >= MINUTE)
            {
                taken.pop_front();
            }
            if taken.len() >= MAX_PER_MINUTE {
                return false;
            }
            taken.push_back(now);
        }
        match self.waiting.lock() {
            Ok(mut waiting) => {
                *waiting = Some(link);
                true
            }
            Err(_) => false,
        }
    }

    /// The friend's invite the player came to the launcher by, from the name of the
    /// file they downloaded: it waits as its link would.
    pub fn came_by(&self, code: String) {
        self.offer(SiteLink::new(INVITE, code), Instant::now());
    }

    /// The waiting link, once.
    pub fn take(&self) -> Option<SiteLink> {
        self.waiting.lock().ok()?.take()
    }
}

/// A link that arrived: kept, the interface told and the window shown; whether it was.
/// A refused or dropped link only notes that one came, never the link itself.
pub fn arrive<R: Runtime>(app: &AppHandle<R>, link: Option<SiteLink>) -> bool {
    let note = |line: &str| {
        if let Some(state) = app.try_state::<crate::state::AppState>() {
            state.console().info(line);
        }
    };
    let Some(mut link) = link else {
        note("A site link was refused");
        return false;
    };
    if link.kind == HELP {
        link = crate::uninstall_help::ready(app, link);
    }
    // An installation's link starts its game only with its key; one the player does not
    // have opens nothing.
    if link.kind == INSTANCE {
        let Some(state) = app.try_state::<crate::state::AppState>() else {
            return false;
        };
        let Ok(id) = link.slug.parse::<crate::storage::paths::InstanceId>() else {
            note("A site link was refused");
            return false;
        };
        let Ok((root, _)) = crate::mods::content::instance_of(&state, id) else {
            note("A link to an unknown installation was refused");
            return false;
        };
        if let Some(key) = link.key.take() {
            link.start = crate::instance_link::key_matches(&root, id, &key);
        }
        if link.start {
            crate::stats::deck(
                &state,
                match link.from {
                    Some("steam") => crate::stats::DeckStep::StartSteam,
                    _ => crate::stats::DeckStep::StartShortcut,
                },
            );
        }
    }
    let Some(links) = app.try_state::<SiteLinks>() else {
        return false;
    };
    if !links.offer(link, Instant::now()) {
        note("A site link was dropped: too many");
        return false;
    }
    let Some(lifecycle) = app.try_state::<crate::lifecycle::LifecycleController>() else {
        return false;
    };
    lifecycle.show_main_window(app);
    let _ = app.emit(READY_EVENT, ());
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(kind: &'static str, slug: &str) -> Option<SiteLink> {
        Some(SiteLink::new(kind, slug.to_owned()))
    }

    #[test]
    fn the_launchers_own_steam_tile_opens_the_big_screen() {
        let args = |list: &[&str]| -> Vec<String> {
            std::iter::once("launcher")
                .chain(list.iter().copied())
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(
            launcher_tile_in_args(&args(&["--from", "steam"])),
            link("open", "big-screen")
        );
        assert_eq!(parse("fenek://open/big-screen"), link("open", "big-screen"));
        // An installation's tile, another word, nothing after the flag, or a link: no.
        for list in [
            &[
                "--from",
                "steam",
                "--instance",
                "00000000-0000-4000-8000-000000000001",
            ][..],
            &["--from", "shortcut"],
            &["--from", "Steam"],
            &["--from"],
            &[],
            &["--from", "steam", "fenek://open/mods"],
        ] {
            assert_eq!(launcher_tile_in_args(&args(list)), None, "{list:?}");
        }
    }

    #[test]
    fn a_phone_s_link_by_a_short_name_takes_the_number_the_service_gives() {
        assert_eq!(play_name("fenek://play/lesnoe"), Some("lesnoe"));
        assert_eq!(play_name("fenek://play/lesnoe/2?from=qr"), Some("lesnoe"));
        assert_eq!(play_name("fenek://play/4812/2"), None);
        assert_eq!(play_name("fenek://server/lesnoe"), None);
        for junk in [
            "fenek://play/",
            "fenek://play/a",
            "fenek://play/Les",
            "fenek://play/a--b",
            "fenek://play/../x",
        ] {
            assert_eq!(play_name(junk), None, "{junk}");
        }
        assert_eq!(
            with_number("fenek://play/lesnoe/2?from=qr", "lesnoe", "4812"),
            play_link("4812", Some(2), Some("qr"))
        );
        assert_eq!(
            with_number("fenek://play/lesnoe", "lesnoe", "4812"),
            play_link("4812", None, None)
        );
        // A name that is only the start of the link's is not it, and the number is read again.
        assert_eq!(
            with_number("fenek://play/lesnoenet", "lesnoe", "4812"),
            None
        );
        assert_eq!(with_number("fenek://play/lesnoe", "lesnoe", "0"), None);
        assert_eq!(with_number("fenek://play/lesnoe/9", "lesnoe", "4812"), None);
    }

    fn play_link(number: &str, build: Option<u8>, from: Option<&'static str>) -> Option<SiteLink> {
        Some(SiteLink {
            build,
            from,
            ..SiteLink::new("play", number.to_owned())
        })
    }

    #[test]
    fn reads_a_game_versions_link() {
        for id in [
            "26.4-rc-1",
            "1.21.9",
            "25w45a",
            "b1.7.3",
            "rd-132211",
            "c0.30_01c",
        ] {
            assert_eq!(
                parse(&format!("fenek://version/{id}")),
                link("version", id),
                "{id}"
            );
        }
        assert_eq!(parse("fenek://version/1.21.9/"), link("version", "1.21.9"));
        for bad in [
            "fenek://version/",
            "fenek://version/.hidden",
            "fenek://version/-x",
            "fenek://version/1.21 9",
            "fenek://version/1.21%209",
            "fenek://version/1.21.9/2",
            "fenek://version/1.21.9?from=site",
            "fenek://version/1.21.9#x",
            "fenek://version/..",
            "fenek://version/a\\b",
            "fenek://VERSION/1.21.9",
            &format!("fenek://version/{}", "a".repeat(65)),
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn reads_a_filming_worlds_link() {
        assert_eq!(
            parse("fenek://film/fenek-grapple"),
            link("film", "fenek-grapple")
        );
        for bad in [
            "fenek://film/",
            "fenek://film/../x",
            "fenek://film/a/b",
            "fenek://film/fenek-grapple?place=x",
            "fenek://film/Fenek",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_a_link_to_play_with_a_build() {
        assert_eq!(parse("fenek://play/4812"), play_link("4812", None, None));
        assert_eq!(parse("fenek://play/4812/"), play_link("4812", None, None));
        assert_eq!(
            parse("fenek://play/4812/2"),
            play_link("4812", Some(2), None)
        );
        assert_eq!(
            parse("fenek://play/4812/4?from=qr"),
            play_link("4812", Some(4), Some("qr"))
        );
        assert_eq!(
            parse("fenek://play/4812/?from=discord"),
            play_link("4812", None, Some("discord"))
        );
        // A desktop shortcut (Windows, macOS) is a link with its own word.
        assert_eq!(
            parse(&crate::shortcut::link("4812", 3)),
            play_link("4812", Some(3), Some("shortcut"))
        );
        // A word not on the list is left out, the link still opens.
        assert_eq!(
            parse("fenek://play/4812?from=myspace"),
            play_link("4812", None, None)
        );
        for bad in [
            "fenek://play/",
            "fenek://play/0",
            "fenek://play/a77",
            "fenek://play/4812/0",
            "fenek://play/4812/5",
            "fenek://play/4812/12",
            "fenek://play/4812/2/x",
            "fenek://play/4812/main",
            "fenek://play/play.example.com",
            "fenek://play/4812?from=QR",
            "fenek://play/4812?from=",
            "fenek://play/4812?from=qr&join=1",
            "fenek://play/4812?server=evil.example",
            "fenek://play/4812?from=qr#x",
            "fenek://play/4812?from=q%72",
            "fenek://play/4812?--server=evil",
            "fenek://PLAY/4812",
            "fenek://mod/sodium?from=qr",
            "fenek://server/4812?from=qr",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        let json = serde_json::to_value(parse("fenek://play/7/3?from=vk")).unwrap();
        assert_eq!(
            json,
            serde_json::json!({ "kind": "play", "slug": "7", "build": 3, "from": "vk" })
        );
        // Other links keep their shape.
        let json = serde_json::to_value(parse("fenek://mod/sodium")).unwrap();
        assert_eq!(json, serde_json::json!({ "kind": "mod", "slug": "sodium" }));
    }

    #[test]
    fn reads_play_from_the_command_line() {
        let args = |list: &[&str]| -> Vec<String> {
            std::iter::once("launcher")
                .chain(list.iter().copied())
                .map(str::to_owned)
                .collect()
        };
        assert_eq!(
            play_in_args(&args(&["--play", "4812"])),
            play_link("4812", None, Some("shortcut"))
        );
        assert_eq!(
            play_in_args(&args(&["--build", "2", "--play", "4812"])),
            play_link("4812", Some(2), Some("shortcut"))
        );
        for bad in [
            &["--play"][..],
            &["--play", "0"],
            &["--play", "a12"],
            &["--play", "4812/2"],
            &["--play", "4812", "--build"],
            &["--play", "4812", "--build", "5"],
            &["--play=4812"],
            &["--build", "2"],
            &["--play", "4812", "fenek://mod/sodium"],
            &[],
        ] {
            assert_eq!(play_in_args(&args(bad)), None, "{bad:?}");
        }
        // The program's own path is never read as a flag's value.
        assert_eq!(play_in_args(&["--play".to_owned()]), None);
    }

    #[test]
    fn reads_the_links_the_site_makes() {
        assert_eq!(
            parse("fenek://mod/sodium-extra"),
            link("mod", "sodium-extra")
        );
        assert_eq!(
            parse("fenek://mod/sodium-extra/"),
            link("mod", "sodium-extra")
        );
        assert_eq!(parse("FENEK://mod/sodium"), link("mod", "sodium"));
        assert_eq!(parse("fenek://map/skyblock_2"), link("world", "skyblock_2"));
        assert_eq!(parse("fenek://shader/bsl"), link("shader", "bsl"));
        assert_eq!(parse("fenek://modpack/1"), link("modpack", "1"));
        assert_eq!(parse("fenek://datapack/a-b"), link("datapack", "a-b"));
        assert_eq!(parse("fenek://resourcepack/x"), link("resourcepack", "x"));
        let longest = format!("fenek://mod/{}", "a".repeat(64));
        assert!(parse(&longest).is_some());
    }

    #[test]
    fn refuses_everything_else() {
        let long = format!("fenek://mod/{}", "a".repeat(65));
        let huge = format!("fenek://mod/a{}", "/".repeat(300));
        for bad in [
            "",
            "fenek:",
            "fenek://",
            "fenek:mod/sodium",
            "fenek:/mod/sodium",
            "fenek:///mod/sodium",
            "fenek://mod",
            "fenek://mod/",
            "fenek://mod//",
            "fenek://world/sodium",
            "fenek://MOD/sodium",
            "fenek://mod/Sodium",
            "fenek://mod/-sodium",
            "fenek://mod/_sodium",
            "fenek://mod/so.dium",
            "fenek://mod/so%20dium",
            "fenek://mod/so%2Fdium",
            "fenek://mod/sodium?install=1",
            "fenek://mod/sodium#x",
            "fenek://mod/sodium/versions",
            "fenek://mod/../../etc/passwd",
            "fenek://mod/..",
            "fenek://user@mod/sodium",
            "fenek://mod:80/sodium",
            "fenek://mod/sodium extra",
            "fenek://mod/sodium\" --background",
            "fenek://mod/sodium\0",
            "fenek://mod/sodium\n",
            "fenek://mod/sodiüm",
            "fenek://mod/ѕodium",
            "fenek://mod\\sodium",
            "https://fenek.to/ru/mod/sodium",
            "javascript:alert(1)",
            "fenekx://mod/sodium",
            "xfenek://mod/sodium",
            " fenek://mod/sodium",
            &long,
            &huge,
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn reads_an_invite() {
        assert_eq!(parse("fenek://invite/k7qm3xrp"), link("invite", "k7qm3xrp"));
        assert_eq!(
            parse("fenek://invite/K7QM3XRP/"),
            link("invite", "k7qm3xrp")
        );
        for bad in [
            "fenek://invite/",
            "fenek://invite/k7qm3xr0",
            "fenek://invite/k7qm3xrpp",
            "fenek://invite/k7qm-3xrp",
            "fenek://invite/k7qm3xrp/join",
            "fenek://invite/k7qm3xrp?join=1",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(of_section("invite", "k7qm3xrp"), None);
    }

    #[test]
    fn reads_a_shared_server() {
        assert_eq!(parse("fenek://share/k7qm-3xrp"), link("share", "K7QM3XRP"));
        assert_eq!(parse("fenek://share/K7QM3XRP/"), link("share", "K7QM3XRP"));
        for bad in [
            "fenek://share/K7QM3XR0",
            "fenek://share/K7QM3XRP/x",
            "fenek://share/K7QM%2D3XRP",
            "fenek://share/",
            "fenek://share/K7QM3XRP?install=1",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(of_section("share", "K7QM3XRP"), None);
        assert_eq!(parse("fenek://server/1042"), link("server", "1042"));
        assert_eq!(parse("fenek://server/a77/"), link("server", "a77"));
        assert_eq!(
            parse("fenek://server/999999999999"),
            link("server", "999999999999")
        );
        for bad in [
            "fenek://server/",
            "fenek://server/0",
            "fenek://server/012",
            "fenek://server/a",
            "fenek://server/a0",
            "fenek://server/b77",
            "fenek://server/A77",
            "fenek://server/aa77",
            "fenek://server/1042a",
            "fenek://server/-1",
            "fenek://server/1e3",
            "fenek://server/1000000000000",
            "fenek://server/play.example.com",
            "fenek://server/127.0.0.1:25565",
            "fenek://server/1042?join=1",
            "fenek://server/1042/play",
            "fenek://servers/1042",
            "fenek://SERVER/1042",
        ] {
            assert_eq!(parse(bad), None, "{bad:?}");
        }
        // The friends service never sends one.
        assert_eq!(of_section("server", "1042"), None);
    }

    #[test]
    fn reads_a_help_guides_screen() {
        assert_eq!(
            parse("fenek://open/installations"),
            link("open", "installations")
        );
        assert_eq!(
            parse("fenek://open/new-installation/"),
            link("open", "new-installation")
        );
        assert_eq!(
            parse("fenek://open/installation-settings"),
            link("open", "installation-settings")
        );
        assert_eq!(parse("fenek://open/mods"), link("open", "mods"));
        assert_eq!(parse("fenek://open/accounts"), link("open", "accounts"));
        assert_eq!(parse("fenek://open/worlds"), link("open", "worlds"));
        assert_eq!(parse("fenek://open/skins"), link("open", "skins"));
        assert_eq!(parse("fenek://open/servers"), link("open", "servers"));
        assert_eq!(parse("fenek://open/friends"), link("open", "friends"));
        assert_eq!(parse("fenek://open/settings"), link("open", "settings"));
        assert_eq!(
            parse("fenek://open/settings-privacy"),
            link("open", "settings-privacy")
        );
        assert_eq!(
            parse("fenek://open/settings-voice"),
            link("open", "settings-voice")
        );
        assert_eq!(parse("fenek://open/themes"), link("open", "themes"));
        assert_eq!(parse("fenek://open/earn"), link("open", "earn"));
        assert_eq!(parse("fenek://open/backups"), link("open", "backups"));
        for bad in [
            "fenek://open/",
            "fenek://open/settings-reset",
            "fenek://open/Installations",
            "fenek://open/installations/x",
            "fenek://open/installations?id=1",
            "fenek://open/installations#x",
            "fenek://open/new%2Dinstallation",
            "fenek://OPEN/installations",
        ] {
            assert_eq!(parse(bad), None, "{bad}");
        }
        assert_eq!(of_section("open", "installations"), None);
    }

    #[test]
    fn a_project_by_its_section() {
        assert_eq!(
            of_section("world", "sky_block-2"),
            link("world", "sky_block-2")
        );
        assert_eq!(of_section("mod", "sodium"), link("mod", "sodium"));
        for (section, name) in [
            ("map", "x"),
            ("MOD", "x"),
            ("mod", ""),
            ("mod", "Sodium"),
            ("mod", "../x"),
            ("mod", "a/b"),
            ("", "x"),
        ] {
            assert_eq!(of_section(section, name), None, "{section} {name}");
        }
    }

    #[test]
    fn a_start_from_a_link_honours_no_other_argument() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        let start = args(&["launcher", "fenek://mod/sodium", "--background"]);
        assert!(from_link(&start));
        assert_eq!(in_args(&start), link("mod", "sodium"));
        assert!(!from_link(&args(&["launcher", "--background"])));
        assert_eq!(in_args(&args(&["launcher"])), None);
        // A broken link still marks the start as a link's.
        let broken = args(&["launcher", "FENEK://mod/x?y", "--background"]);
        assert!(from_link(&broken));
        assert_eq!(in_args(&broken), None);
        // The first link counts.
        let two = args(&["launcher", "fenek://mod/a", "fenek://mod/b"]);
        assert_eq!(in_args(&two), link("mod", "a"));
    }

    #[test]
    fn keeps_the_newest_link_and_at_most_ten_a_minute() {
        let links = SiteLinks::default();
        let start = Instant::now();
        assert_eq!(links.take(), None);
        assert!(links.offer(link("mod", "a").unwrap(), start));
        assert!(links.offer(link("mod", "b").unwrap(), start));
        assert_eq!(links.take(), link("mod", "b"));
        assert_eq!(links.take(), None);
        for _ in 2..MAX_PER_MINUTE {
            assert!(links.offer(link("mod", "c").unwrap(), start));
        }
        assert!(!links.offer(link("mod", "d").unwrap(), start));
        assert_eq!(links.take(), link("mod", "c"));
        assert!(links.offer(link("mod", "e").unwrap(), start + MINUTE));
        assert_eq!(links.take(), link("mod", "e"));
    }

    #[test]
    fn reads_an_installations_link() {
        let id = "0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e";
        let key = "0123456789abcdef0123456789abcdef";
        let opened = parse(&format!("fenek://instance/{id}")).unwrap();
        assert_eq!((opened.kind, opened.slug.as_str()), (INSTANCE, id));
        assert!(!opened.start && opened.key.is_none());
        let keyed = parse(&crate::instance_link::link(id, key)).unwrap();
        assert_eq!(keyed.key.as_deref(), Some(key));
        // A link never starts the game by itself, and its key is never sent on.
        assert!(!keyed.start);
        let sent = serde_json::to_value(&keyed).unwrap();
        assert!(!sent.to_string().contains(key), "{sent}");
        for refused in [
            "fenek://instance/".to_owned(),
            "fenek://instance/../../x".to_owned(),
            format!("fenek://instance/{}", id.to_uppercase()),
            format!("fenek://instance/{id}/play"),
            format!("fenek://instance/{id}?start=1"),
            format!("fenek://instance/{id}?k=xyz"),
            format!("fenek://instance/{id}?k={}", key.to_uppercase()),
            format!("fenek://instance/{id}?k={key}&from=steam"),
            format!("fenek://instance/{id}#k={key}"),
        ] {
            assert_eq!(parse(&refused), None, "{refused}");
        }
    }

    #[test]
    fn an_installation_starts_from_the_command_line_only() {
        let args = |list: &[&str]| -> Vec<String> {
            std::iter::once("launcher")
                .chain(list.iter().copied())
                .map(str::to_owned)
                .collect()
        };
        let id = "0b1e5c1a-7e0f-4b8e-9d5c-2f3a4b5c6d7e";
        let start = instance_in_args(&args(&["--instance", id, "--from", "steam"])).unwrap();
        assert!(start.start);
        assert_eq!(start.from, Some("steam"));
        let link = format!("fenek://instance/{id}");
        assert_eq!(instance_in_args(&args(&["--instance", id, &link])), None);
    }
}
