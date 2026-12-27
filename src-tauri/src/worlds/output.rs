//! Reading the server's console output (PLAN W3, ADAPTATION A3).
//!
//! Lines are classified as they arrive and then dropped: the launcher keeps no
//! server log of its own, so chat and nicks are not stored by default. Only
//! the server thread's own messages count; a chat line starts with `<name>`,
//! `/say` with `[name]` and `/me` with `* name`, so a player cannot type a line
//! that is read as an event.

use super::identity::Nick;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// `Done (1.234s)! For help, type "help"` (`… or "?"` before 1.13).
    Ready,
    /// The port was taken between choosing and binding it.
    BindFailed,
    /// The server refused to start without `eula=true`.
    EulaRequired,
    /// `Name[/127.0.0.1:port] logged in with entity id …`.
    Joined { nick: Nick, local_port: u16 },
    /// A login from another loopback address (`127.0.0.2`, `::1`): never this
    /// launcher's bridge or the owner's game, which connect from `127.0.0.1`, so
    /// another user's program.
    Stranger { nick: Nick },
    /// `Name lost connection: …`.
    Left { nick: Nick },
    /// `Saved the game` (`Saved the world` before 1.13, `System chat: Saved
    /// the game` since 26.x): `save-all` finished.
    Saved,
    /// `Automatic saving is now disabled` or `Saving is already turned off`
    /// (`Turned off world auto-saving` before 1.13): `save-off` took effect.
    SavesOff,
    /// `Can't keep up! Is the server overloaded? Running …ms or … ticks behind`.
    Behind,
    /// `Name has made the advancement [Title]`, `… has reached the goal […]` or
    /// `… has completed the challenge […]` (1.12 on; `System chat: …` since
    /// 26.x). The title is as the server wrote it, in its language.
    Advancement {
        nick: Nick,
        kind: AdvancementKind,
        title: String,
    },
}

/// Which of the game's three advancement messages a line was.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdvancementKind {
    Advancement,
    Goal,
    Challenge,
}

impl AdvancementKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Advancement => "advancement",
            Self::Goal => "goal",
            Self::Challenge => "challenge",
        }
    }
}

/// Longest advancement title read, in characters.
const TITLE_MAX: usize = 200;

/// The advancement a server message tells of, if it is one.
fn advancement(message: &str) -> Option<Event> {
    let message = message.strip_prefix("System chat: ").unwrap_or(message);
    let (name, kind, rest) = [
        (" has made the advancement [", AdvancementKind::Advancement),
        (" has reached the goal [", AdvancementKind::Goal),
        (" has completed the challenge [", AdvancementKind::Challenge),
    ]
    .into_iter()
    .find_map(|(words, kind)| {
        let (name, rest) = message.split_once(words)?;
        Some((name, kind, rest))
    })?;
    let nick = Nick::parse(name).ok()?;
    let title: String = rest
        .strip_suffix(']')?
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let title = title.trim();
    if title.is_empty() || title.chars().count() > TITLE_MAX {
        return None;
    }
    Some(Event::Advancement {
        nick,
        kind,
        title: title.to_owned(),
    })
}

/// The message of a line from the server's main thread, after its prefix
/// `[hh:mm:ss] [Server thread/LEVEL]: `, or Forge's and NeoForge's
/// `[hh:mm:ss] [Server thread/LEVEL] [minecraft/DedicatedServer]: `.
fn server_message(line: &str) -> Option<&str> {
    let rest = line.strip_prefix('[')?;
    let (_, rest) = rest.split_once("] [")?;
    let (thread, rest) = rest.split_once(']')?;
    let message = match rest.strip_prefix(": ") {
        Some(message) => message,
        None => {
            let (logger, message) = rest.strip_prefix(" [")?.split_once(']')?;
            if logger.is_empty() || logger.contains('[') {
                return None;
            }
            message.strip_prefix(": ")?
        }
    };
    let (thread, _level) = thread.rsplit_once('/')?;
    (thread == "Server thread" || thread == "main").then_some(message)
}

/// The ms of `Running …ms or … ticks behind` in a server's message.
fn behind_in(message: &str) -> Option<u64> {
    let rest = message.strip_prefix("Can't keep up! Is the server overloaded? Running ")?;
    let (ms, ticks) = rest.split_once("ms or ")?;
    ticks.strip_suffix(" ticks behind")?;
    (!ms.is_empty() && ms.len() <= 12 && ms.bytes().all(|b| b.is_ascii_digit()))
        .then(|| ms.parse().ok())
        .flatten()
}

/// How far the server of a log line fell behind (ms), for "Smooth play": the
/// game's own integrated server logs it as a dedicated one does, and a player's chat
/// cannot fake it.
pub fn behind_ms(line: &str) -> Option<u64> {
    behind_in(server_message(line)?)
}

pub fn classify(line: &str) -> Option<Event> {
    let message = server_message(line)?;
    if message.starts_with("Done (")
        && (message.ends_with(r#"For help, type "help""#)
            || message.ends_with(r#"For help, type "help" or "?""#))
    {
        return Some(Event::Ready);
    }
    if message.starts_with("**** FAILED TO BIND TO PORT!") {
        return Some(Event::BindFailed);
    }
    if message.starts_with("You need to agree to the EULA") {
        return Some(Event::EulaRequired);
    }
    if let Some((name, rest)) = message.split_once("[/")
        && let Some((address, tail)) = rest.split_once("] logged in with entity id ")
        && tail.bytes().next().is_some_and(|b| b.is_ascii_digit())
    {
        let nick = Nick::parse(name).ok()?;
        let (host, port) = address.rsplit_once(':')?;
        if host != "127.0.0.1" {
            return Some(Event::Stranger { nick });
        }
        let local_port = port.parse().ok()?;
        return Some(Event::Joined { nick, local_port });
    }
    // 26.x logs the server's own chat to its operators as `System chat: …`.
    if matches!(
        message,
        "Saved the game" | "Saved the world" | "System chat: Saved the game"
    ) {
        return Some(Event::Saved);
    }
    if matches!(
        message.strip_prefix("System chat: ").unwrap_or(message),
        "Automatic saving is now disabled"
            | "Saving is already turned off"
            | "Turned off world auto-saving"
    ) {
        return Some(Event::SavesOff);
    }
    if behind_in(message).is_some() {
        return Some(Event::Behind);
    }
    if let Some(made) = advancement(message) {
        return Some(made);
    }
    if let Some((name, _)) = message.split_once(" lost connection: ") {
        return Some(Event::Left {
            nick: Nick::parse(name).ok()?,
        });
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nick(name: &str) -> Nick {
        Nick::parse(name).unwrap()
    }

    #[test]
    fn server_events() {
        assert_eq!(
            classify(r#"[19:20:01] [Server thread/INFO]: Done (4.512s)! For help, type "help""#),
            Some(Event::Ready)
        );
        assert_eq!(
            classify(
                r#"[19:20:01] [Server thread/INFO]: Done (2.093s)! For help, type "help" or "?""#
            ),
            Some(Event::Ready)
        );
        assert_eq!(
            classify(
                "[19:21:00] [Server thread/INFO]: Notch lost connection: TextComponent{text='Disconnected', siblings=[], style=Style{}}"
            ),
            Some(Event::Left {
                nick: nick("Notch")
            })
        );
        assert_eq!(
            classify("[19:20:01] [Server thread/WARN]: **** FAILED TO BIND TO PORT!"),
            Some(Event::BindFailed)
        );
        assert_eq!(
            classify(
                "[19:20:01] [main/INFO]: You need to agree to the EULA in order to run the server. Go to eula.txt for more info."
            ),
            Some(Event::EulaRequired)
        );
        assert_eq!(
            classify(
                "[19:21:00] [Server thread/INFO]: Notch[/127.0.0.1:52344] logged in with entity id 112 at (8.5, 64.0, 8.5)"
            ),
            Some(Event::Joined {
                nick: nick("Notch"),
                local_port: 52344
            })
        );
        for from in [
            "127.0.0.2",
            "127.255.255.254",
            "0:0:0:0:0:0:0:1",
            "[0:0:0:0:0:0:0:1]",
        ] {
            assert_eq!(
                classify(&format!(
                    "[19:21:00] [Server thread/INFO]: Notch[/{from}:52344] logged in with entity id 112 at (8.5, 64.0, 8.5)"
                )),
                Some(Event::Stranger {
                    nick: nick("Notch")
                }),
                "{from}"
            );
        }
        assert_eq!(
            classify("[19:25:00] [Server thread/INFO]: Notch lost connection: Disconnected"),
            Some(Event::Left {
                nick: nick("Notch")
            })
        );
    }

    #[test]
    fn a_finished_save_is_told_and_a_player_cannot_fake_it() {
        assert_eq!(
            classify("[03:00:00] [Server thread/INFO]: Saved the game"),
            Some(Event::Saved)
        );
        assert_eq!(
            classify("[03:00:00] [Server thread/INFO]: Saved the world"),
            Some(Event::Saved)
        );
        assert_eq!(
            classify("[03:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Saved the game"),
            Some(Event::Saved)
        );
        assert_eq!(
            classify("[06:41:52] [Server thread/INFO]: System chat: Saved the game"),
            Some(Event::Saved)
        );
        assert_eq!(
            classify("[03:00:00] [Server thread/INFO]: Automatic saving is now disabled"),
            Some(Event::SavesOff)
        );
        assert_eq!(
            classify("[06:41:52] [Server thread/INFO]: System chat: Saving is already turned off"),
            Some(Event::SavesOff)
        );
        for line in [
            "[03:00:00] [Server thread/INFO]: <Notch> System chat: Saved the game",
            "[03:00:00] [Server thread/INFO]: [Not Secure] <Notch> Saved the game",
            "[03:00:00] [Server thread/INFO]: System chat: Saving the game (this may take a moment!)",
            "[03:00:00] [Server thread/INFO]: <Notch> Saved the game",
            "[03:00:00] [Server thread/INFO]: [Notch] Saved the game",
            "[03:00:00] [Server thread/INFO]: * Notch Saved the game",
            "[03:00:00] [Server thread/INFO]: Saving the game (this may take a moment!)",
            "[03:00:00] [Async Chat Thread - #0/INFO]: Saved the game",
        ] {
            assert_eq!(classify(line), None, "{line}");
        }
    }

    #[test]
    fn falling_behind_is_told_and_a_player_cannot_fake_it() {
        assert_eq!(
            classify(
                "[12:00:02] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running 8123ms or 162 ticks behind"
            ),
            Some(Event::Behind)
        );
        assert_eq!(
            classify(
                "[12:00:02] [Server thread/WARN]: <Notch> Can't keep up! Is the server overloaded? Running 8123ms or 162 ticks behind"
            ),
            None
        );
        assert_eq!(
            behind_ms(
                "[12:00:02] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running 2034ms or 40 ticks behind"
            ),
            Some(2034)
        );
        for line in [
            "[12:00:02] [Render thread/WARN]: Can't keep up! Is the server overloaded? Running 2034ms or 40 ticks behind",
            "[12:00:02] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running -5ms or 40 ticks behind",
            "[12:00:02] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running ms or 40 ticks behind",
            "[12:00:02] [Server thread/WARN]: Can't keep up! Is the server overloaded? Running 99999999999999ms or 1 ticks behind",
        ] {
            assert_eq!(behind_ms(line), None, "{line}");
        }
    }

    #[test]
    fn forge_lines_name_their_logger() {
        assert_eq!(
            classify(
                r#"[18:21:07] [Server thread/INFO] [minecraft/DedicatedServer]: Done (3.906s)! For help, type "help""#
            ),
            Some(Event::Ready)
        );
        assert_eq!(
            classify(
                "[18:21:09] [Server thread/INFO] [minecraft/PlayerList]: Notch[/127.0.0.1:52344] logged in with entity id 112 at (8.5, 64.0, 8.5)"
            ),
            Some(Event::Joined {
                nick: nick("Notch"),
                local_port: 52344
            })
        );
        for line in [
            r#"[18:21:09] [Server thread/INFO] [minecraft/MinecraftServer]: <Mallory> Done (1s)! For help, type "help""#,
            r#"[18:21:09] [Server thread/INFO] [minecraft/MinecraftServer]: [Mallory] ]: Done (1s)! For help, type "help""#,
            r#"[18:21:09] [Server thread/INFO] []: Done (1s)! For help, type "help""#,
            r#"[18:21:09] [Server thread/INFO] [a [b]: Done (1s)! For help, type "help""#,
            r#"[18:21:09] [Server thread/INFO] [minecraft/DedicatedServer] Done (1s)! For help, type "help""#,
            r#"[18:21:09] [Worker-Main-3/INFO] [minecraft/DedicatedServer]: Done (1s)! For help, type "help""#,
        ] {
            assert_eq!(classify(line), None, "{line}");
        }
    }

    #[test]
    fn advancements_are_told_and_a_player_cannot_fake_them() {
        let made = |nick_: &str, kind, title: &str| {
            Some(Event::Advancement {
                nick: nick(nick_),
                kind,
                title: title.to_owned(),
            })
        };
        assert_eq!(
            classify("[10:00:00] [Server thread/INFO]: Notch has made the advancement [Diamonds!]"),
            made("Notch", AdvancementKind::Advancement, "Diamonds!")
        );
        assert_eq!(
            classify(
                "[10:00:00] [Server thread/INFO]: System chat: Tim_B has reached the goal [Sky's the Limit]"
            ),
            made("Tim_B", AdvancementKind::Goal, "Sky's the Limit")
        );
        assert_eq!(
            classify(
                "[10:00:00] [Server thread/INFO] [minecraft/DedicatedServer]: Kira has completed the challenge [How Did We Get Here? [x]]"
            ),
            made(
                "Kira",
                AdvancementKind::Challenge,
                "How Did We Get Here? [x]"
            )
        );
        for line in [
            "[10:00:00] [Server thread/INFO]: <Mallory> Notch has made the advancement [Diamonds!]",
            "[10:00:00] [Server thread/INFO]: [Not Secure] <Mallory> Notch has made the advancement [X]",
            "[10:00:00] [Server thread/INFO]: [Mallory] Notch has made the advancement [X]",
            "[10:00:00] [Server thread/INFO]: * Mallory has made the advancement [X]",
            "[10:00:00] [Server thread/INFO]: Not A Nick has made the advancement [X]",
            "[10:00:00] [Server thread/INFO]: Notch has made the advancement [X] and more",
            "[10:00:00] [Server thread/INFO]: Notch has made the advancement []",
            "[10:00:00] [Async Chat Thread - #0/INFO]: Notch has made the advancement [X]",
            "Notch has made the advancement [X]",
        ] {
            assert_eq!(classify(line), None, "{line}");
        }
        let long = format!(
            "[10:00:00] [Server thread/INFO]: Notch has made the advancement [{}]",
            "x".repeat(201)
        );
        assert_eq!(classify(&long), None);
    }

    #[test]
    fn players_cannot_forge_events() {
        for line in [
            r#"[19:21:00] [Server thread/INFO]: <Mallory> Done (1s)! For help, type "help""#,
            r#"[19:21:00] [Server thread/INFO]: <Mallory> Done (1s)! For help, type "help" or "?""#,
            r#"[19:21:00] [Server thread/INFO]: [Mallory] Done (1s)! For help, type "help" or "?""#,
            "[19:21:00] [Server thread/INFO]: <Mallory> Notch[/127.0.0.1:1] logged in with entity id 1 at (0, 0, 0)",
            "[19:21:00] [Server thread/INFO]: [Mallory] Notch lost connection: x",
            "[19:21:00] [Server thread/INFO]: * Mallory Notch lost connection: x",
            "[19:21:00] [User Authenticator #1/INFO]: Notch[/127.0.0.1:1] logged in with entity id 1",
            "[19:21:00] [Server thread/INFO]: Notch[/127.0.0.1:99999] logged in with entity id 1",
            "Notch lost connection: Disconnected",
            "",
        ] {
            assert_eq!(classify(line), None, "{line}");
        }
    }
}
