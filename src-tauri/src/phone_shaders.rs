//! Shaders a phone's driver refused, for the anonymous counts: one `phone_shader`
//! key `<chip>/<driver>/<game>/<shader>`, such as `powervr/1.10/26.4.1/helped` or
//! `powervr/1.10/26.4.1/pipeline/sky_occluder`. `helped` is the engine's second try with
//! the matrices spelled out; without it the game names the shader itself, and only its own
//! names are kept: a mod's or a resource pack's shader is `other`. Never the phone, the
//! driver's words, the player's mods or packs.

use crate::launch::phone::GPU_FAMILIES;

pub const HELPED: &str = "helped";
pub const OTHER: &str = "other";
/// Different shaders counted of one game: a broken driver refuses them all.
pub const MAX_A_GAME: usize = 5;
/// Different keys of one launcher in a day.
pub const MAX_A_DAY: usize = 20;
const MAX_SHADER: usize = 64;

/// The driver's version out of OpenGL ES's words for it: Qualcomm's `V@0502.0`, Arm's
/// `v1.r38p1-01eac0`, Imagination's `build 1.10@5130912`, or that it is ANGLE.
pub fn driver_word(version: &str) -> String {
    let digits = |text: &str| {
        text.chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.')
            .collect::<String>()
    };
    let word = if version.contains("ANGLE") {
        "angle".to_owned()
    } else if let Some((_, rest)) = version.split_once("V@") {
        digits(rest).trim_start_matches('0').to_owned()
    } else if let Some((_, rest)) = version.split_once("build ") {
        digits(rest)
    } else {
        version
            .split(['.', '-', ' '])
            .find(|part| arm_release(part))
            .unwrap_or_default()
            .to_owned()
    };
    if driver_fine(&word) {
        word
    } else {
        OTHER.to_owned()
    }
}

/// `r38p1`.
fn arm_release(word: &str) -> bool {
    let number = |n: &str| (1..=3).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit());
    word.strip_prefix('r')
        .and_then(|rest| rest.split_once('p'))
        .is_some_and(|(release, patch)| number(release) && number(patch))
}

fn driver_fine(word: &str) -> bool {
    let numbers = || {
        let parts: Vec<&str> = word.split('.').collect();
        (1..=3).contains(&parts.len())
            && parts
                .iter()
                .all(|p| (1..=5).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_digit()))
    };
    matches!(word, "angle" | OTHER) || arm_release(word) || numbers()
}

/// What a line of the game's output says of a refused shader: [`HELPED`], the name of the
/// game's own shader, or [`OTHER`].
pub fn refused(line: &str) -> Option<String> {
    if let Some((before, rest)) = line.split_once("The driver refused shader ") {
        if chat(before) {
            return None;
        }
        // "… it is refused too" is followed by the game's own line, which names it.
        return rest
            .contains("spelled out it compiles")
            .then(|| HELPED.to_owned());
    }
    let (before, rest) = line.split_once("Couldn't compile ")?;
    if chat(before) {
        return None;
    }
    let stage = rest.split(' ').next()?;
    if !matches!(stage, "vertex" | "fragment" | "geometry" | "compute") {
        return None;
    }
    let (_, named) = rest.split_once('(')?;
    let (named, _) = named.split_once(')')?;
    // Until 1.21.1 the pack it came from stands first: "vanilla, rendertype_solid".
    let own = match named.split_once(", ") {
        Some((pack, name)) => (pack == "vanilla").then_some(name),
        None => Some(named),
    };
    let name = own.and_then(|name| match name.split_once(':') {
        Some((space, name)) => (space == "minecraft").then_some(name),
        None => Some(name),
    });
    Some(match name {
        Some(name) if shader_fine(name) => name.to_owned(),
        _ => OTHER.to_owned(),
    })
}

/// Whether the words after `before` are a player's: the game marks its chat so, and a world's
/// own server writes `<nick>` first.
fn chat(before: &str) -> bool {
    let said = before
        .trim_start()
        .trim_start_matches("<log4j:Message><![CDATA[");
    said.contains("[CHAT]") || said.contains('<')
}

fn shader_fine(name: &str) -> bool {
    (1..=MAX_SHADER).contains(&name.len())
        && name.split('/').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

/// Reads one game's output and gives each thing it says of shaders once.
#[derive(Debug, Default)]
pub struct Watch {
    said: Vec<String>,
}

impl Watch {
    pub fn line(&mut self, line: &str) -> Option<String> {
        if self.said.len() >= MAX_A_GAME {
            return None;
        }
        let word = refused(line).filter(|word| !self.said.contains(word))?;
        self.said.push(word.clone());
        Some(word)
    }
}

/// The word after `phone_shader:`; `None` when a part is out of bounds.
pub fn key(chip: &str, driver: &str, game: &str, shader: &str) -> Option<String> {
    let word = format!("{chip}/{driver}/{game}/{shader}");
    fine(&word).then_some(word)
}

/// Whether `word` is one [`key`] makes.
pub fn fine(word: &str) -> bool {
    let mut parts = word.splitn(4, '/');
    let (Some(chip), Some(driver), Some(game), Some(shader)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    GPU_FAMILIES.contains(&chip)
        && driver_fine(driver)
        && (game == OTHER || crate::feed::ads::version_id(game))
        && shader_fine(shader)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drivers_words_become_its_version() {
        for (said, word) in [
            (
                "OpenGL ES 3.2 V@0502.0 (GIT@06a1a4b, I1f2) (Date:07/21/20)",
                "502.0",
            ),
            ("OpenGL ES 3.2 V@415.0", "415.0"),
            ("OpenGL ES 3.2 v1.r38p1-01eac0.abc", "r38p1"),
            ("OpenGL ES 3.2 build 1.10@5130912", "1.10"),
            ("OpenGL ES 3.2.0 (ANGLE 2.1.1 git hash: 5fa2)", "angle"),
            ("OpenGL ES 3.2 Mesa 25.2.8", "other"),
            ("V@<script>", "other"),
            ("build 123456789.1", "other"),
            ("", "other"),
        ] {
            assert_eq!(driver_word(said), word, "{said}");
        }
    }

    #[test]
    fn the_games_and_the_engines_lines_are_read() {
        for (line, word) in [
            (
                "The driver refused shader 37; with its matrices spelled out it compiles.",
                Some("helped"),
            ),
            (
                "The driver refused shader 37; with its matrices spelled out it is refused too.",
                None,
            ),
            (
                "Couldn't compile vertex shader for pipeline (minecraft:pipeline/sky_occluder): Compile failed.",
                Some("pipeline/sky_occluder"),
            ),
            (
                "[12:00:00] [Render thread/ERROR]: Couldn't compile fragment shader (minecraft:core/entity): 0:1",
                Some("core/entity"),
            ),
            (
                "Couldn't compile vertex program (vanilla, rendertype_solid) : 0:1",
                Some("rendertype_solid"),
            ),
            (
                "Couldn't compile vertex program (file/My Pack.zip, rendertype_solid) : 0:1",
                Some("other"),
            ),
            (
                "Couldn't compile vertex shader (iris:core/glow): x",
                Some("other"),
            ),
            (
                "Couldn't compile vertex shader (minecraft:../<b>): x",
                Some("other"),
            ),
            ("Couldn't compile the mod's script (a, b)", None),
            ("Couldn't compile vertex shader", None),
            ("<Player> The driver", None),
            (
                "[12:00:00] [Render thread/INFO]: [System] [CHAT] Couldn't compile vertex shader (minecraft:core/entity): x",
                None,
            ),
            (
                "[12:00:00] [Server thread/INFO]: <Bob> Couldn't compile vertex shader (minecraft:core/entity): x",
                None,
            ),
            (
                "  <log4j:Message><![CDATA[[CHAT] The driver refused shader 1; with its matrices spelled out it compiles.",
                None,
            ),
            (
                "  <log4j:Message><![CDATA[Couldn't compile vertex shader (minecraft:core/entity): x",
                Some("core/entity"),
            ),
        ] {
            assert_eq!(refused(line).as_deref(), word, "{line}");
        }
    }

    #[test]
    fn a_game_says_each_thing_once_and_few_of_them() {
        let mut watch = Watch::default();
        let helped = "The driver refused shader 1; with its matrices spelled out it compiles.";
        assert_eq!(watch.line(helped).as_deref(), Some("helped"));
        assert_eq!(watch.line(helped), None);
        let counted = (0..20)
            .filter_map(|n| {
                watch.line(&format!(
                    "Couldn't compile vertex shader (minecraft:core/a{n}): x"
                ))
            })
            .count();
        assert_eq!(counted, MAX_A_GAME - 1);
    }

    #[test]
    fn a_key_holds_nothing_but_known_words() {
        let good = key("powervr", "1.10", "26.4.1", "pipeline/sky_occluder");
        assert_eq!(
            good.as_deref(),
            Some("powervr/1.10/26.4.1/pipeline/sky_occluder")
        );
        assert!(key("mali-bifrost", "r38p1", "other", "helped").is_some());
        for (chip, driver, game, shader) in [
            ("PowerVR Rogue GE8320", "1.10", "26.4.1", "helped"),
            ("powervr", "1.10@5130912", "26.4.1", "helped"),
            ("powervr", "1.10", "My world/x", "helped"),
            ("powervr", "1.10", "26.4.1", "Core/Entity"),
            ("powervr", "1.10", "26.4.1", ""),
            ("powervr", "1.10", "26.4.1", "a//b"),
        ] {
            assert_eq!(key(chip, driver, game, shader), None);
        }
        assert!(!fine(&format!("powervr/1.10/26.4.1/{}", "a".repeat(65))));
    }
}
