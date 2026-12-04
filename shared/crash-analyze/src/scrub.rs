//! Log validation and 12-pattern secret scrubbing.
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

static CHAT: LazyLock<Regex> =
    LazyLock::new(|| re(r"\[CHAT\]|\]: <[A-Za-z0-9_]{1,16}> |^<[A-Za-z0-9_]{1,16}> "));
static EMAIL: LazyLock<Regex> =
    LazyLock::new(|| re(r"[A-Za-z0-9._%+-]{1,64}@[A-Za-z0-9-]{1,63}(?:\.[A-Za-z0-9-]{1,63})+"));
static IPV4: LazyLock<Regex> = LazyLock::new(|| re(r"\b(?:\d{1,3}\.){3}\d{1,3}\b"));
static IPV6: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(?i)\b(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}\b|\b(?:[0-9a-f]{1,4}:){1,6}:(?:[0-9a-f]{1,4}(?::[0-9a-f]{1,4}){0,5})?\b",
    )
});
static SECRET_ARG: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)(--?(?:access|session|client|auth|xuid|uuid)?[_-]?(?:token|key|secret|id|password)[ =:,]+|\b(?:access_?token|session|password|passwd|secret|api_?key|auth(?:orization)?)["']?\s*[=:]\s*["']?(?:Bearer\s+)?)([^\s"',;&]+)"#,
    )
});
static NICK: LazyLock<Regex> = LazyLock::new(|| {
    re(r"(Setting user: |--username[ =,]+|\buser(?:name)?[=:] ?|Player name: )([A-Za-z0-9_]{1,16})")
});
static ACCOUNT_ARG: LazyLock<Regex> = LazyLock::new(|| re(r"(--(?:uuid|xuid)[ =,]+)([^\s,]+)"));
static SERVER: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r"(Connecting to |--server[ =,]+|--quickPlayMultiplayer[ =,]+|Joining server |Server address: )([^\s,]+)",
    )
});
static QUERY_SECRET: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)([?&](?:[a-z_]*token|[a-z_]*key|secret|sig|signature|auth|code|session|password)=)([^\s&#"']+)"#,
    )
});
static JWT: LazyLock<Regex> =
    LazyLock::new(|| re(r"\beyJ[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}"));
static KEY_RUN: LazyLock<Regex> = LazyLock::new(|| re(r"\b[A-Za-z0-9+/_-]{48,}={0,2}"));
static HOME: LazyLock<Regex> = LazyLock::new(|| {
    re(
        r#"(?i)([A-Z]:[\\/]+(?:Users|Documents and Settings)[\\/]+|/Users/|/home/|/storage/emulated/\d+/Android/data/)([^\\/:"'<>\r\n]+)"#,
    )
});
static UUID: LazyLock<Regex> =
    LazyLock::new(|| re(r"(?i)\b[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}\b"));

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
    for line in text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(SAMPLE_LINES)
    {
        seen += 1;
        if LOG_LINE.is_match(line) {
            matched += 1;
        }
        if !anchored && LOG_ANCHOR.is_match(line) {
            anchored = true;
        }
    }
    seen >= 3 && anchored && matched * 100 >= seen * LOG_SHARE_PERCENT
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
    if JWT.is_match(&out) {
        summary.tokens = summary
            .tokens
            .saturating_add(JWT.find_iter(&out).count() as u32);
        out = JWT.replace_all(&out, "<token>").into_owned();
    }
    if SECRET_ARG.is_match(&out) {
        summary.tokens = summary
            .tokens
            .saturating_add(SECRET_ARG.find_iter(&out).count() as u32);
        out = SECRET_ARG.replace_all(&out, "${1}<hidden>").into_owned();
    }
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
            if ip_ok(&c[0]) && !matches!(&c[0], "0.0.0.0" | "127.0.0.1") {
                summary.ips = summary.ips.saturating_add(1);
                "<ip>".to_owned()
            } else {
                c[0].to_owned()
            }
        })
        .into_owned();
    out = IPV6
        .replace_all(&out, |c: &regex::Captures<'_>| {
            if c[0].parse::<std::net::Ipv6Addr>().is_ok() && &c[0] != "::1" {
                summary.ips = summary.ips.saturating_add(1);
                "<ip>".to_owned()
            } else {
                c[0].to_owned()
            }
        })
        .into_owned();
    if UUID.is_match(&out) {
        summary.ids = summary
            .ids
            .saturating_add(UUID.find_iter(&out).count() as u32);
        out = UUID.replace_all(&out, "<id>").into_owned();
    }
    out = KEY_RUN
        .replace_all(&out, |c: &regex::Captures<'_>| {
            if c[0].contains('/') && c[0].matches('/').count() > 2 {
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
