//! The player's own advancements from the game's chat lines, for the
//! last advancement in the Discord status.
//!
//! The game writes the chat to its log in the language it plays in:
//! `[Render thread/INFO]: [System] [CHAT] Steve has made the advancement
//! [Diamonds!]`. The three messages come from the game's own language file
//! (`chat.type.advancement.task`, `.goal`, `.challenge`), and a line counts
//! only when it names this player and the title of an advancement the
//! installation has. A server could still write such a line itself: then it
//! names a real advancement of this player, which is all the status shows.

use std::collections::HashSet;
use std::path::Path;

use super::Inputs;

/// The game's three advancement messages.
const KEYS: [&str; 3] = [
    "chat.type.advancement.task",
    "chat.type.advancement.goal",
    "chat.type.advancement.challenge",
];

/// `options.txt` read at most.
const MAX_OPTIONS: u64 = 256 * 1024;

/// One message split around its two places: who, then what, or the other way.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Form {
    before: String,
    between: String,
    after: String,
    /// The advancement comes before the player.
    title_first: bool,
}

impl Form {
    fn parse(message: &str) -> Option<Self> {
        let places = ["%1$s", "%2$s", "%s"];
        let mut found: Vec<(usize, &str)> = places
            .iter()
            .flat_map(|p| message.match_indices(p))
            .collect();
        found.sort_unstable();
        // `%s` also matches inside `%1$s`: keep places that do not overlap.
        let mut kept: Vec<(usize, &str)> = Vec::new();
        for (at, place) in found {
            if kept.last().is_none_or(|(last, p)| at >= last + p.len()) {
                kept.push((at, place));
            }
        }
        let [(first, a), (second, b)] = kept.as_slice() else {
            return None;
        };
        let title_first = *a == "%2$s" || *b == "%1$s";
        Some(Self {
            before: message[..*first].to_owned(),
            between: message[first + a.len()..*second].to_owned(),
            after: message[second + b.len()..].to_owned(),
            title_first,
        })
    }

    /// The title this message gives `player`, if it is one of theirs.
    fn title<'a>(&self, message: &'a str, player: &str) -> Option<&'a str> {
        let middle = message
            .strip_prefix(self.before.as_str())?
            .strip_suffix(self.after.as_str())?;
        let bracketed = if self.title_first {
            middle
                .strip_suffix(player)?
                .strip_suffix(self.between.as_str())?
        } else {
            middle
                .strip_prefix(player)?
                .strip_prefix(self.between.as_str())?
        };
        bracketed.strip_prefix('[')?.strip_suffix(']')
    }
}

/// Watches one run's lines for the player's advancements. What it needs from
/// the game's files is read the first time a chat line names the player.
pub struct Watch {
    player: String,
    inputs: Option<Inputs>,
    read: Option<(Vec<Form>, HashSet<String>)>,
}

impl Watch {
    /// `game_dir` is the installation's, whose `options.txt` names the
    /// language the game plays in.
    pub fn new(player: &str, inputs: Option<Inputs>, game_dir: &Path) -> Self {
        let inputs = inputs.map(|mut inputs| {
            inputs.language = game_language(game_dir);
            inputs
        });
        Self {
            player: player.to_owned(),
            inputs,
            read: None,
        }
    }

    /// The title of the advancement this line says the player made.
    pub fn line(&mut self, line: &str) -> Option<String> {
        let (_, message) = line.split_once("[CHAT] ")?;
        let message = message.trim_end();
        if !message.contains(self.player.as_str()) {
            return None;
        }
        if self.read.is_none() {
            let inputs = self.inputs.as_ref()?;
            let forms = super::words(inputs, &KEYS)
                .values()
                .filter_map(|m| Form::parse(m))
                .collect();
            let titles = super::titles(inputs)
                .map(|t| t.into_values().collect())
                .unwrap_or_default();
            self.read = Some((forms, titles));
        }
        let (forms, titles) = self.read.as_ref()?;
        forms
            .iter()
            .filter_map(|f| f.title(message, &self.player))
            .find(|t| titles.contains(*t))
            .map(str::to_owned)
    }
}

/// The game's language from `options.txt` (`lang:xx_xx`), as a tag the
/// catalog takes (`xx-xx`); the source language without one.
fn game_language(game_dir: &Path) -> String {
    crate::storage::plain::read_bytes(game_dir, Path::new("options.txt"), MAX_OPTIONS)
        .ok()
        .flatten()
        .and_then(|bytes| {
            String::from_utf8_lossy(&bytes).lines().find_map(|l| {
                let code = l.strip_prefix("lang:")?.trim();
                let ok = (2..=12).contains(&code.len())
                    && code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
                ok.then(|| code.to_ascii_lowercase().replace('_', "-"))
            })
        })
        .unwrap_or_else(|| "en".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn messages_split_around_who_and_what() {
        let en = Form::parse("%s has made the advancement %s").unwrap();
        assert_eq!(
            en.title("Steve has made the advancement [Diamonds!]", "Steve"),
            Some("Diamonds!")
        );
        assert_eq!(
            en.title("Alex has made the advancement [Diamonds!]", "Steve"),
            None
        );
        assert_eq!(
            en.title("<Mallory> Steve has made the advancement [X]", "Steve"),
            None
        );
        let ru = Form::parse("%s получил достижение %s").unwrap();
        assert_eq!(
            ru.title("Steve получил достижение [Алмазы!]", "Steve"),
            Some("Алмазы!")
        );
        let turned = Form::parse("Достижение %2$s: %1$s").unwrap();
        assert!(turned.title_first);
        assert_eq!(
            turned.title("Достижение [Алмазы!]: Steve", "Steve"),
            Some("Алмазы!")
        );
        assert_eq!(Form::parse("no places"), None);
        assert_eq!(Form::parse("%s alone"), None);
    }

    #[test]
    fn the_language_comes_from_the_games_options() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(game_language(dir.path()), "en");
        std::fs::write(dir.path().join("options.txt"), "version:3955\nlang:ru_ru\n").unwrap();
        assert_eq!(game_language(dir.path()), "ru-ru");
        std::fs::write(dir.path().join("options.txt"), "lang:../../x\n").unwrap();
        assert_eq!(game_language(dir.path()), "en");
    }
}
