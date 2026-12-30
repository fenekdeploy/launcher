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

/// The OS account's name, the last part of the home folder, as a whole word
/// in any letter case.
fn replace_account(line: &str, home: Option<&Path>, counts: &mut usize) -> String {
    // Split by hand: either separator, whatever system reads the path.
    let Some(name) = home
        .and_then(Path::to_str)
        .and_then(|h| h.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next())
        .filter(|n| n.chars().count() >= 3)
    else {
        return line.to_owned();
    };
    if !line.to_lowercase().contains(&name.to_lowercase()) {
        return line.to_owned();
    }
    let pattern = format!(r"(?i)(^|[^\pL\pN_]){}($|[^\pL\pN_])", regex::escape(name));
    let Ok(word) = Regex::new(&pattern) else {
        return line.to_owned();
    };
    let replaced = word.replace_all(line, "${1}<user>${2}");
    if replaced != line {
        *counts += 1;
    }
    replaced.into_owned()
}

fn valid_ipv4(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    parts.len() == 4
        && parts.iter().all(|p| p.parse::<u8>().is_ok())
        && !matches!(text, "0.0.0.0" | "127.0.0.1")
}

fn replace_words(line: &str, name: &str, counts: &mut usize) -> String {
    if name.len() < 3 || !line.contains(name) {
        return line.to_owned();
    }
    let pattern = format!(r"(^|[^A-Za-z0-9_]){}($|[^A-Za-z0-9_])", regex::escape(name));
    let Ok(word) = Regex::new(&pattern) else {
        return line.to_owned();
    };
    let replaced = word.replace_all(line, "${1}<player>${2}");
    if replaced != line {
        *counts += 1;
    }
    replaced.into_owned()
}

/// One line, already free of tokens and private paths.
fn line(text: &str, cx: &Context<'_>, counts: &mut Counts) -> String {
    if CHAT.is_match(text) {
        counts.chat_lines += 1;
        return "[chat line removed]".to_owned();
    }
    // The known account name first, whole (it may hold spaces), then any
    // other home folder.
    let mut out = replace_account(text, cx.home, &mut counts.names);
    if HOME.is_match(&out) {
        counts.names += 1;
        out = HOME.replace_all(&out, "${1}<user>").into_owned();
    }
    if PLAYER.is_match(&out) {
        counts.names += 1;
        out = PLAYER.replace_all(&out, "${1}<player>").into_owned();
    }
    for name in &cx.names {
        out = replace_words(&out, name, &mut counts.names);
    }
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
    out
}

/// A whole text: the export's redaction, then [`line`] per line.
pub fn text(text: &str, cx: &Context<'_>) -> (String, Counts) {
    let sanitized = crate::diagnostics::sanitize(text, cx.home, cx.data_root);
    let mut counts = Counts::default();
    let lines: Vec<String> = sanitized
        .lines()
        .map(|l| line(l, cx, &mut counts))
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

    fn cx(root: &Path) -> Context<'_> {
        Context {
            names: vec!["Alex_Tester".into(), "Bo".into()],
            home: Some(Path::new("/home/jurgen")),
            data_root: root,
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
