//! Skins and capes drawn from recipes. A
//! recipe is a short list of our own parts, colours and a seed; this crate
//! checks it strictly and draws it, the same in the skins service (the
//! catalog's batches, the players' requests) and in the launcher (the
//! constructor, "Similar", "Random"), so a picture never has to travel
//! for a change of hair.

pub mod cape;
pub mod cape_make;
pub mod decor_colour;
pub mod glow;
pub mod make;
pub mod skin;

/// Characters a player's words or a model's title never hold (with the
/// control ones, which callers refuse too): the marks that hide in text,
/// turn it around or stand in for something else. One list for the skins
/// service and the launcher.
pub fn is_hidden_mark(c: char) -> bool {
    matches!(
        c,
        '\u{00AD}'
            | '\u{061C}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{FEFF}'
            | '\u{FFF9}'..='\u{FFFB}'
    )
}

#[cfg(test)]
mod hidden {
    #[test]
    fn marks_that_hide_or_turn_text_are_known() {
        for c in [
            '\u{061C}', '\u{202E}', '\u{2067}', '\u{200B}', '\u{FFFA}', '\u{FEFF}',
        ] {
            assert!(super::is_hidden_mark(c), "{c:?}");
        }
        for c in ['a', 'я', 'ع', ' ', '\u{0640}'] {
            assert!(!super::is_hidden_mark(c), "{c:?}");
        }
    }
}
