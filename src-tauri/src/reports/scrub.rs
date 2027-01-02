//! What a report must not carry, removed before the player sees the
//! preview: chat, player names, UUIDs, IP and server addresses, world names
//! and the home folder, on top of the export's token and path redaction.
//! Mod names and versions stay; without them a report is useless.

use std::path::Path;
use std::sync::LazyLock;

use regex::Regex;
use serde::Serialize;

/// Who and where to hide.
#[derive(Clone)]
pub struct Context<'a> {
    /// Player names of saved accounts and no-token profiles.
    pub names: Vec<String>,
    pub home: Option<&'a Path>,
    pub data_root: &'a Path,
}

/// How much was replaced, shown with the preview.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub chat_lines: usize,
    pub names: usize,
    pub addresses: usize,
    pub worlds: usize,
    pub ids: usize,
}

impl Counts {
    pub fn add(&mut self, other: Counts) {
        self.chat_lines += other.chat_lines;
        self.names += other.names;
        self.addresses += other.addresses;
        self.worlds += other.worlds;
        self.ids += other.ids;
    }
}

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("scrub pattern")
}

/// `[CHAT] …` lines, and the server's own copy of a message, `<Name> text` or `[Not
/// Secure] …` after any log's prefix (also `[thread/LEVEL] logger: `, as the launcher
/// folds the game's output), its `/me`, and the private messages
/// and passwords in commands that a server prints.
static CHAT: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"\[CHAT\]",
        r"|(?:^|\]: |^(?:\[[^\]]*\] ?){1,4}(?:[\w.$/-]{1,100}: |\([^)\s]{1,60}\) ))",
        r"(?:\[Not Secure\] |<[A-Za-z0-9_]{1,16}> )",
        r"|Server thread/INFO\][^<]{0,120}?: \* [A-Za-z0-9_]{1,16} ",
        r"|(?i:issued server command: /(?:\w+:)?(?:msg|tell|w|whisper|m|pm|dm|r|reply|me|say|teammsg|tm|login|l|log|register|reg|unregister|changepassword|changepass|cp)\b)",
    ))
});
/// The player name the game prints itself.
static PLAYER: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(Setting user: |--username[ =,]+|\buser(?:name)?[=:] ?|Player name: )([A-Za-z0-9_]{1,16})")
});
/// The launcher's own lines that name an account or a profile. Its state stands after an
/// account's name, so a mod's "Account something: …" or "Account Manager" is not one of them.
static OWN_NAME: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(\bAccount |\((?:the full game, no account check|Minecraft demo)\) as )",
        r"([A-Za-z0-9_]{1,16})",
        r"(: (?:signed_out|signing_in|refreshing|verified_access|no_access|profile_setup_required|reauth_required",
        r"|service_unavailable|app_not_approved|restricted|protocol_error|sign_out_pending)\b",
        r"|: checking the installation)",
    ))
});
static OWN_PROFILE: LazyLock<Regex> =
    LazyLock::new(|| re(r"(\bNo-token profile added: )([A-Za-z0-9_]{1,16})(\s*$)"));
/// Who plays, as the game says it when it starts.
static GAME_NAME: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?:Setting user: |--username[ =,]+)([A-Za-z0-9_]{1,16})\b"));
static UUID: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)\b[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}\b")
});
/// Candidates only: what stands beside one is looked at where it is replaced, so two
/// addresses with one character between them (`a/b`) both count.
static IPV4: LazyLock<Regex> = LazyLock::new(|| re(r"((?:\d{1,3}\.){3}\d{1,3})(:\d{1,5})?"));
/// Candidates only; [`std::net::Ipv6Addr`] decides, so `12:00:03` is a time.
static IPV6: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)\[?[0-9a-f]{0,4}:[0-9a-f:]*:[0-9a-f]{0,4}\]?"));
/// "Connecting to play.example.net, 25565", `--server`, quick play.
static SERVER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(Connecting to |--server[ =,]+|--quickPlayMultiplayer[ =,]+|Joining server |Server address: |Can't ping )([^\s,]+)",
    )
});
/// A host by its error (`UnknownHostException: play.example.net`) and one beside the
/// address found for it (`play.example.net/<ip>:25565`), read once addresses are hidden.
static HOST_ERROR: LazyLock<Regex> = LazyLock::new(|| re(r"(UnknownHostException: )([^\s:,<]+)"));
static HOST_OF_IP: LazyLock<Regex> =
    LazyLock::new(|| re(r"([A-Za-z0-9_-]+(?:\.[A-Za-z0-9_-]+)+)\.?/<ip>"));
/// The game's own services: that one of them was not found says why, and names no one.
const GAME_HOSTS: &[&str] = &[
    "mojang.com",
    "minecraft.net",
    "minecraftservices.com",
    "microsoft.com",
    "microsoftonline.com",
    "live.com",
    "xboxlive.com",
];

fn game_host(host: &str) -> bool {
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    GAME_HOSTS.iter().any(|own| {
        host.strip_suffix(own)
            .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
    })
}
static WORLD_PATH: LazyLock<Regex> = LazyLock::new(|| re(r"(saves[/\\])([^/\\\r\n]+)"));
static WORLD_NAME: LazyLock<Regex> = LazyLock::new(|| {
    re(r#"(Preparing level "|ServerLevel\[|--quickPlaySingleplayer[ =,]+|level ')([^"\]']+)"#)
});

/// A user folder in any spelling the plain home-folder replacement misses:
/// `C:\\Users\\x` (JSON), another letter case, `/home/x`, `/Users/x`, and an
/// Android app folder (the logs service's rule, services/logs check.rs). The
/// name runs to the next separator, spaces included: `C:/Users/Ana Maria/`.
pub(crate) static HOME: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)([A-Z]:[\\/]+(?:Users|Documents and Settings)[\\/]+|/Users/|/home/|/storage/emulated/\d+/Android/data/)([^\\/:"'<>\r\n]+(?:(?:'|\\u0027)\w[^\\/:"'<>\r\n]*)*)"#,
    )
});

/// How much of `rest`, what follows a user folder's name, still belongs to a longer name:
/// `.Smith` after `Ana`, or ` Smith` before a separator where names may hold `spaces`.
pub(crate) fn name_goes_on(rest: &str, spaces: bool) -> usize {
    let end = rest
        .find(['/', '\\', ':', '"', '\'', '<', '>', '\r', '\n'])
        .unwrap_or(rest.len());
    let part = &rest[..end];
    let mut chars = part.chars();
    let (joined, spaced) = match chars.next() {
        Some('.') => (chars.next().is_some_and(char::is_alphanumeric), false),
        Some(c) => (
            c.is_alphanumeric() || matches!(c, '_' | '-' | '%'),
            c == ' ',
        ),
        None => (false, false),
    };
    let folder = spaces && rest[end..].starts_with(['/', '\\']) && !part.ends_with(' ');
    if folder && (joined || spaced) {
        part.len()
    } else if joined {
        part.split(char::is_whitespace)
            .next()
            .unwrap_or_default()
            .trim_end_matches(|c: char| !c.is_alphanumeric())
            .len()
    } else {
        0
    }
}

/// What stands between `<` and `>` in place of what was hidden, here and in
/// [`crate::diagnostics`]: a player may be named so.
const MARKS: &[&str] = &[
    "data", "ip", "player", "redacted", "run", "server", "user", "uuid", "world",
];

/// A name to hide wherever it stands as a whole word, in any letter case.
struct Name {
    word: Regex,
    /// Whether a character beside the name makes it a part of a longer word.
    in_word: fn(char) -> bool,
    mark: &'static str,
}

impl Name {
    fn new(name: &str, in_word: fn(char) -> bool, mark: &'static str) -> Option<Self> {
        if name.chars().count() < 3 {
            return None;
        }
        let word = Regex::new(&format!("(?i){}", regex::escape(name))).ok()?;
        Some(Self {
            word,
            in_word,
            mark,
        })
    }

    /// The OS account's name, the last part of the home folder. Split by hand: either
    /// separator, whatever system reads the path.
    fn account(home: &Path) -> Option<Self> {
        let home = home.to_str()?.trim_end_matches(['/', '\\']);
        let name = home.rsplit(['/', '\\']).next()?;
        Self::new(name, |c| c.is_alphanumeric() || c == '_', "<user>")
    }

    fn player(name: &str) -> Option<Self> {
        Self::new(name, |c| c.is_ascii_alphanumeric() || c == '_', "<player>")
    }

    /// Whether the name stands at `range` as a whole word.
    fn whole(&self, line: &str, range: std::ops::Range<usize>) -> bool {
        let before = line[..range.start].chars().next_back();
        let after = line[range.end..].chars().next();
        !before.is_some_and(self.in_word) && !after.is_some_and(self.in_word)
    }

    /// Where the name ends that begins at `start`, maybe as the start of a longer one.
    fn end_at(&self, line: &str, start: usize) -> Option<usize> {
        self.word
            .find_at(line, start)
            .filter(|m| m.start() == start)
            .map(|m| m.end())
    }

    /// Whether the name begins at `start`.
    fn begins_at(&self, line: &str, start: usize) -> bool {
        self.word
            .find_at(line, start)
            .is_some_and(|m| m.start() == start && self.whole(line, m.range()))
    }

    /// What stands beside the name is only looked at, so of two names with one character
    /// between them both go.
    fn hide(&self, line: &str, counts: &mut usize) -> String {
        let mut hidden = false;
        let out = self.word.replace_all(line, |c: &regex::Captures<'_>| {
            let at = c.get(0).map_or(0..0, |m| m.range());
            let ours = line[..at.start].ends_with('<')
                && line[at.end..].starts_with('>')
                && MARKS.contains(&&c[0]);
            if ours || !self.whole(line, at) {
                return c[0].to_owned();
            }
            hidden = true;
            self.mark.to_owned()
        });
        *counts += usize::from(hidden);
        out.into_owned()
    }
}

/// The names of a text, read once for all its lines.
struct Names {
    account: Option<Name>,
    players: Vec<Name>,
}

fn valid_ipv4(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| p.parse::<u8>().is_ok())
        && !matches!(text, "0.0.0.0" | "127.0.0.1")
}

/// Names taken from one text at most.
const MOST_NAMES: usize = 200;

/// The known names and the ones the text itself gives: an account or a profile that was
/// removed or renamed is no longer saved, but the log still has it. The chat gives none:
/// anyone can write the game's words there.
fn all_names(text: &str, known: &[String]) -> Vec<String> {
    let mut names = known.to_vec();
    for line in text.lines().filter(|line| !CHAT.is_match(line)) {
        let own = [&OWN_NAME, &OWN_PROFILE]
            .into_iter()
            .filter_map(|pattern| pattern.captures(line)?.get(2));
        let game = GAME_NAME.captures(line).and_then(|c| c.get(1));
        for name in own.chain(game).map(|m| m.as_str()) {
            if names.len() < known.len() + MOST_NAMES
                && !names.iter().any(|known| known.eq_ignore_ascii_case(name))
            {
                names.push(name.to_owned());
            }
        }
    }
    names
}

/// One line, already free of tokens and private paths.
fn line(text: &str, names: &Names, counts: &mut Counts) -> String {
    if CHAT.is_match(text) {
        counts.chat_lines += 1;
        return "[chat line removed]".to_owned();
    }
    // Addresses and worlds first: they are found by the words before them, and a name can
    // be one of those words ("server").
    let mut out = text.to_owned();
    if SERVER.is_match(&out) {
        counts.addresses += 1;
        out = SERVER.replace_all(&out, "${1}<server>").into_owned();
    }
    let ips = IPV4
        .replace_all(&out, |c: &regex::Captures<'_>| {
            let whole = c.get(0).map_or(0..0, |m| m.range());
            let mut after = out[whole.end..].chars();
            let next = after.next();
            // A full stop that ends a sentence is no part of a longer number.
            let ends = match next {
                Some('.') => !after.next().is_some_and(char::is_alphanumeric),
                Some(n) => !(n.is_alphanumeric() || n == '_'),
                None => true,
            };
            let starts = !out[..whole.start]
                .chars()
                .next_back()
                .is_some_and(|b| b.is_alphanumeric() || matches!(b, '_' | '.'));
            if starts
                && ends
                && valid_ipv4(&c[1])
                && !crash_analyze::scrub::is_a_version(&out[..whole.start], &out[whole.end..])
            {
                counts.addresses += 1;
                "<ip>".to_owned()
            } else {
                c[0].to_owned()
            }
        })
        .into_owned();
    out = ips;
    let ips = IPV6
        .replace_all(&out, |c: &regex::Captures<'_>| {
            let bare = c[0].trim_start_matches('[').trim_end_matches(']');
            // Java 8 writes a port right after an address of all eight groups.
            let address = bare.parse::<std::net::Ipv6Addr>().or_else(|e| {
                bare.rsplit_once(':')
                    .filter(|(_, port)| port.bytes().all(|b| b.is_ascii_digit()))
                    .map_or(Err(e), |(address, _)| address.parse())
            });
            match address {
                Ok(ip) if !ip.is_loopback() && !ip.is_unspecified() => {
                    counts.addresses += 1;
                    "<ip>".to_owned()
                }
                _ => c[0].to_owned(),
            }
        })
        .into_owned();
    out = ips;
    for (pattern, kept) in [
        (&HOST_ERROR, "${1}<server>"),
        (&HOST_OF_IP, "<server>/<ip>"),
    ] {
        out = pattern
            .replace_all(&out, |c: &regex::Captures<'_>| {
                if game_host(&c[c.len() - 1]) {
                    return c[0].to_owned();
                }
                counts.addresses += 1;
                let mut hidden = String::new();
                c.expand(kept, &mut hidden);
                hidden
            })
            .into_owned();
    }
    if WORLD_PATH.is_match(&out) || WORLD_NAME.is_match(&out) {
        counts.worlds += 1;
        out = WORLD_PATH.replace_all(&out, "${1}<world>").into_owned();
        out = WORLD_NAME.replace_all(&out, "${1}<world>").into_owned();
    }
    if UUID.is_match(&out) {
        counts.ids += 1;
        out = UUID.replace_all(&out, "<uuid>").into_owned();
    }
    // Then the names. The ones found by the words before them go first, since the account
    // may be one of those words ("User"); an account name there is left whole for the next
    // step, as it may hold spaces.
    let mut found = false;
    out = PLAYER
        .replace_all(&out, |c: &regex::Captures<'_>| {
            let at = c.get(2).map_or(0, |m| m.start());
            if names
                .account
                .as_ref()
                .is_some_and(|a| a.begins_at(&out, at))
            {
                return c[0].to_owned();
            }
            found = true;
            format!("{}<player>", &c[1])
        })
        .into_owned();
    counts.names += usize::from(found);
    for own in [&OWN_NAME, &OWN_PROFILE] {
        if own.is_match(&out) {
            counts.names += 1;
            out = own.replace_all(&out, "${1}<player>${3}").into_owned();
        }
    }
    // The home folders, then the known account name elsewhere. After the own folder the
    // line may go on without a separator; another's name may only start as the own.
    if HOME.is_match(&out) {
        counts.names += 1;
        out = HOME
            .replace_all(&out, |c: &regex::Captures<'_>| {
                let name = c.get(2).map_or(0..0, |m| m.range());
                let own = names
                    .account
                    .as_ref()
                    .and_then(|a| a.end_at(&out, name.start));
                let kept = own.map_or("", |own| {
                    let more = name_goes_on(&out[own..], !c[1].ends_with("/home/"));
                    out.get(own + more..name.end).unwrap_or_default()
                });
                format!("{}<user>{kept}", &c[1])
            })
            .into_owned();
    }
    if let Some(account) = &names.account {
        out = account.hide(&out, &mut counts.names);
    }
    for name in &names.players {
        out = name.hide(&out, &mut counts.names);
    }
    out
}

/// A whole text: the export's redaction, then [`line`] per line.
pub fn text(text: &str, cx: &Context<'_>) -> (String, Counts) {
    let sanitized = crate::diagnostics::sanitize(text, cx.home, cx.data_root);
    let names = Names {
        account: cx.home.and_then(Name::account),
        players: all_names(&sanitized, &cx.names)
            .iter()
            .filter_map(|name| Name::player(name))
            .collect(),
    };
    let mut counts = Counts::default();
    let lines: Vec<String> = sanitized
        .lines()
        .map(|l| line(l, &names, &mut counts))
        .collect();
    let mut out = lines.join("\n");
    if sanitized.ends_with('\n') {
        out.push('\n');
    }
    (out, counts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::dto::AccountState;

    fn cx(root: &Path) -> Context<'_> {
        Context {
            names: vec!["Alex_Tester".into(), "Bo".into()],
            home: Some(Path::new("/home/jurgen")),
            data_root: root,
        }
    }

    /// An account or a profile that is gone from the launcher is in no list of names; its
    /// lines in the log still name it.
    #[test]
    fn a_name_that_is_no_longer_saved_goes_too() {
        let root = Path::new("/data");
        for state in [
            AccountState::SignedOut,
            AccountState::SigningIn,
            AccountState::Refreshing,
            AccountState::VerifiedAccess,
            AccountState::NoAccess,
            AccountState::ProfileSetupRequired,
            AccountState::ReauthRequired,
            AccountState::ServiceUnavailable,
            AccountState::AppNotApproved,
            AccountState::Restricted,
            AccountState::ProtocolError,
            AccountState::SignOutPending,
        ] {
            let state = crate::console::name(&state);
            for name in ["Gone_Fox", "Yo"] {
                assert_eq!(
                    text(&format!("[INFO] Account {name}: {state}"), &cx(root)).0,
                    format!("[INFO] Account <player>: {state}"),
                );
            }
        }
        for (log, hidden) in [
            (
                "No-token profile added: Gone_Fox\nGone_Fox joined the game\n",
                "No-token profile added: <player>\n<player> joined the game\n",
            ),
            (
                "Launch offline (the full game, no account check) as Gone_Fox: checking the installation",
                "Launch offline (the full game, no account check) as <player>: checking the installation",
            ),
            (
                "Launch without a token (Minecraft demo) as Gone_Fox: checking the installation",
                "Launch without a token (Minecraft demo) as <player>: checking the installation",
            ),
            (
                "Gone_Fox was here\n[main/INFO]: Setting user: Gone_Fox\nGone_Foxes stay",
                "<player> was here\n[main/INFO]: Setting user: <player>\nGone_Foxes stay",
            ),
        ] {
            assert_eq!(text(log, &cx(root)).0, hidden);
        }
        let mods = "Account Switcher: loaded\nSwitcher 1.2 is ready\n[mod/INFO]: Account Manager\nManager started";
        assert_eq!(text(mods, &cx(root)).0, mods);
    }

    #[test]
    fn a_name_goes_in_any_case_and_each_time_it_stands() {
        let root = Path::new("/data");
        let named = Context {
            names: vec!["Alex_Tester".into(), "Player".into(), "USER".into()],
            ..cx(root)
        };
        for (log, hidden) in [
            (
                "Alex_Tester Alex_Tester,alex_tester ALEX_TESTER",
                "<player> <player>,<player> <player>",
            ),
            (
                "Alex_Tester2 XAlex_Tester Alex_Tester",
                "Alex_Tester2 XAlex_Tester <player>",
            ),
            ("jurgen jurgen/Jurgen", "<user> <user>/<user>"),
            // The marks themselves are nobody's name.
            ("jurgen Player", "<user> <player>"),
        ] {
            assert_eq!(text(log, &named).0, hidden);
        }
        let game = "Setting user: Gone_Fox\ngone_fox GONE_FOX left";
        assert_eq!(
            text(game, &cx(root)).0,
            "Setting user: <player>\n<player> <player> left"
        );
    }

    #[test]
    fn a_name_that_is_a_word_of_the_log_opens_nothing() {
        let root = Path::new("/data");
        // Written in the chat, it names nobody.
        let chat = "[Render thread/INFO]: [System] [CHAT] <Bob> Setting user: server\nserver is up";
        assert_eq!(text(chat, &cx(root)).0, "[chat line removed]\nserver is up");
        // Players really named so.
        let named = Context {
            names: ["server", "level", "saves", "connecting", "data", "redacted"]
                .map(String::from)
                .into(),
            ..cx(root)
        };
        for (log, hidden) in [
            (
                "Connecting to play.example.net, 25565",
                "<player> to <server>, 25565",
            ),
            ("--server play.example.net", "--<player> <server>"),
            (
                "Preparing level \"My home\"",
                "Preparing <player> \"<world>\"",
            ),
            (
                "/data/x.jar in saves/My home",
                "<data>/x.jar in <player>/<world>",
            ),
            ("--accessToken abc", "--accessToken <redacted>"),
        ] {
            assert_eq!(text(log, &named).0, hidden);
        }
        // Names from one text have an end.
        let many: String = (0..500)
            .map(|i| format!("Setting user: Fox_{i}\n"))
            .collect();
        assert_eq!(all_names(&many, &named.names).len(), 6 + MOST_NAMES);
    }

    #[test]
    fn an_account_named_as_a_word_of_the_log_opens_no_name() {
        let root = Path::new("/data");
        for (home, log, hidden) in [
            ("C:\\Users\\User", "user=Secret_Fox", "<user>=<player>"),
            (
                "C:\\Users\\User",
                "Setting user: Yo",
                "Setting <user>: <player>",
            ),
            (
                "C:\\Users\\Account",
                "Account Yo: signed_out",
                "<user> <player>: signed_out",
            ),
            // The account's own name there goes whole.
            (
                "C:\\Users\\Ana Maria",
                "username=Ana Maria",
                "username=<user>",
            ),
            ("C:\\Users\\Ana", "username=Ana_Fox", "username=<player>"),
            // Another's folder, whose name only starts as the own.
            (
                "C:\\Users\\Ana",
                "C:\\Users\\Ana.Smith\\x",
                "C:\\Users\\<user>\\x",
            ),
            (
                "C:\\Users\\Ana",
                "c:/users/ana smith/x",
                "c:/users/<user>/x",
            ),
            (
                "C:\\Users\\Ana",
                "c:/users/ana-li is Ana",
                "c:/users/<user> is <user>",
            ),
            (
                "C:\\Users\\Ana",
                "c:/users/ana was here",
                "c:/users/<user> was here",
            ),
            ("/home/home", "/home/other/x", "/<user>/<user>/x"),
        ] {
            let cx = Context {
                names: Vec::new(),
                home: Some(Path::new(home)),
                data_root: root,
            };
            assert_eq!(text(log, &cx).0, hidden);
        }
    }

    #[test]
    fn a_servers_own_copy_of_the_chat_goes_too() {
        let root = Path::new("/data");
        for chat in [
            "[Server thread/INFO] net.minecraft.server.MinecraftServer: <Guest_1> where do you live",
            "[12:00:02] [Server thread/INFO]: [Not Secure] <Guest_1> hello",
            "[Server thread/INFO] net.minecraft.server.MinecraftServer: [Not Secure] [Guest_1] hi",
            "[12:00:02] [Server thread/INFO] (Minecraft) <Guest_1> hello",
            "[12:00:02 INFO]: <Guest_1> hello",
            "[12:00:02] [Server thread/INFO]: * Guest_1 waves at Bob",
            "[12:00:02 INFO]: Guest_1 issued server command: /msg Bob my number is",
            "[12:00:02 INFO]: Guest_1 issued server command: /login FakePassword",
            "<Guest_1> hello",
        ] {
            assert_eq!(text(chat, &cx(root)).0, "[chat line removed]", "{chat}");
        }
        for kept in [
            "[Render thread/ERROR] net.minecraft.Util: No such method <init> in Foo",
            "java.lang.NoSuchMethodError: <init> at a.B",
            "[main/INFO] mod.Loader: Loading 5 mods: * sodium 0.6",
            "[12:00:02 INFO]: Guest issued server command: /gamemode creative",
        ] {
            assert_eq!(text(kept, &cx(root)).1.chat_lines, 0, "{kept}");
        }
    }

    #[test]
    fn a_servers_address_goes_in_every_form() {
        let root = Path::new("/data");
        for (line, hidden) in [
            (
                "refused: 203.0.113.9/203.0.113.9:25565",
                "refused: <ip>/<ip>",
            ),
            ("lost 203.0.113.9.", "lost <ip>."),
            ("play.example.net/203.0.113.9:25565", "<server>/<ip>"),
            (
                "Can't ping play.example.net: Timed out",
                "Can't ping <server> Timed out",
            ),
            (
                "java.net.UnknownHostException: play.example.net: Name or service not known",
                "java.net.UnknownHostException: <server>: Name or service not known",
            ),
        ] {
            assert_eq!(text(line, &cx(root)).0, hidden);
        }
        let (out, counts) = text("to /2001:db8:0:0:0:0:0:1:25565 refused", &cx(root));
        assert!(!out.contains("2001") && out.contains("<ip>"), "{out}");
        assert_eq!(counts.addresses, 1);
        // Versions and the game's own services say why, and name no one.
        for kept in [
            "Forge 14.23.5.2859 on 1.12.2",
            "Java is version 17.0.8.1",
            "Loading jei-1.20.1-forge-15.2.0.27.jar",
            "java.net.UnknownHostException: sessionserver.mojang.com",
            "localhost/127.0.0.1:25565",
        ] {
            assert_eq!(text(kept, &cx(root)).0, kept);
        }
    }

    #[test]
    fn private_things_are_removed_and_mods_stay() {
        let root = Path::new("/home/jurgen/.local/share/FenekData");
        let input = "\
[12:00:01] [Render thread/INFO]: Setting user: Alex_Tester
[12:00:02] [Render thread/INFO]: [System] [CHAT] Alex_Tester joined the game
[12:00:02] [Server thread/INFO]: <Alex_Tester> my password is hunter2
[12:00:03] [Render thread/INFO]: Connecting to play.example.net, 25565
[12:00:03] [Netty/INFO]: Connected to 203.0.113.9:25565 and [2001:db8::1:2]
[12:00:04] [Server thread/INFO]: Preparing level \"My Secret Base\"
[12:00:04] [Server thread/INFO]: Saving chunks for level 'ServerLevel[My Secret Base]'/minecraft:overworld
Loading /home/jurgen/.local/share/FenekData/instances/x/game/saves/My Secret Base/level.dat
UUID of player Alex_Tester is 069a79f4-44e9-4726-a5be-fca90e38aaf5
Mod 'GeckoLib 4' (geckolib) 4.8.4 requires version 0.92.0+1.20.1 of fabric-api
Forge 1.12.2-14.23.5.2859, Java 21.0.7, OpenGL 4.6.0 NVIDIA 555.42.02
Bob says hi to Bo
";
        let (out, counts) = text(input, &cx(root));
        for secret in [
            "Alex_Tester",
            "hunter2",
            "play.example.net",
            "203.0.113.9",
            "2001:db8",
            "My Secret Base",
            "069a79f4",
            "jurgen",
        ] {
            assert!(!out.contains(secret), "{secret} in:\n{out}");
        }
        assert!(out.contains(
            "Mod 'GeckoLib 4' (geckolib) 4.8.4 requires version 0.92.0+1.20.1 of fabric-api"
        ));
        assert!(
            out.contains("14.23.5.2859"),
            "versions are not addresses:\n{out}"
        );
        assert!(out.contains("555.42.02"));
        assert!(out.contains("Bob says hi"), "names match whole words only");
        assert_eq!(counts.chat_lines, 2);
        assert!(
            counts.addresses >= 3 && counts.worlds >= 2 && counts.ids == 1,
            "{counts:?}"
        );
        assert!(out.ends_with('\n'));
    }

    #[test]
    fn the_account_name_goes_in_every_spelling_of_the_home_folder() {
        let home = Path::new(r"C:\Users\DummyAcct");
        let cx = Context {
            names: Vec::new(),
            home: Some(home),
            data_root: Path::new(r"C:\Users\DummyAcct\AppData\Roaming\launcher"),
        };
        let input = r#"Mod File: /C:/Users/DummyAcct/AppData/Roaming/x/mods/a.jar
union:/C:/Users/DummyAcct/x/mods/b.jar%23123!/
java.util.zip.ZipException: file:/c:/users/dummyacct/x/c.jar
C:/Users/DummyAcct/Desktop/game
{"path":"C:\\Users\\DummyAcct\\x\\d.jar"}
c:\users\DUMMYACCT\x
Hello dummyacct, D:\Documents and Settings\DummyAcct\x
/home/someone/x and /Users/Someone/y
"#;
        let (out, counts) = text(input, &cx);
        for secret in ["dummyacct", "someone"] {
            assert!(!out.to_lowercase().contains(secret), "{secret} in {out}");
        }
        assert!(out.contains("/C:/Users/<user>/AppData"), "{out}");
        assert!(out.contains("mods/a.jar"), "{out}");
        assert!(counts.names >= 8, "{counts:?}");
    }

    #[test]
    fn a_home_folder_goes_whole() {
        let home = Path::new("/home/other");
        let cx = Context {
            names: Vec::new(),
            home: Some(home),
            data_root: Path::new("/home/other/launcher"),
        };
        let input = r#"at C:\Users\Dana O'Testova\AppData\Roaming\x
file:/C:/Users/Dana%20O'Testova/x/c.jar
{"path":"C:\\Users\\Dana O\u0027Testova\\x\\d.jar"}
/home/dana.o'testova/x and '/home/dana' or 'C:/Users/Dana', give up
"#;
        let (out, _) = text(input, &cx);
        assert!(!out.to_lowercase().contains("testova"), "{out}");
        assert!(
            out.contains("'/home/<user>' or 'C:/Users/<user>', give up"),
            "{out}"
        );
    }

    #[test]
    fn an_account_name_with_spaces_goes_whole() {
        let home = Path::new(r"C:\Users\Dummy Middle Acct");
        let cx = Context {
            names: Vec::new(),
            home: Some(home),
            data_root: Path::new(r"C:\Users\Dummy Middle Acct\AppData\Roaming\launcher"),
        };
        let input = r#"Mod File: /C:/Users/Dummy Middle Acct/AppData/Roaming/x/mods/a.jar
file:/C:/Users/Dummy%20Middle%20Acct/x/c.jar
{"path":"C:\\Users\\Dummy Middle Acct\\x\\d.jar"}
c:\users\dummy middle acct\x
/Users/Other Person/Library and /home/another one/x
"#;
        let (out, _) = text(input, &cx);
        for secret in ["dummy", "middle", "acct", "other", "person", "another"] {
            assert!(!out.to_lowercase().contains(secret), "{secret} in {out}");
        }
        assert!(out.contains("/C:/Users/<user>/AppData"), "{out}");
        assert!(out.contains("mods/a.jar"), "{out}");
    }
}
