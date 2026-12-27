//! Log validation and secret scrubbing.
//!
//! Shared identically between the `crashlog.dev` server (`services/logs`) and the
//! browser WASM Zero-Upload preview (`shared/crash-analyze-wasm`).

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// The longest line kept, in characters; the rest is cut with a mark.
pub const MAX_LINE_CHARS: usize = 4000;
/// Lines looked at to decide whether the text is a log.
const SAMPLE_LINES: usize = 400;
/// At least this share of the sampled lines looks like a log's.
const LOG_SHARE_PERCENT: usize = 30;
/// The longest file name.
pub const MAX_NAME_CHARS: usize = 80;

/// Minimum redacted external URLs before checking spam-link density.
const SPAM_URL_MIN: u32 = 5;

/// Domains allowed to remain visible in scrubbed logs (official Minecraft, mod platforms,
/// loaders, Java/GPU vendors, code trackers, and Fenek ecosystem).
const ALLOWED_URL_DOMAINS: &[&str] = &[
    "minecraft.net",
    "mojang.com",
    "minecraftservices.com",
    "modrinth.com",
    "curseforge.com",
    "fabricmc.net",
    "quiltmc.org",
    "minecraftforge.net",
    "neoforged.net",
    "papermc.io",
    "spigotmc.org",
    "purpurmc.org",
    "velocitypowered.com",
    "spongepowered.org",
    "optifine.net",
    "irisshaders.dev",
    "caffeinemc.net",
    "github.com",
    "githubusercontent.com",
    "gitlab.com",
    "adoptium.net",
    "azul.com",
    "oracle.com",
    "java.com",
    "openjdk.org",
    "nvidia.com",
    "amd.com",
    "intel.com",
    "mesa3d.org",
    "khronos.org",
    "fenek.to",
    "crashlog.dev",
    "lapi.sh",
];

fn re(pattern: &str) -> Regex {
    Regex::new(pattern).expect("scrub pattern")
}

/// A line of a Minecraft client, dedicated server, launcher, or JVM fatal error log.
static LOG_LINE: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:\[?\d{2}:\d{2}:\d{2}",
        r"|\[\d{2}[A-Za-z]{3}\d{4} \d{2}:\d{2}:\d{2}",
        r"|\[?\d{4}-\d{2}-\d{2}[ T]\d{2}:\d{2}:\d{2}",
        r"|\s+at [\w$.<>/]+\(",
        r"|Caused by: ",
        r"|\s*-- .* --$",
        r"|---- Minecraft Crash Report ----",
        r"|# A fatal error has been detected",
        r"|#\s+(?:JRE version|Java VM|Problematic frame|EXCEPTION_|SIG[A-Z]+|Internal Error|Out of Memory)",
        r"|[CjJVv]\s+\[[^\]]+\]",
        r"|Native frames:",
        r"|Stack: \[",
        r"|\[(?:Server thread|main|Render thread|Worker-Main|Paper Watchdog|Spigot Watchdog)",
        r"|\s+- [\w.-]+ \S+$",
        r"|\s+\|",
        r"|\t[A-Z][\w ]+: )",
    ))
});

/// What Java prints when it can't start at all: no game line follows, so these two or
/// three lines are the whole log.
static JAVA_NOT_STARTED: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"^(?:Error occurred during initialization of (?:VM|boot layer)",
        r"|Error: (?:Could not create the Java Virtual Machine|A fatal exception has occurred|A JNI error has occurred|Could not find or load main class|Unable to access jarfile|Unable to initialize main class)",
        r"|Error opening zip file or JAR manifest missing",
        r"|(?:agent|JVMTI agent) library failed",
        r"|Invalid (?:initial|maximum) heap size",
        r"|Unrecognized (?:VM )?option",
        r"|Could not reserve enough space",
        r"|(?:# )?There is insufficient memory for the Java Runtime)",
    ))
});

/// At least one sampled line must carry a real Minecraft, loader, server, JVM, or launcher
/// signature so timestamp-prefixed spam cannot pass `looks_like_log`.
static LOG_ANCHOR: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r"(?i)(?:\b(?:minecraft|mojang|fabric|neoforge|minecraftforge|forge|quilt|papermc|paper|purpur|spigot|folia|velocity|bungeecord|modlauncher|mixin|lwjgl|opengl|openjdk|hotspot)\b",
        r"|---- Minecraft Crash Report ----",
        r"|# A fatal error has been detected",
        r"|#\s+(?:JRE version|Java VM|Problematic frame|EXCEPTION_|SIG[A-Z]+|Internal Error|Out of Memory)",
        r"|Caused by: ",
        r"|\bat [\w$.<>/]+\([^)]+\.java:\d+\)",
        r"|\b(?:java\.(?:lang|io|net|nio|util)|net\.minecraft|com\.mojang)\b",
        r"|\[(?:main|Render thread|Server thread|Worker-Main|Netty|Async Chat|Paper Watchdog|Spigot Watchdog)[^\]]*/(?:INFO|WARN|ERROR|FATAL|DEBUG)\]",
        r"|\[\d{2}:\d{2}:\d{2} (?:INFO|WARN|ERROR|FATAL)\]:",
        r"|^\d{2}:\d{2}:\d{2}\.\d{3} (?:launcher|game) )",
    ))
});

static URL_PATTERN: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)\b(?:https?://|www\.)[^\s<>"'\)\]]+"#));
static INVITE_SHORTENER: LazyLock<Regex> = LazyLock::new(|| {
    re(concat!(
        r#"(?i)\b(?:t\.me|telegram\.me|discord\.gg|discord\.com/invite|discordapp\.com/invite"#,
        r#"|bit\.ly|tinyurl\.com|cutt\.ly|clck\.ru|vk\.cc|rb\.gy|is\.gd|shorturl\.at)/[^\s<>"'\)\]]+"#,
    ))
});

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
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| re(r"[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9-]{1,63}(?:\.[A-Za-z0-9-]{1,63})+"));
static IPV4: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:\d{1,3}\.){3}\d{1,3}\b"));
/// What stands before a version's number: its word, a file's name (`forge-15.2.0.27`), or
/// the loaders' lists of mods.
static BEFORE_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)(?:\b(?:version|versions|build|java|jre|jdk|jvm|release)["']?[ :=@]{1,3}["'(]?|[A-Za-z0-9]-v?|^\s+- [a-z][a-z0-9_-]{1,63} |\.jar\s*\|[^|]{0,120}\|[^|]{0,80}\|)$"#,
    )
});
/// What stands after it: a build (`17.0.8.1+1`), a tag (`-beta`) or a file's ending.
static AFTER_VERSION: LazyLock<Regex> =
    LazyLock::new(|| re(r"^(?:\+[0-9A-Za-z]|-[A-Za-z]|\.(?:jar|zip|dll|so)\b)"));

/// Whether four numbers between `before` and `after` on a line are a version (Java
/// 17.0.8.1, JEI 15.2.0.27) and not an address. A port after them or a `/` right before
/// them is always an address's.
pub fn is_a_version(before: &str, after: &str) -> bool {
    let port = after
        .strip_prefix(':')
        .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    if port || before.ends_with('/') {
        return false;
    }
    let from = before.char_indices().rev().nth(319).map_or(0, |(at, _)| at);
    AFTER_VERSION.is_match(after) || BEFORE_VERSION.is_match(&before[from..])
}

/// What may be an IPv6 address, compressed at either end too (`::1234:5678`,
/// `2001:db8::`): its bounds and form are checked where it is replaced, since `\b` does
/// not stand between a space and a colon.
static IPV6: LazyLock<Regex> = LazyLock::new(|| re(r"(?i)(?:[0-9a-f]{0,4}:){2,7}[0-9a-f]{0,4}"));
/// Keys whose value is a credential, in `key=value`, `key: value` and JSON, in any
/// letter case and with `_` or not: `refresh_token`, `refreshToken`, `RpsTicket`.
const SECRET_KEYS: &str = concat!(
    r"(?:access[_-]?token|refresh[_-]?token|id[_-]?token|x[_-]?token|session[_-]?token|auth[_-]?token",
    r"|client[_-]?token|client[_-]?secret|rps[_-]?ticket|xbl[_-]?ticket|ticket|invite[_-]?code",
    r"|rcon[_-]?password|rcon\.password|secret[_-]?key|endpoint[_-]?key|api[_-]?key|private[_-]?key",
    r"|token|session|password|passwd|secret|auth)",
);
/// A quote, or one escaped as JSON inside a string (`\"`).
const QUOTE: &str = r#"(?:\\?["'])"#;
/// The value of a key that is not quoted: up to a space, quote or an escaped quote. A
/// `<`, `;`, `,` or `&` belongs to it (`token=abc<def`, `password=abc;def` is all
/// secret): hiding a little more is safer than leaving a tail. A value that already is
/// one of this scrubber's marks is left alone by `redact`.
const BARE_VALUE: &str = r#"((?:[^\s"'\\]|\\[^"'])+)"#;
/// A command line's credential flag (`--accessToken`, `-api-key`), with what follows it.
const SECRET_FLAG: &str = r"--?(?:access|refresh|session|client|auth|xuid|uuid|rcon|api)?[_-]?(?:token|key|secret|id|password)[ =:,]+";

static SECRET_ARG: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)({SECRET_FLAG}|\b{SECRET_KEYS}{QUOTE}?\s*[=:]\s*{QUOTE}?(?:Bearer\s+)?){BARE_VALUE}"#
    ))
});
/// A credential flag's or key's value in plain double quotes (`--accessToken "…"`,
/// `password = "a b"`, `{"password":"a\"b"}`): to the first quote that is not escaped,
/// spaces included.
static QUOTED_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)((?:{SECRET_FLAG}|\b{SECRET_KEYS}"?\s*[=:]\s*)")((?:[^"\\\r\n]|\\.)+)"#
    ))
});
/// The same in single quotes (`{'password': 'a b'}`, `--token 'abc'`).
static SINGLE_QUOTED_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)((?:{SECRET_FLAG}|\b{SECRET_KEYS}'?\s*[=:]\s*)')((?:[^'\\\r\n]|\\.)+)"#
    ))
});
/// A credential key's whole quoted value in JSON that is itself escaped inside a string
/// (`{\"password\":\"a b\"}`), whose value ends at the next escaped quote.
static JSON_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)(\\"{SECRET_KEYS}\\"\s*:\s*\\")((?:[^"\\]|\\[^"])+)"#
    ))
});
/// An `Authorization` header, whatever its scheme (`Bearer`, `Basic`, `Bot`, `Token`,
/// `Digest`, `XBL3.0 x=<hash>;<token>`): its whole value. Quoted (JSON, also escaped), to
/// the closing quote; as a plain header, to the end of the line.
static AUTH_HEADER: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)(\b(?:proxy-)?authorization{QUOTE}\s*[=:]\s*{QUOTE})((?:[^"'\r\n\\]|\\[^"'])+)"#
    ))
});
/// The same in plain JSON, whose value may hold escaped quotes (`Bearer a\"b`): to the
/// first quote that is not escaped.
static AUTH_HEADER_JSON: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)(\b(?:proxy-)?authorization"\s*:\s*")((?:[^"\\\r\n]|\\.)+)"#));
static AUTH_HEADER_PLAIN: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)(\b(?:proxy-)?authorization\s*[=:]\s*)([^\r\n]+)"));
/// A cookie header, whatever the cookies are called. Quoted (JSON, also escaped), to the
/// closing quote, like [`AUTH_HEADER`]; as a plain header, to the end of the line.
static COOKIE_HEADER_QUOTED: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)(\b(?:set-)?cookie2?{QUOTE}\s*[=:]\s*{QUOTE})((?:[^"'\r\n\\]|\\[^"'])+)"#
    ))
});
/// The same in plain JSON, whose value may hold escaped quotes (`a=\"secret\"`): to the
/// first quote that is not escaped.
static COOKIE_HEADER_JSON: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)(\b(?:set-)?cookie2?"\s*:\s*")((?:[^"\\\r\n]|\\.)+)"#));
/// A cookie header whose value is a JSON list of cookies (`"Set-Cookie":["a=1","b=2"]`,
/// also escaped): the whole list.
static COOKIE_HEADER_LIST: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)(\b(?:set-)?cookie2?\\?"\s*:\s*\[)([^\]\r\n]+)"#));
static COOKIE_HEADER: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)(\b(?:set-)?cookie2?\s*[=:]\s*)([^\r\n]+)"));
/// A bearer token anywhere, also URL-encoded (`Bearer%20…`).
static BEARER: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)\b(bearer(?:\s+|%20))[A-Za-z0-9._~+/=-]{8,}"));
/// Xbox identity anywhere: `XBL3.0 x=<user hash>;<token>`.
static XBL: LazyLock<Regex> = LazyLock::new(|| re(r#"(?i)\b(XBL3\.0(?:\s+|%20)x=)([^\s"'\\]+)"#));
/// Microsoft compact tickets (`d=EwA…`, `t=EwA…`).
static MS_TICKET: LazyLock<Regex> = LazyLock::new(|| re(r"\b([dt]=)EwA[A-Za-z0-9!*%._~+/=-]+"));
/// A Discord bot token's shape: id, time and signature, dot-separated.
static DISCORD_TOKEN: LazyLock<Regex> =
    LazyLock::new(|| re(r"\b[MNO][A-Za-z0-9_-]{23,27}\.[A-Za-z0-9_-]{6}\.[A-Za-z0-9_-]{27,40}\b"));
/// The OS account name as a Java property (`-Duser.name=…`).
static USER_NAME_PROP: LazyLock<Regex> =
    LazyLock::new(|| re(r#"(?i)((?:-D|\b)user\.name\s*[=:]\s*)("[^"]*"|[^\s,;"]+)"#));
static NICK: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(Setting user: |--username[ =,]+|\buser(?:name)?[=:] ?|Player name: )([A-Za-z0-9_]{1,16})")
});
static ACCOUNT_ARG: LazyLock<Regex> = LazyLock::new(|| re(r"(--(?:uuid|xuid)[ =,]+)([^\s,]+)"));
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
static QUERY_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(&format!(
        r#"(?i)([?&](?:[a-z_]*token|[a-z_]*key|sig|signature|code|{SECRET_KEYS})=)([^\s&#"']+)"#
    ))
});
/// A JWT's shape, wherever it starts (`%20eyJ…`, `=eyJ…`), with or without a signature.
static JWT: LazyLock<Regex> =
    LazyLock::new(|| re(r"eyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}(?:\.[A-Za-z0-9_-]*)?"));
static KEY_RUN: LazyLock<Regex> = LazyLock::new(|| re(r"\b[A-Za-z0-9+/_-]{48,}={0,2}"));
static HOME: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)([A-Z]:[\\/]+(?:Users|Documents and Settings)[\\/]+|/Users/|/home/|/storage/emulated/\d+/Android/data/)([^\\/:"'<>\r\n]+(?:(?:'|\\u0027)\w[^\\/:"'<>\r\n]*)*)"#,
    )
});
/// A UUID, with its dashes or without them (the game's own spelling).
static UUID: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(?i)\b[0-9a-f]{8}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{4}-?[0-9a-f]{12}\b")
});

/// Why a text gets no link.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    Empty,
    TooLarge,
    NotALog,
    BadName,
}

/// Counts of sensitive items redacted from a log (shown in browser Zero-Upload preview).
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScrubSummary {
    pub chat: u32,
    pub tokens: u32,
    pub emails: u32,
    pub ips: u32,
    pub homes: u32,
    pub nicks: u32,
    pub servers: u32,
    pub ids: u32,
    #[serde(default)]
    pub urls: u32,
}

impl ScrubSummary {
    pub fn total(&self) -> u32 {
        self.chat
            + self.tokens
            + self.emails
            + self.ips
            + self.homes
            + self.nicks
            + self.servers
            + self.ids
            + self.urls
    }
}

/// Whether the text is a Minecraft, server, launcher, or JVM error log.
pub fn looks_like_log(text: &str) -> bool {
    let mut seen = 0usize;
    let mut matched = 0usize;
    let mut anchored = false;
    let mut java_not_started = false;
    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(SAMPLE_LINES)
    {
        seen += 1;
        if JAVA_NOT_STARTED.is_match(line) {
            java_not_started = true;
            matched += 1;
        } else if LOG_LINE.is_match(line) {
            matched += 1;
        }
        if !anchored && LOG_ANCHOR.is_match(line) {
            anchored = true;
        }
    }
    let enough = if java_not_started {
        seen >= 2
    } else {
        seen >= 3 && anchored
    };
    enough && matched * 100 >= seen * LOG_SHARE_PERCENT
}

/// A file name as shown on the page: a plain name, no folders, no control or
/// direction characters.
pub fn file_name(name: &str) -> Result<String, Refused> {
    let name = name.trim();
    let ok = !name.is_empty()
        && name.chars().count() <= MAX_NAME_CHARS
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' '))
        && !name.starts_with('.');
    if ok {
        Ok(name.to_owned())
    } else {
        Err(Refused::BadName)
    }
}

fn ip_ok(text: &str) -> bool {
    text.split('.').all(|p| p.parse::<u8>().is_ok())
}

fn is_direction(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

fn split_trailing_punct(s: &str) -> (&str, &str) {
    let end = s
        .trim_end_matches(|c: char| {
            matches!(
                c,
                '.' | ',' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '\'' | '"'
            )
        })
        .len();
    (&s[..end], &s[end..])
}

fn is_allowed_host(raw_url: &str) -> bool {
    let bytes = raw_url.as_bytes();
    let rest = if bytes
        .get(..8)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"https://"))
    {
        &raw_url[8..]
    } else if bytes
        .get(..7)
        .is_some_and(|b| b.eq_ignore_ascii_case(b"http://"))
    {
        &raw_url[7..]
    } else {
        raw_url
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty()
        || authority.contains('@')
        || authority.contains('\\')
        || authority.starts_with('[')
    {
        return false;
    }
    let host = authority
        .split(':')
        .next()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if host.is_empty() {
        return false;
    }
    ALLOWED_URL_DOMAINS.iter().any(|&domain| {
        host == domain
            || host
                .strip_suffix(domain)
                .is_some_and(|prefix| prefix.ends_with('.'))
    })
}

/// Replaces every match of `pattern` with `with`, counting them in `count`.
///
/// A keyed value (capture 2) that already is one of this scrubber's marks stays as it is
/// and is not counted again.
fn redact(out: &mut String, pattern: &Regex, with: &str, count: &mut u32) {
    let mut found = 0usize;
    let replaced = pattern
        .replace_all(out, |c: &regex::Captures<'_>| {
            if c.get(2).is_some_and(|v| is_mark(v.as_str())) {
                return c[0].to_owned();
            }
            found += 1;
            let mut made = String::new();
            c.expand(with, &mut made);
            made
        })
        .into_owned();
    if found > 0 {
        *count = count.saturating_add(u32::try_from(found).unwrap_or(u32::MAX));
        *out = replaced;
    }
}

/// A long run that is a class or resource path (`net/minecraft/client/Main`), not a
/// key: more than two slashes, no `+` or `=` of base64, every folder a package's
/// lowercase word and the last part a name. Random base64 with slashes is not.
fn looks_like_a_path(run: &str) -> bool {
    let parts: Vec<&str> = run.split('/').collect();
    let Some((last, folders)) = parts.split_last() else {
        return false;
    };
    parts.len() > 3
        && !run.contains(['+', '='])
        && folders.iter().all(|f| {
            f.starts_with(|c: char| c.is_ascii_lowercase())
                && f.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-')
                })
        })
        && last.starts_with(|c: char| c.is_ascii_alphabetic())
}

/// The next query parameter in a bare value (`&v=2` of `token=abc&v=2`): where the
/// secret ends in a URL.
static NEXT_PARAMETER: LazyLock<Regex> = LazyLock::new(|| re(r"&[A-Za-z0-9_.-]+="));

/// [`SECRET_ARG`]'s values, hidden whole but for a URL's next parameter, which stays to
/// be read on its own.
fn hide_bare_values(out: &mut String, count: &mut u32) {
    if let Some(replaced) = without_bare_values(out, count) {
        *out = replaced;
    }
}

/// `text` with its bare values hidden; none when it holds none. What follows a value is
/// the rest of the same match, so it is read again from its own start.
fn without_bare_values(text: &str, count: &mut u32) -> Option<String> {
    let mut out = String::new();
    let mut rest = text;
    let mut found = false;
    while let Some(c) = SECRET_ARG.captures(rest) {
        let (Some(whole), Some(value)) = (c.get(0), c.get(2)) else {
            break;
        };
        let cut = NEXT_PARAMETER
            .find(value.as_str())
            .map_or(value.len(), |m| m.start());
        let hidden = &value.as_str()[..cut];
        out.push_str(&rest[..value.start()]);
        if cut == 0 || is_mark(hidden) {
            out.push_str(hidden);
        } else {
            found = true;
            *count = count.saturating_add(1);
            out.push_str("<hidden>");
        }
        debug_assert!(value.start() + cut > whole.start());
        rest = &rest[value.start() + cut..];
    }
    out.push_str(rest);
    found.then_some(out)
}

/// A mark this scrubber writes in place of what it hid (`<hidden>`, `<url>`, `<id>`).
fn is_mark(value: &str) -> bool {
    value.strip_prefix('<').is_some_and(|rest| {
        rest.strip_suffix('>').is_some_and(|name| {
            matches!(
                name,
                "hidden" | "token" | "url" | "ip" | "id" | "user" | "player" | "server" | "email"
            )
        })
    })
}

/// One line, scrubbed and cut to its bound, updating `summary`.
fn scrub_line(text: &str, summary: &mut ScrubSummary) -> String {
    if CHAT.is_match(text) {
        summary.chat = summary.chat.saturating_add(1);
        return "[chat line removed]".to_owned();
    }
    let mut out: String = text
        .chars()
        .filter(|&c| c == '\t' || !(c.is_control() || is_direction(c)))
        .collect();
    if URL_PATTERN.is_match(&out) {
        out = URL_PATTERN
            .replace_all(&out, |c: &regex::Captures<'_>| {
                let (url, trail) = split_trailing_punct(&c[0]);
                if is_allowed_host(url) {
                    c[0].to_owned()
                } else {
                    summary.urls = summary.urls.saturating_add(1);
                    format!("<url>{trail}")
                }
            })
            .into_owned();
    }
    if INVITE_SHORTENER.is_match(&out) {
        out = INVITE_SHORTENER
            .replace_all(&out, |c: &regex::Captures<'_>| {
                let (_, trail) = split_trailing_punct(&c[0]);
                summary.urls = summary.urls.saturating_add(1);
                format!("<url>{trail}")
            })
            .into_owned();
    }
    // Keyed values first, whole, then credentials by their shape anywhere.
    redact(
        &mut out,
        &AUTH_HEADER_JSON,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    redact(&mut out, &AUTH_HEADER, "${1}<hidden>", &mut summary.tokens);
    redact(
        &mut out,
        &AUTH_HEADER_PLAIN,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    redact(
        &mut out,
        &COOKIE_HEADER_LIST,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    redact(
        &mut out,
        &COOKIE_HEADER_JSON,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    redact(
        &mut out,
        &COOKIE_HEADER_QUOTED,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    redact(
        &mut out,
        &COOKIE_HEADER,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    redact(&mut out, &JSON_SECRET, "${1}<hidden>", &mut summary.tokens);
    redact(
        &mut out,
        &QUOTED_SECRET,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    redact(
        &mut out,
        &SINGLE_QUOTED_SECRET,
        "${1}<hidden>",
        &mut summary.tokens,
    );
    hide_bare_values(&mut out, &mut summary.tokens);
    redact(&mut out, &BEARER, "${1}<hidden>", &mut summary.tokens);
    redact(&mut out, &XBL, "${1}<hidden>", &mut summary.tokens);
    redact(&mut out, &MS_TICKET, "${1}<hidden>", &mut summary.tokens);
    redact(&mut out, &JWT, "<token>", &mut summary.tokens);
    redact(&mut out, &DISCORD_TOKEN, "<token>", &mut summary.tokens);
    redact(&mut out, &USER_NAME_PROP, "${1}<user>", &mut summary.homes);
    if QUERY_SECRET.is_match(&out) {
        summary.tokens = summary
            .tokens
            .saturating_add(QUERY_SECRET.find_iter(&out).count() as u32);
        out = QUERY_SECRET.replace_all(&out, "${1}<hidden>").into_owned();
    }
    if NICK.is_match(&out) {
        summary.nicks = summary
            .nicks
            .saturating_add(NICK.find_iter(&out).count() as u32);
        out = NICK.replace_all(&out, "${1}<player>").into_owned();
    }
    if ACCOUNT_ARG.is_match(&out) {
        summary.ids = summary
            .ids
            .saturating_add(ACCOUNT_ARG.find_iter(&out).count() as u32);
        out = ACCOUNT_ARG.replace_all(&out, "${1}<id>").into_owned();
    }
    if SERVER.is_match(&out) {
        summary.servers = summary
            .servers
            .saturating_add(SERVER.find_iter(&out).count() as u32);
        out = SERVER.replace_all(&out, "${1}<server>").into_owned();
    }
    if EMAIL.is_match(&out) {
        summary.emails = summary
            .emails
            .saturating_add(EMAIL.find_iter(&out).count() as u32);
        out = EMAIL.replace_all(&out, "<email>").into_owned();
    }
    if HOME.is_match(&out) {
        summary.homes = summary
            .homes
            .saturating_add(HOME.find_iter(&out).count() as u32);
        out = HOME.replace_all(&out, "${1}<user>").into_owned();
    }
    out = IPV4
        .replace_all(&out, |c: &regex::Captures<'_>| {
            let whole = c.get(0).map_or(0..0, |m| m.range());
            if ip_ok(&c[0])
                && !is_a_version(&out[..whole.start], &out[whole.end..])
                && !matches!(&c[0], "0.0.0.0" | "127.0.0.1")
            {
                summary.ips = summary.ips.saturating_add(1);
                "<ip>".to_owned()
            } else {
                c[0].to_owned()
            }
        })
        .into_owned();
    let text = out.clone();
    out = IPV6
        .replace_all(&text, |c: &regex::Captures<'_>| {
            let whole = c.get(0).map_or(0..0, |m| m.range());
            let free = |c: Option<char>| {
                !c.is_some_and(|c| c.is_ascii_alphanumeric() || matches!(c, ':' | '.' | '_'))
            };
            // Java 8 writes a port right after an address of all eight groups.
            let port = || {
                c[0].matches(':').count() == 7
                    && text[whole.end..].strip_prefix(':').is_some_and(|rest| {
                        let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
                        (1..=5).contains(&digits) && free(rest[digits..].chars().next())
                    })
            };
            if free(text[..whole.start].chars().next_back())
                && (free(text[whole.end..].chars().next()) || port())
                && c[0].parse::<std::net::Ipv6Addr>().is_ok()
                && !matches!(&c[0], "::" | "::1")
            {
                summary.ips = summary.ips.saturating_add(1);
                "<ip>".to_owned()
            } else {
                c[0].to_owned()
            }
        })
        .into_owned();
    for (pattern, kept) in [
        (&HOST_ERROR, "${1}<server>"),
        (&HOST_OF_IP, "<server>/<ip>"),
    ] {
        out = pattern
            .replace_all(&out, |c: &regex::Captures<'_>| {
                if is_allowed_host(&c[c.len() - 1]) {
                    return c[0].to_owned();
                }
                summary.servers = summary.servers.saturating_add(1);
                let mut hidden = String::new();
                c.expand(kept, &mut hidden);
                hidden
            })
            .into_owned();
    }
    if UUID.is_match(&out) {
        summary.ids = summary
            .ids
            .saturating_add(UUID.find_iter(&out).count() as u32);
        out = UUID.replace_all(&out, "<id>").into_owned();
    }
    out = KEY_RUN
        .replace_all(&out, |c: &regex::Captures<'_>| {
            if looks_like_a_path(&c[0]) {
                c[0].to_owned()
            } else {
                summary.tokens = summary.tokens.saturating_add(1);
                "<hidden>".to_owned()
            }
        })
        .into_owned();
    if out.chars().count() > MAX_LINE_CHARS {
        let cut: String = out.chars().take(MAX_LINE_CHARS).collect();
        out = format!("{cut} […]");
    }
    out
}

/// Scrubs any text (even short snippets) without requiring `looks_like_log`,
/// returning `(scrubbed, line_count, summary)`.
pub fn scrub_text(text: &str) -> (String, usize, ScrubSummary) {
    let mut out = String::with_capacity(text.len());
    let mut lines = 0usize;
    let mut summary = ScrubSummary::default();
    for l in text.lines() {
        out.push_str(&scrub_line(l, &mut summary));
        out.push('\n');
        lines += 1;
    }
    (out, lines, summary)
}

/// Checks size + log-likeness and scrubs the log, returning `(scrubbed, lines, summary)`.
pub fn prepare_with_summary(
    text: &str,
    max_bytes: usize,
) -> Result<(String, usize, ScrubSummary), Refused> {
    if text.trim().is_empty() {
        return Err(Refused::Empty);
    }
    if text.len() > max_bytes {
        return Err(Refused::TooLarge);
    }
    if !looks_like_log(text) {
        return Err(Refused::NotALog);
    }
    let (out, lines, summary) = scrub_text(text);
    if summary.urls >= SPAM_URL_MIN && (summary.urls as usize).saturating_mul(4) > lines {
        return Err(Refused::NotALog);
    }
    Ok((out, lines, summary))
}

/// Checks and scrubs a log, returning `(scrubbed, line_count)`.
pub fn prepare(text: &str, max_bytes: usize) -> Result<(String, usize), Refused> {
    let (out, lines, _) = prepare_with_summary(text, max_bytes)?;
    Ok((out, lines))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scrubbed line when the made-up credential or name survived it.
    fn leaks(line: &str, secret: &str) -> Option<String> {
        let (out, _, _) = scrub_text(line);
        out.contains(secret).then_some(out)
    }

    #[test]
    fn authorization_headers_lose_their_whole_value() {
        for (line, secret) in [
            (
                "Authorization: XBL3.0 x=1111222233334444;FakeXblTokenValue",
                "FakeXblTokenValue",
            ),
            (
                "Authorization: XBL3.0 x=1111222233334444;FakeXbl",
                "1111222233334444",
            ),
            (
                "Authorization: Basic ZmFrZXVzZXI6ZmFrZXB3",
                "ZmFrZXVzZXI6ZmFrZXB3",
            ),
            ("authorization: Bot FakeBotTokenAbc.def", "FakeBotTokenAbc"),
            ("Authorization: Token fake-api-token-1", "fake-api-token-1"),
            (
                r#"Authorization: Digest username="fakeuser", response="fakeresp""#,
                "fakeresp",
            ),
            (
                r#"{"Authorization":"Bearer fake-bearer-2"}"#,
                "fake-bearer-2",
            ),
            (
                r#"headers={\"Authorization\":\"Basic ZmFrZTpmYWtl\"}"#,
                "ZmFrZTpmYWtl",
            ),
        ] {
            assert_eq!(leaks(line, secret), None, "{line}");
        }
    }

    #[test]
    fn credential_shapes_go_wherever_they_stand() {
        for (line, secret) in [
            ("sent Bearer fakeBearerValue3 to host", "fakeBearerValue3"),
            ("XBL3.0 x=5555666677778888;FakeXblLoose", "FakeXblLoose"),
            ("cookie d=EwAFakeTicketValue!*%42 ok", "FakeTicketValue"),
            ("t=EwAAnotherFakeTicket.value", "AnotherFakeTicket"),
            (
                "Bearer%20eyJhbGciOiJub25lIn0.eyJzdWIiOiJmYWtlIn0.fakesig",
                "eyJzdWIiOiJmYWtlIn0",
            ),
            (
                "url?x=1%3DeyJhbGciOiJub25lIn0.eyJzdWIiOiJmYWtlIn0.",
                "eyJzdWIiOiJmYWtlIn0",
            ),
            (
                "jwt_eyJhbGciOiJub25lIn0.eyJzdWIiOiJmYWtlIn0",
                "eyJzdWIiOiJmYWtlIn0",
            ),
            (
                // In pieces, so the push protection of the repository does not read
                // the made-up token as a real one.
                concat!(
                    "token MTExMTExMTExMTExMTExMTExMTEx",
                    ".GaBcDe.",
                    "FakeDiscordSignaturePart0123"
                ),
                "FakeDiscordSignaturePart0123",
            ),
        ] {
            assert_eq!(leaks(line, secret), None, "{line}");
        }
    }

    #[test]
    fn credential_keys_in_any_spelling_and_escaped_json() {
        for (line, secret) in [
            ("refresh_token=fake-refresh-1", "fake-refresh-1"),
            (r#"{"refreshToken":"fake refresh 2"}"#, "refresh 2"),
            (r#"{"RpsTicket": "fake-rps-3"}"#, "fake-rps-3"),
            (r#"{"rconPassword":"fake-rcon-4"}"#, "fake-rcon-4"),
            ("rcon.password=fake-rcon-5", "fake-rcon-5"),
            ("--rconPassword fake-rcon-6", "fake-rcon-6"),
            (
                r#"body={\"accessToken\":\"fake-access-7\"}"#,
                "fake-access-7",
            ),
            (r#"body={\"password\":\"fake pass 8\"}"#, "pass 8"),
            (r#"{"inviteCode":"FakeInviteCode9"}"#, "FakeInviteCode9"),
            (r#"{'secretKey': 'fake-key-10'}"#, "fake-key-10"),
            ("client_secret: fake-client-11", "fake-client-11"),
        ] {
            assert_eq!(leaks(line, secret), None, "{line}");
        }
    }

    #[test]
    fn cookies_client_tokens_and_values_with_a_angle_bracket_are_hidden() {
        for (line, secret) in [
            (
                "Set-Cookie: JSESSIONID=FakeCookieValue1; Path=/; HttpOnly",
                "FakeCookieValue1",
            ),
            ("Cookie: a=fakeC7; b=fakeC8", "fakeC8"),
            (r#"{"Set-Cookie":"JSESSIONID=fakeC10"}"#, "fakeC10"),
            (r#"headers={\"cookie\":\"sid=fakeC11\"}"#, "fakeC11"),
            (
                r#"{"Set-Cookie":["JSESSIONID=fakeC12","b=fakeC13"]}"#,
                "fakeC13",
            ),
            (r#"{"Set-Cookie":["JSESSIONID=fakeC14"]}"#, "fakeC14"),
            (r#"headers={\"Set-Cookie\":[\"sid=fakeC15\"]}"#, "fakeC15"),
            (r#"{"Cookie":"a=\"x\"; sid=fakeC16"}"#, "fakeC16"),
            (r#"{"clientToken":"fake-client-2"}"#, "fake-client-2"),
            ("refresh_token=<fakeRefresh3", "fakeRefresh3"),
            ("token=fakeAbc4<fakeDef5", "fakeDef5"),
            ("session=fakeAbc6<fakeDef7 ok", "fakeDef7"),
            ("x-api-key: fakeKey8", "fakeKey8"),
            ("--access-token fakeArg9", "fakeArg9"),
        ] {
            assert_eq!(leaks(line, secret), None, "{line}");
        }
        // A mark written earlier is not hidden again, nor counted again.
        let (out, _, summary) = scrub_text("password=<hidden> and token=<url>");
        assert_eq!(out, "password=<hidden> and token=<url>\n");
        assert_eq!(summary.tokens, 0);
    }

    #[test]
    fn undashed_uuids_and_the_account_property_are_hidden() {
        for (line, secret) in [
            (
                "UUID of player is 0f1e2d3c4b5a69788796a5b4c3d2e1f0",
                "0f1e2d3c",
            ),
            ("profile 0F1E2D3C-4B5A-6978-8796-A5B4C3D2E1F0", "0F1E2D3C"),
            ("-Duser.name=FakeAccount -Xmx2G", "FakeAccount"),
            (r#"-Duser.name="Fake Account" -Xmx2G"#, "Fake Account"),
            ("user.name = FakeAccount2", "FakeAccount2"),
        ] {
            assert_eq!(leaks(line, secret), None, "{line}");
        }
        let (out, _, summary) = scrub_text("-Duser.name=FakeAccount -Xmx2G");
        assert_eq!(out, "-Duser.name=<user> -Xmx2G\n");
        assert_eq!(summary.homes, 1);
    }

    #[test]
    fn a_home_folder_goes_whole() {
        for line in [
            r"at C:\Users\Dana O'Testova\AppData\Roaming\x",
            "file:/C:/Users/Dana%20O'Testova/AppData/x",
            r"C:\\Users\\Dana O'Testova\\AppData",
            r"C:\\Users\\Dana O\u0027Testova\\AppData",
            "/home/dana.o'testova/.minecraft",
        ] {
            assert_eq!(leaks(line, "estova"), None, "{line}");
        }
        let quoted = scrub_text("cannot read '/home/dana' or 'C:/Users/Dana', give up").0;
        assert_eq!(
            quoted,
            "cannot read '/home/<user>' or 'C:/Users/<user>', give up\n"
        );
    }

    /// Values that ran past an older pattern's stop: `<`, `;`, `&`, `,`, quotes on a
    /// command line, escaped quotes in JSON, single-quoted values with a space, base64
    /// with slashes and IPv6 compressed at either end.
    #[test]
    fn a_version_of_four_numbers_is_no_address() {
        for line in [
            "Java is version 17.0.8.1, running on Linux",
            "java.version=17.0.8.1",
            "OpenJDK Runtime Environment (build 17.0.8.1+1)",
            "Loading jei-1.20.1-forge-15.2.0.27.jar",
            "\t- jei 15.2.0.27",
            "jei-1.20.1.jar |Just Enough Items |jei |15.2.0.27 |DONE",
        ] {
            let (out, _, summary) = scrub_text(line);
            assert_eq!((out, summary.total()), (format!("{line}\n"), 0));
        }
        for line in [
            "lost connection (203.0.113.9:25565)",
            "Connection from 203.0.113.9 - closed",
            "server 203.0.113.9",
            "on java 17 from 203.0.113.9",
            "  - server 203.0.113.9:25565",
            "Guest-203.0.113.9:4411",
            "Release 203.0.113.9:25565",
            "version /203.0.113.9",
        ] {
            assert_eq!(leaks(line, "203.0.113.9"), None, "{line}");
        }
    }

    #[test]
    fn a_second_secret_in_one_value_is_hidden_too() {
        for (line, secrets) in [
            (
                "Launch args: --accessToken FakeFirst1 --clientToken FakeSecond2 --width 854",
                ["FakeFirst1", "FakeSecond2"],
            ),
            (
                "https://example.org/a?client_secret=FakeQuery3&passwd=FakeQuery4",
                ["FakeQuery3", "FakeQuery4"],
            ),
        ] {
            for secret in secrets {
                assert_eq!(leaks(line, secret), None, "{line}");
            }
        }
    }

    #[test]
    fn a_servers_own_copy_of_the_chat_goes_too() {
        for chat in [
            "[Server thread/INFO] net.minecraft.server.MinecraftServer: <Guest_1> FakeChat",
            "[12:00:02] [Server thread/INFO]: [Not Secure] <Guest_1> FakeChat",
            "[Server thread/INFO] net.minecraft.server.MinecraftServer: [Not Secure] [Guest_1] FakeChat",
            "[12:00:02] [Server thread/INFO] (Minecraft) <Guest_1> FakeChat",
            "[12:00:02] [Server thread/INFO]: * Guest_1 waves FakeChat",
            "[12:00:02 INFO]: Guest_1 issued server command: /msg Bob FakeChat",
            "[12:00:02 INFO]: Guest_1 issued server command: /login FakeChat",
            "[12:00:02 INFO]: Guest_1 issued server command: /authme:reg FakeChat FakeChat",
        ] {
            assert_eq!(leaks(chat, "FakeChat"), None, "{chat}");
            assert_eq!(leaks(chat, "Guest_1"), None, "{chat}");
        }
        for kept in [
            "[Render thread/ERROR] net.minecraft.Util: No such method <init> in Foo",
            "java.lang.NoSuchMethodError: <init> at a.B",
        ] {
            assert_eq!(scrub_text(kept).2.total(), 0, "{kept}");
        }
    }

    #[test]
    fn a_servers_address_goes_in_every_form() {
        for (line, secret) in [
            ("refused: 203.0.113.9/203.0.113.9:25565", "203.0.113.9"),
            ("play.example.net/203.0.113.9:25565", "play.example"),
            ("Can't ping play.example.net: Timed out", "play.example"),
            (
                "java.net.UnknownHostException: play.example.net: Name or service not known",
                "play.example",
            ),
            (
                "java.net.UnknownHostException: \u{43f}\u{440}\u{438}\u{43c}\u{435}\u{440}.example",
                "\u{43f}\u{440}\u{438}\u{43c}\u{435}\u{440}",
            ),
            ("to /2001:db8:0:0:0:0:0:1:25565 refused", "2001:db8"),
        ] {
            assert_eq!(leaks(line, secret), None, "{line}");
        }
        let own = "java.net.UnknownHostException: sessionserver.mojang.com";
        assert_eq!(scrub_text(own).0, format!("{own}\n"));
    }

    #[test]
    fn tails_after_separators_quotes_and_compressed_addresses_are_hidden() {
        for (line, secret) in [
            ("Authorization XBL3.0 x=abc<FakeXblTail1", "FakeXblTail1"),
            ("XBL3.0 x=<hidden><FakeXblTail2", "FakeXblTail2"),
            ("-Duser.name=abc<FakeAccount3 -Xmx2G", "FakeAccount3"),
            ("password=abc;FakeSemi4", "FakeSemi4"),
            ("token=abc&FakeAmp5", "FakeAmp5"),
            ("secret=abc,FakeComma6", "FakeComma6"),
            (
                r#"Launch args: --accessToken "FakeQuotedCli7""#,
                "FakeQuotedCli7",
            ),
            (
                r#"Launch args: --accessToken "Fake Quoted 8" --x"#,
                "Quoted 8",
            ),
            ("--session-token 'FakeSingle9'", "FakeSingle9"),
            (r#"{"password":"abc\"FakeJsonTail10"}"#, "FakeJsonTail10"),
            (
                r#"{"Authorization":"Bearer abc\"FakeAuthTail11"}"#,
                "FakeAuthTail11",
            ),
            ("{'password': 'fake single 12'}", "single 12"),
            (r#"password = "fake spaced 13""#, "spaced 13"),
            (
                "raw_b64 AAAAbbbbCCCCdddd/EEEEffffGGGG/hhhhIIIIjjjj/KKKKllll1234MMMMnnnnOOOO=",
                "KKKKllll1234",
            ),
            (
                "raw_b64 Aa9bQ1zXcV7nM2kL/pO8iU4yT6rE3wQ0/aS5dF7gH9jK2lZ/xC4vB6nM8qW1eR3tY5uI7oP",
                "xC4vB6nM8qW1",
            ),
            ("peer ::1234:5678 and", "1234:5678"),
            ("peer 2001:db8:: failed", "2001:db8"),
            ("[2001:db8::42]:25565", "db8::42"),
        ] {
            assert_eq!(leaks(line, secret), None, "{line}");
        }
        // A class or resource path is not a key; a time, `::` and loopback are kept.
        for line in [
            "at net/minecraft/client/renderer/blockentity/BlockEntityRenderDispatcher.render",
            "assets/minecraft/textures/block/polished_blackstone_bricks_cracked.png",
            "[12:00:01] [Render thread/INFO]: Foo::bar called on ::1 and ::",
        ] {
            let (out, _, summary) = scrub_text(line);
            assert_eq!(out, format!("{line}\n"));
            assert_eq!(summary.total(), 0, "{line}");
        }
    }

    #[test]
    fn ordinary_log_text_stays() {
        for line in [
            "[12:00:01] [main/INFO]: Loading Minecraft 1.21.1 with Fabric Loader 0.16.9",
            "Basic shaders enabled",
            "Bot spawned at 10, 64, 10",
            "Mod 'GeckoLib 4' (geckolib) 4.8.4 requires version 0.92.0+1.20.1 of fabric-api",
            "exit code=1 state=ready",
            "[Render thread/INFO]: Backend library: LWJGL version 3.3.3",
        ] {
            let (out, _, summary) = scrub_text(line);
            assert_eq!(out, format!("{line}\n"));
            assert_eq!(summary.total(), 0, "{line}");
        }
    }

    #[test]
    fn a_secret_is_counted_once() {
        let (out, _, summary) =
            scrub_text(r#"{"accessToken":"eyJhbGciOiJub25lIn0.eyJzdWIiOiJmYWtlIn0.sig"}"#);
        assert_eq!(out, "{\"accessToken\":\"<hidden>\"}\n");
        assert_eq!(summary.tokens, 1);
        let (out, _, summary) = scrub_text("Authorization: Bearer fakeBearerValue4");
        assert_eq!(out, "Authorization: <hidden>\n");
        assert_eq!(summary.tokens, 1);
    }
}
