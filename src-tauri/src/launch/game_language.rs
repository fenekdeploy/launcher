//! The game's language at launch and after the game: the launcher's language
//! as a game code, and the player's own pick in the game, which the launcher then
//! keeps instead of following its own language.

use crate::game_settings::language;
use crate::state::AppState;
use crate::storage::models::Settings;

/// The game code the launcher's language means, by the list in use.
pub fn launcher_code(settings: &Settings) -> Option<String> {
    language::for_tag(&language::table(), settings.language.as_str()).map(|l| l.code.clone())
}

/// Keeps a language the player picked in the game: the launcher's own means the game
/// goes on following it, any other is the player's choice from now on. Only fixed
/// words are logged.
pub fn player_chose(state: &AppState, chosen: Option<String>, launcher: Option<&str>) {
    let Some(code) = chosen.filter(|c| language::plain_code(c)) else {
        return;
    };
    let choice = if Some(code.as_str()) == launcher {
        language::Choice::Launcher
    } else {
        language::Choice::Game(code)
    };
    let stored = choice.stored().map(str::to_owned);
    if state.settings().game_settings.lang == stored {
        return;
    }
    if state
        .edit_settings(|s| s.game_settings.lang = stored)
        .is_ok()
    {
        state
            .console()
            .info("Game language: the player picked one in the game, kept");
    }
}
