//! How the launcher looks ("More → Themes"): one of the ready themes or one of
//! the player's own, and the settings that hold for every theme. A theme is only
//! colours and the shape of corners; the interface turns it into its design tokens.
//! Everything here comes from the page or from a friend's theme code, so the core
//! takes only known names, `#rrggbb` colours and short plain names.

use serde::{Deserialize, Serialize};

use crate::error::{LauncherError, LauncherResult};

/// The most own themes kept.
pub const OWN_THEMES_MAX: usize = 30;
/// The longest name of an own theme, in characters.
pub const NAME_CHARS: usize = 32;
/// The longest id of an own theme (the page makes UUIDs).
const ID_CHARS: usize = 40;
/// What `palette` names for an own theme: `own:<id>`.
const OWN_PREFIX: &str = "own:";

/// The ready themes, each with a light and a dark look (the interface has the colours).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    /// Concept A as it was drawn.
    #[default]
    Verstak,
    Almaz,
    Ametist,
    Pustynya,
    Nezer,
    End,
    Glubiny,
    Tundra,
}

impl Preset {
    pub const ALL: [Preset; 8] = [
        Preset::Verstak,
        Preset::Almaz,
        Preset::Ametist,
        Preset::Pustynya,
        Preset::Nezer,
        Preset::End,
        Preset::Glubiny,
        Preset::Tundra,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Preset::Verstak => "verstak",
            Preset::Almaz => "almaz",
            Preset::Ametist => "ametist",
            Preset::Pustynya => "pustynya",
            Preset::Nezer => "nezer",
            Preset::End => "end",
            Preset::Glubiny => "glubiny",
            Preset::Tundra => "tundra",
        }
    }

    pub fn parse(name: &str) -> Option<Preset> {
        Preset::ALL.into_iter().find(|preset| preset.name() == name)
    }
}

/// The colour of the left rail in an own theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RailKind {
    /// As in the ready theme it started from.
    #[default]
    Base,
    /// A deep shade of the accent.
    Accent,
    Graphite,
    /// The colour of the surfaces, with dark text.
    Ground,
}

/// The ground under the surfaces in an own theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum GroundKind {
    #[default]
    Base,
    Neutral,
    Warm,
    Cold,
}

/// The shape of corners in an own theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Corners {
    #[default]
    Soft,
    Sharp,
    Pixel,
}

/// Text size for every theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextSize {
    Small,
    #[default]
    Normal,
    Large,
}

/// Spacing for every theme.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Density {
    #[default]
    Normal,
    Compact,
}

/// A theme the player made: a ready one underneath, with their own accent, rail,
/// ground and corners. Both looks, light and dark, come from it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct OwnTheme {
    pub id: String,
    pub name: String,
    pub base: Preset,
    /// The accent in the light look, `#rrggbb`.
    pub accent_light: String,
    /// The accent in the dark look, `#rrggbb`.
    pub accent_dark: String,
    #[serde(default)]
    pub rail: RailKind,
    #[serde(default)]
    pub ground: GroundKind,
    #[serde(default)]
    pub corners: Corners,
}

/// `settings.json` → `appearance`. A damaged stored value reads as its default
/// and a damaged own theme is left out, never unreadable settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Appearance {
    /// The theme in use: a ready one's name, or `own:<id>` of one of `themes`.
    pub palette: String,
    /// The player's own themes, at most [`OWN_THEMES_MAX`].
    pub themes: Vec<OwnTheme>,
    pub text_size: TextSize,
    pub density: Density,
    /// Darker secondary text and borders.
    pub high_contrast: bool,
    /// Transitions and falling snow; the system's reduced motion still wins.
    pub motion: bool,
    /// Snow on the feed and the launch bar from December to February.
    pub snow: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            palette: Preset::default().name().to_owned(),
            themes: Vec::new(),
            text_size: TextSize::default(),
            density: Density::default(),
            high_contrast: false,
            motion: true,
            snow: true,
        }
    }
}

impl<'de> Deserialize<'de> for Appearance {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = serde_json::Value::deserialize(deserializer)?;
        let default = Self::default();
        let Some(fields) = value.as_object() else {
            return Ok(default);
        };
        let flag = |name: &str, default: bool| {
            fields
                .get(name)
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(default)
        };
        fn named<T: serde::de::DeserializeOwned>(value: Option<&serde_json::Value>) -> Option<T> {
            value
                .filter(|v| v.is_string())
                .and_then(|v| T::deserialize(v).ok())
        }
        let mut themes: Vec<OwnTheme> = Vec::new();
        for item in fields
            .get("themes")
            .and_then(serde_json::Value::as_array)
            .into_iter()
            .flatten()
            .take(OWN_THEMES_MAX * 2)
        {
            let Ok(theme) = OwnTheme::deserialize(item) else {
                continue;
            };
            if let Ok(theme) = clean_theme(theme)
                && themes.len() < OWN_THEMES_MAX
                && themes.iter().all(|t| t.id != theme.id)
            {
                themes.push(theme);
            }
        }
        let palette = fields
            .get("palette")
            .and_then(serde_json::Value::as_str)
            .filter(|name| palette_known(name, &themes))
            .map_or(default.palette, str::to_owned);
        Ok(Self {
            palette,
            themes,
            text_size: named(fields.get("textSize")).unwrap_or(default.text_size),
            density: named(fields.get("density")).unwrap_or(default.density),
            high_contrast: flag("highContrast", default.high_contrast),
            motion: flag("motion", default.motion),
            snow: flag("snow", default.snow),
        })
    }
}

/// Changes to [`Appearance`]; omitted fields stay.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct AppearancePatch {
    /// A ready theme's name, or `own:<id>` of an own theme after this change.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub palette: Option<String>,
    /// The whole list of own themes, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub themes: Option<Vec<OwnTheme>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_size: Option<TextSize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub density: Option<Density>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_contrast: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub snow: Option<bool>,
}

/// Applies a change, checked first. Removing the own theme in use goes back to
/// the ready theme it was made from.
pub fn apply_patch(appearance: &mut Appearance, patch: AppearancePatch) -> LauncherResult<()> {
    if let Some(themes) = patch.themes {
        if themes.len() > OWN_THEMES_MAX {
            return Err(LauncherError::invalid_input(
                "The launcher can store up to 30 of your own themes.",
            ));
        }
        let mut clean: Vec<OwnTheme> = Vec::with_capacity(themes.len());
        for theme in themes {
            let theme = clean_theme(theme)?;
            if clean.iter().any(|t| t.id == theme.id) {
                return Err(LauncherError::invalid_input(
                    "Two custom themes can’t have the same ID.",
                ));
            }
            clean.push(theme);
        }
        if !palette_known(&appearance.palette, &clean) {
            let base = appearance
                .palette
                .strip_prefix(OWN_PREFIX)
                .and_then(|id| appearance.themes.iter().find(|t| t.id == id))
                .map_or(Preset::default(), |t| t.base);
            appearance.palette = base.name().to_owned();
        }
        appearance.themes = clean;
    }
    if let Some(palette) = patch.palette {
        if !palette_known(&palette, &appearance.themes) {
            return Err(LauncherError::invalid_input(
                "This theme isn’t one of the built-in themes or one of yours.",
            ));
        }
        appearance.palette = palette;
    }
    if let Some(size) = patch.text_size {
        appearance.text_size = size;
    }
    if let Some(density) = patch.density {
        appearance.density = density;
    }
    if let Some(on) = patch.high_contrast {
        appearance.high_contrast = on;
    }
    if let Some(on) = patch.motion {
        appearance.motion = on;
    }
    if let Some(on) = patch.snow {
        appearance.snow = on;
    }
    Ok(())
}

/// A ready theme's name, or `own:<id>` of one of `themes`.
fn palette_known(palette: &str, themes: &[OwnTheme]) -> bool {
    match palette.strip_prefix(OWN_PREFIX) {
        Some(id) => themes.iter().any(|t| t.id == id),
        None => Preset::parse(palette).is_some(),
    }
}

/// An own theme as kept: its name trimmed, its colours in lower case.
fn clean_theme(theme: OwnTheme) -> LauncherResult<OwnTheme> {
    let id_ok = !theme.id.is_empty()
        && theme.id.len() <= ID_CHARS
        && theme
            .id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if !id_ok {
        return Err(LauncherError::invalid_input(
            "A custom theme’s ID can only use lowercase Latin letters, digits and hyphens.",
        ));
    }
    let name = theme.name.trim().to_owned();
    if name.is_empty() || name.chars().count() > NAME_CHARS || name.chars().any(hidden) {
        return Err(LauncherError::invalid_input(
            "A theme's name must be 1 to 32 characters, with no hidden or control characters.",
        ));
    }
    Ok(OwnTheme {
        name,
        accent_light: colour(&theme.accent_light)?,
        accent_dark: colour(&theme.accent_dark)?,
        ..theme
    })
}

/// Characters a name must not hold: control ones, and the invisible ones that turn the
/// direction of text or hide in it.
fn hidden(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
}

/// A colour as `#rrggbb`, in lower case.
fn colour(raw: &str) -> LauncherResult<String> {
    let hex = raw.strip_prefix('#').unwrap_or("");
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(format!("#{}", hex.to_ascii_lowercase()))
    } else {
        Err(LauncherError::invalid_input(
            "Write the theme’s colour as #rrggbb.",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn own(id: &str, name: &str) -> OwnTheme {
        OwnTheme {
            id: id.to_owned(),
            name: name.to_owned(),
            base: Preset::Nezer,
            accent_light: "#C0392B".to_owned(),
            accent_dark: "#ff7a59".to_owned(),
            rail: RailKind::Base,
            ground: GroundKind::Warm,
            corners: Corners::Pixel,
        }
    }

    fn themes(list: Vec<OwnTheme>) -> AppearancePatch {
        AppearancePatch {
            themes: Some(list),
            ..AppearancePatch::default()
        }
    }

    #[test]
    fn keeps_own_themes_clean() {
        let mut appearance = Appearance::default();
        apply_patch(&mut appearance, themes(vec![own("a-1", "  Мой Незер ")])).unwrap();
        assert_eq!(appearance.themes[0].name, "Мой Незер");
        assert_eq!(appearance.themes[0].accent_light, "#c0392b");
        apply_patch(
            &mut appearance,
            AppearancePatch {
                palette: Some("own:a-1".to_owned()),
                ..AppearancePatch::default()
            },
        )
        .unwrap();
        assert_eq!(appearance.palette, "own:a-1");
    }

    #[test]
    fn refuses_junk() {
        let mut appearance = Appearance::default();
        let long = "я".repeat(NAME_CHARS + 1);
        let control = "a\u{0007}b".to_owned();
        for theme in [
            own("", "x"),
            own("A-1", "x"),
            own("a/../b", "x"),
            own(&"a".repeat(ID_CHARS + 1), "x"),
            own("a", ""),
            own("a", "   "),
            own("a", &long),
            own("a", &control),
            own("a", "abc\u{202e}txt.exe"),
            own("a", "a\u{200b}b"),
            OwnTheme {
                accent_light: "red".to_owned(),
                ..own("a", "x")
            },
            OwnTheme {
                accent_dark: "#12345".to_owned(),
                ..own("a", "x")
            },
            OwnTheme {
                accent_dark: "#1234567".to_owned(),
                ..own("a", "x")
            },
            OwnTheme {
                accent_dark: "url(x)".to_owned(),
                ..own("a", "x")
            },
        ] {
            assert!(apply_patch(&mut appearance, themes(vec![theme])).is_err());
        }
        assert!(apply_patch(&mut appearance, themes(vec![own("a", "x"), own("a", "y")])).is_err());
        let many = (0..=OWN_THEMES_MAX)
            .map(|i| own(&format!("t{i}"), "x"))
            .collect();
        assert!(apply_patch(&mut appearance, themes(many)).is_err());
        for palette in ["", "own:", "own:missing", "Verstak", "../x", "default"] {
            let patch = AppearancePatch {
                palette: Some(palette.to_owned()),
                ..AppearancePatch::default()
            };
            assert!(apply_patch(&mut appearance, patch).is_err(), "{palette}");
        }
        assert_eq!(appearance, Appearance::default());
        let unknown = serde_json::json!({ "palette": "end", "script": "x" });
        assert!(serde_json::from_value::<AppearancePatch>(unknown).is_err());
        let extra = serde_json::json!({ "id": "a", "name": "x", "base": "end",
            "accentLight": "#000000", "accentDark": "#ffffff", "font": "x" });
        assert!(serde_json::from_value::<OwnTheme>(extra).is_err());
    }

    #[test]
    fn removing_the_theme_in_use_goes_back_to_its_base() {
        let mut appearance = Appearance::default();
        apply_patch(&mut appearance, themes(vec![own("a", "x")])).unwrap();
        appearance.palette = "own:a".to_owned();
        apply_patch(&mut appearance, themes(Vec::new())).unwrap();
        assert_eq!(appearance.palette, "nezer");
    }

    #[test]
    fn a_damaged_file_reads_as_far_as_it_can() {
        let stored = serde_json::json!({
            "palette": "own:b",
            "themes": [
                { "id": "a", "name": "ok", "base": "end", "accentLight": "#000000", "accentDark": "#FFFFFF" },
                { "id": "b", "name": "", "base": "end", "accentLight": "#000000", "accentDark": "#ffffff" },
                { "id": "a", "name": "again", "base": "end", "accentLight": "#000000", "accentDark": "#ffffff" },
                "junk",
            ],
            "textSize": "huge",
            "density": "compact",
            "motion": "yes",
            "snow": false,
        });
        let appearance: Appearance = serde_json::from_value(stored).unwrap();
        assert_eq!(appearance.themes.len(), 1);
        assert_eq!(appearance.themes[0].accent_dark, "#ffffff");
        assert_eq!(appearance.palette, "verstak");
        assert_eq!(appearance.text_size, TextSize::Normal);
        assert_eq!(appearance.density, Density::Compact);
        assert!(appearance.motion);
        assert!(!appearance.snow);
        let nothing: Appearance = serde_json::from_value(serde_json::json!(7)).unwrap();
        assert_eq!(nothing, Appearance::default());
    }
}
