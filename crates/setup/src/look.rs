//! The installer's pictures and its words for players who came for Minecraft.
//!
//! Every installer draws Fenek on a floating island of blocks on the screens that wait
//! ([`Scene`]). Players who came from the site's Minecraft pages (search) get words about
//! the game they came for instead of the launcher ([`Look`]): the site's download page
//! marks the file it serves with `.g-<version>` among the marks after the file's own name
//! (`creator.rs`): `<stem>.g-1_21_4.exe`, dots as `_` because a dot ends a mark; `.g-mc`
//! asks for these words with no version. The mark changes only the
//! file's name, never its bytes, so the signature still holds. The version the player came
//! for is said on the screens and handed to the launcher as `fenek://version/<id>`
//! (`site_link.rs`), so it opens the new installation of that version.
//!
//! The pictures are the artist's drawings (`art/*.svg`), made into PNGs by
//! `scripts/installer-art.mjs`: a day one for the light theme and an evening one for the
//! dark theme, each twice the largest size the window draws it at.

/// The mark's word for the look without a version.
const ANY: &str = "mc";
/// The longest version id a mark carries (Mojang's ids are under 24).
const MAX_VERSION: usize = 32;

/// The game the file's name says the player came for.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Look {
    /// The game version the player came for, as Mojang's list names it.
    pub version: Option<String>,
}

impl Look {
    /// The link that opens the new installation of the version, when there is one.
    pub fn link(&self) -> Option<String> {
        self.version
            .as_deref()
            .map(|v| format!("fenek://version/{v}"))
    }
}

/// The look in a file name, or `None` when the name asks for none.
pub fn from_name(name: &str) -> Option<Look> {
    let word = crate::creator::marked(name, "g-")?;
    if word == ANY {
        return Some(Look::default());
    }
    version_of(word).map(|version| Look {
        version: Some(version),
    })
}

/// A version id from a mark's word: lower-case letters, digits, `-` and `_` (for a dot),
/// starting with a digit, as `1_21_4`, `25w14a` or `1_21_5-pre1`.
fn version_of(word: &str) -> Option<String> {
    let ok = !word.is_empty()
        && word.len() <= MAX_VERSION
        && word.starts_with(|c: char| c.is_ascii_digit())
        && word
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && !word.contains("__")
        && !word.ends_with(['_', '-']);
    ok.then(|| word.replace('_', "."))
}

/// The look this program's own file name asks for.
pub fn of_this_program() -> Option<Look> {
    from_name(&crate::creator::own_name()?)
}

/// What a picture shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Scene {
    /// Fenek waves on the island: the first screen.
    Idle,
    /// Fenek stacks blocks: the install at work.
    Build,
    /// Fenek jumps with a flag: done, the launcher opens.
    Done,
    /// A block fell off the island: a failure.
    Oops,
    /// Fenek waves goodbye with a bundle: removed.
    Bye,
}

/// The pictures' size in pixels (`scripts/installer-art.mjs`).
pub const PNG_SIZE: (u32, u32) = (477, 400);

impl Scene {
    #[cfg(test)]
    pub const ALL: [Scene; 5] = [
        Scene::Idle,
        Scene::Build,
        Scene::Done,
        Scene::Oops,
        Scene::Bye,
    ];

    /// Its drawing's name in `art/`.
    #[cfg(test)]
    pub fn name(self) -> &'static str {
        match self {
            Scene::Idle => "idle",
            Scene::Build => "build",
            Scene::Done => "done",
            Scene::Oops => "oops",
            Scene::Bye => "bye",
        }
    }

    /// Its PNG: the day picture, or the evening one for the dark theme.
    pub fn png(self, dark: bool) -> &'static [u8] {
        match (self, dark) {
            (Scene::Idle, false) => include_bytes!("../art/png/idle-day.png"),
            (Scene::Idle, true) => include_bytes!("../art/png/idle-night.png"),
            (Scene::Build, false) => include_bytes!("../art/png/build-day.png"),
            (Scene::Build, true) => include_bytes!("../art/png/build-night.png"),
            (Scene::Done, false) => include_bytes!("../art/png/done-day.png"),
            (Scene::Done, true) => include_bytes!("../art/png/done-night.png"),
            (Scene::Oops, false) => include_bytes!("../art/png/oops-day.png"),
            (Scene::Oops, true) => include_bytes!("../art/png/oops-night.png"),
            (Scene::Bye, false) => include_bytes!("../art/png/bye-day.png"),
            (Scene::Bye, true) => include_bytes!("../art/png/bye-night.png"),
        }
    }

    /// The width of the picture drawn `height` tall.
    pub fn width_at(height: f32) -> f32 {
        (height * PNG_SIZE.0 as f32 / PNG_SIZE.1 as f32).round()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_game_mark_keeps_the_codes_before_it() {
        let name = "Fenek-Launcher_1.2.6_Windows-x64.s-tt2.r-abc2345.g-1_21_4.exe";
        assert_eq!(crate::creator::from_name(name).as_deref(), Some("abc2345"));
        assert_eq!(crate::creator::link_from_name(name).as_deref(), Some("tt2"));
        assert_eq!(
            from_name(name).and_then(|l| l.version).as_deref(),
            Some("1.21.4")
        );
    }

    #[test]
    fn reads_the_mark_the_site_puts_in_the_name() {
        let with = |v: &str| {
            Some(Look {
                version: Some(v.to_owned()),
            })
        };
        for (name, look) in [
            (
                "Fenek-Launcher_1.2.6_Windows-x64.g-1_21_4.exe",
                with("1.21.4"),
            ),
            (
                "Fenek-Launcher_1.2.6_Windows-x64.g-1_21_4 (1).exe",
                with("1.21.4"),
            ),
            (
                "Fenek-Launcher_1.2.6_Windows-x64.g-25w14a.exe",
                with("25w14a"),
            ),
            ("a.g-1_21_5-pre1.exe", with("1.21.5-pre1")),
            ("a.g-26_4_1.s-tt2.r-abc2345.exe", with("26.4.1")),
            ("a.s-tt2.g-1_8_9.exe", with("1.8.9")),
            ("a.g-mc.exe", Some(Look::default())),
        ] {
            assert_eq!(from_name(name), look, "{name}");
        }
        for name in [
            "Fenek-Launcher_1.2.6_Windows-x64.exe",
            "a.g-.exe",
            "a.g-Mc.exe",
            "a.g-x1_21.exe",
            "a.g-1_21_.exe",
            "a.g-1__21.exe",
            "a.g-1.21.4.exe",
            "a.g-1_21%20.exe",
            "a.g-1_21 4.exe",
            "a.g-1_21_4.x-y.exe",
            "a.g-../x.exe",
            "g-1_21_4.exe",
        ] {
            assert_eq!(from_name(name), None, "{name}");
        }
        assert_eq!(
            from_name(&format!("a.g-1{}.exe", "1".repeat(MAX_VERSION))),
            None
        );
    }

    #[test]
    fn the_version_becomes_the_launchers_link() {
        let look = from_name("a.g-1_21_4.exe").unwrap();
        assert_eq!(look.link().as_deref(), Some("fenek://version/1.21.4"));
        assert_eq!(Look::default().link(), None);
    }

    #[test]
    fn every_picture_is_a_png_of_its_size() {
        for scene in Scene::ALL {
            for dark in [false, true] {
                let png = scene.png(dark);
                assert_eq!(&png[..8], b"\x89PNG\r\n\x1a\n", "{scene:?}");
                let width = u32::from_be_bytes(png[16..20].try_into().unwrap());
                let height = u32::from_be_bytes(png[20..24].try_into().unwrap());
                assert_eq!((width, height), PNG_SIZE, "{scene:?} {dark}");
            }
        }
        assert_eq!(Scene::width_at(200.0), 239.0);
    }
}
