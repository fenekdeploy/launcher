//! "Something wrong? We can help" on the uninstaller's question: what the launcher
//! knows of its last game and sign-in, what VirusTotal says of its file, and what the
//! launcher is asked to open. Read strictly and decided as data, so it is tested on every
//! system; the launcher's side is `src-tauri/src/uninstall_help.rs`.

use serde_json::Value;

/// Asks the launcher for a [`Look`] (`uninstall_help::LOOK_ARG`).
pub const LOOK_ARG: &str = "--uninstall-look";
/// Starts the launcher at a [`Topic`] (`uninstall_help::HELP_ARG`).
pub const HELP_ARG: &str = "--help-with";
/// Asks Fenek what went wrong (`uninstall_ask::ASK_ARG`).
pub const ASK_ARG: &str = "--uninstall-ask";
/// The longest answer read.
pub const MAX_LOOK: usize = 8 * 1024;
/// A name longer than this is not the launcher's.
const MAX_WORD: usize = 80;

/// Where the launcher takes the player (`uninstall_help::TOPICS`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Topic {
    /// The crash window of the last game.
    Crash,
    /// The same, its fix pressed.
    CrashFix,
    /// "Smooth play" on, and the game.
    Smooth,
    Nick,
    Account,
    Code,
    Mods,
    Play,
    Skin,
    Fenek,
    FriendJoin,
    FriendMods,
    FriendInvite,
    /// Fenek's fixes of a crash, pressed in the crash window; the first two are
    /// about a mod, whose ID goes after the topic.
    DisableMod,
    UpdateMod,
    Memory,
    Java,
    Repair,
    Graphics,
    /// The last game once more.
    Again,
}

impl Topic {
    pub const ALL: [Topic; 20] = [
        Topic::Crash,
        Topic::CrashFix,
        Topic::Smooth,
        Topic::Nick,
        Topic::Account,
        Topic::Code,
        Topic::Mods,
        Topic::Play,
        Topic::Skin,
        Topic::Fenek,
        Topic::FriendJoin,
        Topic::FriendMods,
        Topic::FriendInvite,
        Topic::DisableMod,
        Topic::UpdateMod,
        Topic::Memory,
        Topic::Java,
        Topic::Repair,
        Topic::Graphics,
        Topic::Again,
    ];

    /// Whether a mod's ID goes after it.
    pub fn about_mod(self) -> bool {
        matches!(self, Topic::DisableMod | Topic::UpdateMod)
    }

    /// Its word on the launcher's command line.
    pub fn word(self) -> &'static str {
        match self {
            Topic::Crash => "crash",
            Topic::CrashFix => "crash-fix",
            Topic::Smooth => "smooth",
            Topic::Nick => "nick",
            Topic::Account => "account",
            Topic::Code => "code",
            Topic::Mods => "mods",
            Topic::Play => "play",
            Topic::Skin => "skin",
            Topic::Fenek => "fenek",
            Topic::FriendJoin => "friend-join",
            Topic::FriendMods => "friend-mods",
            Topic::FriendInvite => "friend-invite",
            Topic::DisableMod => "disable-mod",
            Topic::UpdateMod => "update-mod",
            Topic::Memory => "memory",
            Topic::Java => "java",
            Topic::Repair => "repair",
            Topic::Graphics => "graphics",
            Topic::Again => "again",
        }
    }
}

/// One press that mends the last game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cure {
    /// `about` lacks the mod `needs`.
    Add {
        about: String,
        needs: String,
    },
    Update(String),
    Disable(String),
    Memory,
    Java,
    Graphics,
    Repair,
}

/// The last game started on this computer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Game {
    pub name: String,
    pub version: String,
    /// The mod loader's name; empty without one.
    pub loader: String,
    /// When it started, in seconds since 1970.
    pub at: i64,
    pub crashed: bool,
    pub cure: Option<Cure>,
    pub fps: Option<u32>,
    /// "Smooth play" is on already.
    pub smooth: bool,
}

/// What the launcher answered.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    pub game: Option<Game>,
    /// The last sign-in found no Java Edition on the account.
    pub not_bought: bool,
}

/// The player's own words for Fenek, in characters (`uninstall_ask::MAX_WORDS`).
pub const MAX_WORDS: usize = 300;
/// The longest thing he says, in characters (`reports::help::MAX_CAUSE`).
const MAX_CAUSE: usize = 400;

/// What came of asking Fenek.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    Said(Said),
    /// He read it all and has nothing to say.
    Unseen,
    Offline,
    /// He could not be asked now: too many ask, or the launcher did not answer.
    Busy,
}

/// What Fenek says and the one thing to press.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub cause: String,
    pub button: Option<Topic>,
    /// The ID of the mod the button is about; empty for the others.
    pub about: String,
    /// The mod's name where the words hold it.
    pub name: String,
}

impl Reply {
    /// The question for the launcher's standard input.
    pub fn question(lang: &str, words: &str) -> String {
        serde_json::json!({ "lang": lang, "words": words }).to_string()
    }

    /// Reads the launcher's line; [`Reply::Busy`] for anything it does not write.
    pub fn read(text: &str) -> Self {
        let line = (text.len() <= MAX_LOOK).then(|| serde_json::from_str::<Value>(text.trim()));
        let Some(Ok(v)) = line else {
            return Self::Busy;
        };
        match v.get("outcome").and_then(Value::as_str) {
            Some("answer") => said(&v).map_or(Self::Unseen, Self::Said),
            Some("unseen") => Self::Unseen,
            Some("offline") => Self::Offline,
            _ => Self::Busy,
        }
    }
}

fn said(v: &Value) -> Option<Said> {
    let cause = v.get("cause")?.as_str()?.trim();
    let cause = cause.split_whitespace().collect::<Vec<_>>().join(" ");
    let fine = !cause.is_empty()
        && cause.chars().count() <= MAX_CAUSE
        && !cause.chars().any(char::is_control);
    if !fine {
        return None;
    }
    let about = named(v, "mod").filter(|id| is_mod_id(id));
    let button = v.get("button").and_then(Value::as_str);
    let button = button
        .and_then(|word| Topic::ALL.into_iter().find(|t| t.word() == word))
        // A fix of a mod with no mod to fix is none.
        .filter(|t| about.is_some() || !t.about_mod());
    Some(Said {
        name: named(v, "name")
            .filter(|n| cause.contains(n))
            .unwrap_or_default(),
        about: about
            .filter(|_| button.is_some_and(Topic::about_mod))
            .unwrap_or_default(),
        cause,
        button,
    })
}

/// A mod's ID as the launcher takes it back on its command line: never an argument of
/// its own.
fn is_mod_id(id: &str) -> bool {
    let plain = |b: u8| b.is_ascii_lowercase() || b.is_ascii_digit();
    id.len() <= 64
        && id.bytes().next().is_some_and(plain)
        && id.bytes().all(|b| plain(b) || b"_-.".contains(&b))
}

/// A crash older than this is no reason to open with it.
const RECENT: i64 = 14 * 86_400;

impl Look {
    /// Reads the launcher's line; nothing for anything it does not write.
    pub fn read(text: &str) -> Self {
        let Some(v) = (text.len() <= MAX_LOOK)
            .then(|| serde_json::from_str::<Value>(text.trim()).ok())
            .flatten()
        else {
            return Self::default();
        };
        Self {
            game: v.get("game").and_then(game),
            not_bought: v.get("signIn").and_then(Value::as_str) == Some("not_bought"),
        }
    }

    /// The fix of the last game's crash.
    pub fn cure(&self) -> Option<&Cure> {
        self.game.as_ref()?.cure.as_ref()
    }

    /// Whether the uninstaller opens with that fix: the game crashed lately.
    pub fn opens_with_cure(&self, now: i64) -> bool {
        let lately = |g: &Game| (0..=RECENT).contains(&(now - g.at));
        self.cure().is_some() && self.game.as_ref().is_some_and(lately)
    }

    /// Whether the last game crashed.
    pub fn crashed(&self) -> bool {
        self.game.as_ref().is_some_and(|g| g.crashed)
    }
}

fn word(v: &Value, key: &str) -> Option<String> {
    let text = v.get(key)?.as_str()?;
    let fine = text.chars().count() <= MAX_WORD && !text.chars().any(char::is_control);
    fine.then(|| text.trim().to_owned())
}

/// A word that says something.
fn named(v: &Value, key: &str) -> Option<String> {
    word(v, key).filter(|w| !w.is_empty())
}

fn game(v: &Value) -> Option<Game> {
    let flag = |key: &str| v.get(key).and_then(Value::as_bool).unwrap_or(false);
    let crashed = flag("crashed");
    Some(Game {
        name: named(v, "name")?,
        version: word(v, "version")?,
        loader: word(v, "loader")?,
        at: seconds(v.get("at")?.as_str()?)?,
        crashed,
        cure: v.get("cure").filter(|_| crashed).and_then(cure),
        fps: v
            .get("fps")
            .and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| (1..=2000).contains(n)),
        smooth: flag("smooth"),
    })
}

fn cure(v: &Value) -> Option<Cure> {
    Some(match v.get("kind")?.as_str()? {
        "add" => Cure::Add {
            about: named(v, "mod")?,
            needs: named(v, "needs")?,
        },
        "update" => Cure::Update(named(v, "mod")?),
        "disable" => Cure::Disable(named(v, "mod")?),
        "memory" => Cure::Memory,
        "java" => Cure::Java,
        "graphics" => Cure::Graphics,
        "repair" => Cure::Repair,
        _ => return None,
    })
}

/// "2026-12-28T06:15:45.123Z" in seconds since 1970.
fn seconds(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    let shape = b.len() >= 20
        && b.is_ascii()
        && [(4, b'-'), (7, b'-'), (10, b'T'), (13, b':'), (16, b':')]
            .iter()
            .all(|&(i, c)| b[i] == c)
        && text.ends_with('Z');
    let part = |from: usize, to: usize| -> Option<i64> {
        let digits = text.get(from..to)?;
        let plain = digits.bytes().all(|c| c.is_ascii_digit());
        plain.then(|| digits.parse().ok()).flatten()
    };
    if !shape {
        return None;
    }
    let (y, m, d) = (part(0, 4)?, part(5, 7)?, part(8, 10)?);
    let (h, min, s) = (part(11, 13)?, part(14, 16)?, part(17, 19)?);
    let real = (1970..=9999).contains(&y)
        && (1..=12).contains(&m)
        && (1..=31).contains(&d)
        && h < 24
        && min < 60
        && s <= 60;
    real.then(|| days(y, m, d) * 86_400 + h * 3600 + min * 60 + s)
}

/// Days from 1970-01-01 to a date (Howard Hinnant's `days_from_civil`).
pub fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

/// When something was, as this computer's clock and language say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum When {
    Today(String),
    Yesterday(String),
    /// Longer ago: the date.
    Date(String),
}

/// What VirusTotal said of the launcher's own file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Verdict {
    /// Antiviruses that found nothing, and those that did.
    pub clean: u32,
    pub flagged: u32,
    /// When it was read, in seconds since 1970.
    pub checked: i64,
}

/// From this many on it is no doubt any more: the ring is red.
pub const MANY: u32 = 10;
/// The most the list of files is read.
pub const MAX_LIST: usize = 256 * 1024;

/// The files of the mods service's list (`GET /v1/site/virustotal`); `None` for an answer
/// that is no such list, whatever its status said: another address is asked then.
pub fn scanned_files(list: &str) -> Option<Vec<Value>> {
    if list.len() > MAX_LIST {
        return None;
    }
    match serde_json::from_str::<Value>(list)
        .ok()?
        .get_mut("files")?
        .take()
    {
        Value::Array(files) => Some(files),
        _ => None,
    }
}

/// The verdict on the file with `sha256` among them; `None` for one VirusTotal has no
/// report of yet.
pub fn verdict(files: &[Value], sha256: &str) -> Option<Verdict> {
    let file = files
        .iter()
        .find(|f| f.get("sha256").and_then(Value::as_str) == Some(sha256))?;
    let count = |key: &str| {
        let n = file.get(key)?.as_u64()?;
        u32::try_from(n).ok().filter(|n| *n <= 500)
    };
    let found = Verdict {
        clean: count("clean")?,
        flagged: count("flagged")?,
        checked: file.get("checked")?.as_i64().filter(|n| *n > 0)?,
    };
    (found.clean > 0).then_some(found)
}

/// Where the file's own report is.
pub fn report_url(sha256: &str) -> String {
    format!("https://www.virustotal.com/gui/file/{sha256}")
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = r#"{"game":{"name":"Technic","version":"1.21.1","loader":"Fabric","at":"2026-12-28T06:15:45.123Z","crashed":true,"cure":{"kind":"add","mod":"Iris","needs":"Sodium"},"fps":24,"smooth":false},"signIn":"not_bought"}"#;

    #[test]
    fn reads_what_the_launcher_writes() {
        let look = Look::read(&format!("{LINE}\r\n"));
        let game = look.game.clone().unwrap();
        assert_eq!(
            game.cure,
            Some(Cure::Add {
                about: "Iris".into(),
                needs: "Sodium".into()
            })
        );
        assert_eq!(
            (game.fps, game.crashed, game.smooth),
            (Some(24), true, false)
        );
        assert_eq!(game.at, 1_798_438_545);
        assert!(look.not_bought);
        assert!(look.opens_with_cure(game.at + 3600));
        assert!(!look.opens_with_cure(game.at + 30 * 86_400));
        assert!(!look.opens_with_cure(game.at - 10));
        assert!(look.crashed() && !Look::default().crashed());
    }

    #[test]
    fn junk_says_nothing() {
        for text in ["", "null", "[]", "{", "{\"game\":7}", "Fenek Launcher 1.2"] {
            assert_eq!(Look::read(text), Look::default(), "{text}");
        }
        assert_eq!(
            Look::read(&format!("{}{LINE}", " ".repeat(MAX_LOOK))),
            Look::default()
        );
        for (from, to) in [
            ("Technic", "a\\u0007b"),
            ("\"Technic\"", "\"\""),
            ("2026-12-28T", "2026-13-28T"),
            ("2026-12-28T", "2026-12-28 "),
            ("2026-12-28T", "\\u0662026-12-2"),
        ] {
            assert_eq!(Look::read(&LINE.replace(from, to)).game, None, "{to}");
        }
        // A cure that names nothing, or is none we know, is no cure.
        for (from, to) in [
            ("Sodium", ""),
            ("\"add\"", "\"format\""),
            ("\"crashed\":true", "\"crashed\":false"),
        ] {
            let look = Look::read(&LINE.replace(from, to));
            assert!(look.game.is_some() && look.cure().is_none(), "{to}");
        }
        assert_eq!(
            Look::read(&LINE.replace("\"fps\":24", "\"fps\":-3"))
                .game
                .unwrap()
                .fps,
            None
        );
    }

    #[test]
    fn reads_what_fenek_said() {
        let said = r#"{"outcome":"answer","cause":"The mod Storm Weather crashes the game.","button":"disable-mod","mod":"storm_weather","name":"Storm Weather"}"#;
        let Reply::Said(s) = Reply::read(&format!("{said}\n")) else {
            panic!("an answer");
        };
        assert_eq!(s.button, Some(Topic::DisableMod));
        assert_eq!(
            (s.about.as_str(), s.name.as_str()),
            ("storm_weather", "Storm Weather")
        );
        // A mod's fix without a mod, and a place we do not know, leave the words alone.
        for (from, to) in [
            ("storm_weather", ""),
            ("storm_weather", "storm weather"),
            ("storm_weather", "--uninstall"),
            ("disable-mod", "erase"),
            ("disable-mod", ""),
        ] {
            let Reply::Said(s) = Reply::read(&said.replace(from, to)) else {
                panic!("{to}");
            };
            assert_eq!((s.button, s.about.as_str()), (None, ""), "{to}");
        }
        for (word, reply) in [
            ("unseen", Reply::Unseen),
            ("offline", Reply::Offline),
            ("busy", Reply::Busy),
        ] {
            assert_eq!(Reply::read(&format!(r#"{{"outcome":"{word}"}}"#)), reply);
        }
        let long = said.replace("The mod", &"x".repeat(MAX_CAUSE));
        let empty = said.replace("The mod Storm Weather crashes the game.", "");
        for nothing in [&long, &empty] {
            assert_eq!(Reply::read(nothing), Reply::Unseen, "{nothing}");
        }
        for junk in ["", "[]", "{}", "{\"outcome\":7}"] {
            assert_eq!(Reply::read(junk), Reply::Busy, "{junk}");
        }
    }

    #[test]
    fn the_question_is_json_whatever_was_typed() {
        let words = "it \"closes\" \\ at once\n\u{1f98a}";
        let asked = Reply::question("ru", words);
        let read: Value = serde_json::from_str(&asked).unwrap();
        assert_eq!(read["lang"], "ru");
        assert_eq!(read["words"], words);
    }

    #[test]
    fn days_count_from_1970() {
        assert_eq!(days(1970, 1, 1), 0);
        assert_eq!(days(2000, 3, 1), 11_017);
        assert_eq!(days(2024, 2, 29), 19_782);
    }

    #[test]
    fn a_verdict_is_of_this_file_only() {
        let (a, b) = ("a".repeat(64), "b".repeat(64));
        let list = format!(
            r#"{{"files":[{{"sha256":"{a}","clean":69,"flagged":1,"checked":1798000000}},{{"sha256":"{b}","clean":0,"flagged":0,"checked":1}}]}}"#
        );
        let read = |list: &str, sha256: &str| verdict(&scanned_files(list).unwrap(), sha256);
        assert_eq!(
            read(&list, &a),
            Some(Verdict {
                clean: 69,
                flagged: 1,
                checked: 1_798_000_000
            })
        );
        // No antivirus answered, or the file is not on the list: nothing is claimed.
        assert_eq!(read(&list, &b), None);
        assert_eq!(read(&list, &"c".repeat(64)), None);
        // An answer that is no list at all: the next address is asked.
        for junk in ["", "[]", "{}", "{\"files\":{}}", "<html>busy</html>"] {
            assert_eq!(scanned_files(junk), None);
        }
        let wrong = list.replace("\"flagged\":1", "\"flagged\":-1");
        assert_eq!(read(&wrong, &a), None);
    }

    /// The launcher knows every word it is asked with.
    #[test]
    fn the_launcher_knows_the_topics() {
        let source = include_str!("../../../src-tauri/src/uninstall_help.rs");
        for arg in [LOOK_ARG, HELP_ARG] {
            assert!(source.contains(&format!("\"{arg}\"")), "{arg}");
        }
        let ask = include_str!("../../../src-tauri/src/uninstall_ask.rs");
        assert!(ask.contains(&format!("\"{ASK_ARG}\"")));
        for topic in Topic::ALL {
            assert!(
                source.contains(&format!("\"{}\"", topic.word())),
                "{topic:?}"
            );
        }
    }
}
