//! The colors of "Workbench" (src/styles/tokens.css), light and dark.

use super::Color;

#[derive(Debug, Clone, Copy)]
pub struct Theme {
    pub dark: bool,
    pub bg: Color,
    pub surface: Color,
    pub border: Color,
    pub border_strong: Color,
    pub border_soft: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub accent_hover: Color,
    pub accent_contrast: Color,
    pub accent_text: Color,
    pub focus: Color,
    pub hover: Color,
    /// Under a press.
    pub selected: Color,
    pub info_bg: Color,
    pub info_text: Color,
    pub danger_bg: Color,
    pub danger_text: Color,
    pub warn_bg: Color,
    pub warn_text: Color,
}

pub const LIGHT: Theme = Theme {
    dark: false,
    bg: Color::rgb(0xf3f5f0),
    surface: Color::rgb(0xffffff),
    border: Color::rgb(0xd6ded8),
    border_strong: Color::rgb(0xb9c6bd),
    border_soft: Color::rgb(0xe6ece8),
    text: Color::rgb(0x15231c),
    muted: Color::rgb(0x5b6b61),
    accent: Color::rgb(0x1e7a4c),
    accent_hover: Color::rgb(0x176a41),
    accent_contrast: Color::rgb(0xffffff),
    accent_text: Color::rgb(0x145a36),
    focus: Color::rgb(0x1e7a4c),
    hover: Color::rgb(0xeaf0ec),
    selected: Color::rgb(0xe3f1e8),
    info_bg: Color::rgb(0xe9f0fa),
    info_text: Color::rgb(0x1f3a5f),
    danger_bg: Color::rgb(0xfbe4e0),
    danger_text: Color::rgb(0x9a3b2e),
    warn_bg: Color::rgb(0xfbefd9),
    warn_text: Color::rgb(0x7a4b12),
};

pub const DARK: Theme = Theme {
    dark: true,
    bg: Color::rgb(0x0f1713),
    surface: Color::rgb(0x16211b),
    border: Color::rgb(0x263a2f),
    border_strong: Color::rgb(0x36503f),
    border_soft: Color::rgb(0x1f3028),
    text: Color::rgb(0xe6efe9),
    muted: Color::rgb(0x9db3a6),
    accent: Color::rgb(0x3dd68c),
    accent_hover: Color::rgb(0x5be0a0),
    accent_contrast: Color::rgb(0x0e2a1e),
    accent_text: Color::rgb(0x8fd9b4),
    focus: Color::rgb(0x3dd68c),
    hover: Color::rgb(0x1d2c24),
    selected: Color::rgb(0x1a3a2a),
    info_bg: Color::rgb(0x16303a),
    info_text: Color::rgb(0x8fd3ff),
    danger_bg: Color::rgb(0x3a1f1c),
    danger_text: Color::rgb(0xf08a7a),
    warn_bg: Color::rgb(0x3a2e18),
    warn_text: Color::rgb(0xe0a458),
};

pub fn theme(dark: bool) -> &'static Theme {
    if dark { &DARK } else { &LIGHT }
}
