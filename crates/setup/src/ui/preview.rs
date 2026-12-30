//! Pages that show the layout in a browser, to look at it off Windows:
//! `SETUP_PREVIEW_DIR=<dir> cargo test preview -- --ignored`. The browser draws the
//! installer's own fonts in place of DirectWrite, so places and sizes are close.

use std::fmt::Write as _;

use super::layout::{self, HEIGHT, WIDTH};
use super::{Align, Color, Icon, Item, Kind, Stroke, Weight};

fn css(c: Color) -> String {
    format!(
        "rgba({},{},{},{:.3})",
        c.0 >> 16 & 0xff,
        c.0 >> 8 & 0xff,
        c.0 & 0xff,
        c.a()
    )
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn icon_svg(icon: Icon, color: Color, rtl: bool) -> String {
    let c = css(color);
    let mut d = String::new();
    let mut dots = String::new();
    for stroke in icon.strokes(rtl) {
        match stroke {
            Stroke::Line(a, b, x, y) => {
                let _ = write!(d, "M{a} {b}L{x} {y}");
            }
            Stroke::Bend([(a, b), (c, e), (x, y)]) => {
                let _ = write!(d, "M{a} {b}L{c} {e}L{x} {y}");
            }
            Stroke::Circle(x, y, r) => {
                let _ = write!(
                    d,
                    "M{} {y}a{r} {r} 0 1 0 {} 0a{r} {r} 0 1 0 {} 0",
                    x - r,
                    2.0 * r,
                    -2.0 * r
                );
            }
            Stroke::Dot(x, y, r) => {
                let _ = write!(dots, r#"<circle cx="{x}" cy="{y}" r="{r}" fill="{c}"/>"#);
            }
        }
    }
    format!(
        r#"<svg viewBox="0 0 20 20" width="100%" height="100%"><path d="{d}" fill="none" stroke="{c}" stroke-width="1.46" stroke-linecap="round" stroke-linejoin="round"/>{dots}</svg>"#
    )
}

/// The app's icon as the installer draws it (`win::shell::app_icon_pixels`).
fn logo_img() -> String {
    format!(
        r#"<img src="file://{}/../../src-tauri/icons/128x128.png" width="100%" height="100%" alt="">"#,
        env!("CARGO_MANIFEST_DIR")
    )
}

/// The installer's own fonts, then Windows' (`win::render`).
const OWN_FAMILY: &str = r#""Public Sans","Golos Text","Noto Sans Arabic","Segoe UI",sans-serif"#;
const SYSTEM_FAMILY: &str = r#""Segoe UI",sans-serif"#;

pub fn page(model: &layout::Model, items: &[Item]) -> String {
    let t = model.theme;
    let rtl = model.lang.rtl();
    // The installer's own fonts (`crate::fonts`), as the window draws them.
    let fonts = concat!("file://", env!("CARGO_MANIFEST_DIR"), "/fonts");
    let mut out = format!(
        r#"<!doctype html><meta charset="utf-8"><style>@font-face{{font-family:"Public Sans";font-weight:100 900;src:url("{fonts}/public-sans-latin-wght-normal.woff2") format("woff2")}}@font-face{{font-family:"Golos Text";font-weight:400 900;src:url("{fonts}/golos-text-cyrillic-wght-normal.woff2") format("woff2");unicode-range:U+0301,U+0400-045F,U+0490-0491,U+04B0-04B1,U+2116}}@font-face{{font-family:"Public Sans";font-weight:100 900;src:url("{fonts}/public-sans-latin-ext-wght-normal.woff2") format("woff2");unicode-range:U+0100-02BA,U+02BD-02C5,U+02C7-02CC,U+02CE-02D7,U+02DD-02FF,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+2C60-2C7F,U+A720-A7FF}}@font-face{{font-family:"Golos Text";font-weight:400 900;src:url("{fonts}/golos-text-cyrillic-ext-wght-normal.woff2") format("woff2");unicode-range:U+0460-052F,U+1C80-1C8A,U+2DE0-2DFF,U+A640-A69F}}@font-face{{font-family:"Noto Sans Arabic";font-weight:100 900;src:url("{fonts}/noto-sans-arabic-arabic-wght-normal.woff2") format("woff2")}}body{{margin:0;background:{bg};width:{WIDTH}px;height:{HEIGHT}px;position:relative;overflow:hidden;font-family:{family}}}div{{position:absolute;box-sizing:border-box}}.t{{line-height:1.4;overflow-wrap:anywhere}}a{{color:inherit;text-decoration:underline;text-underline-offset:2px}}</style>"#,
        bg = css(t.bg),
        // A language our fonts lack letters for is in Windows' font (`Lang::own_font`).
        family = if model.lang.own_font() {
            OWN_FAMILY
        } else {
            SYSTEM_FAMILY
        }
    );
    for item in items {
        let r = item.rect;
        // An item of the scrolled language list sits in a box of its clip's size.
        let (ox, oy) = match item.clip {
            Some(c) => {
                if item.visible().is_none() {
                    continue;
                }
                let _ = write!(
                    out,
                    r#"<div style="left:{}px;top:{}px;width:{}px;height:{}px;overflow:hidden">"#,
                    c.x, c.y, c.w, c.h
                );
                (c.x, c.y)
            }
            None => (0.0, 0.0),
        };
        let pos = format!(
            "left:{}px;top:{}px;width:{}px;height:{}px;",
            r.x - ox,
            r.y - oy,
            r.w,
            r.h
        );
        match &item.kind {
            Kind::Box {
                fill,
                stroke,
                radius,
            } => {
                let fill = fill.map_or("transparent".into(), css);
                let border =
                    stroke.map_or(String::new(), |s| format!("border:1px solid {};", css(s)));
                let _ = write!(
                    out,
                    r#"<div style="{pos}background:{fill};{border}border-radius:{radius}px"></div>"#
                );
            }
            Kind::Text {
                spans,
                font,
                color,
                link,
                align,
                wrap,
                own,
            } => {
                let weight = match font.weight {
                    Weight::Regular => 400,
                    Weight::Semibold => 600,
                    Weight::Bold => 700,
                };
                let align = match (align, rtl) {
                    (Align::Center, _) => "center",
                    (Align::Start, false) | (Align::End, true) => "left",
                    _ => "right",
                };
                let dir = if rtl { "rtl" } else { "ltr" };
                let ws = if *wrap {
                    "normal"
                } else {
                    "nowrap;overflow:hidden;text-overflow:ellipsis"
                };
                let mut html = String::new();
                for s in spans {
                    let text = escape(&s.text);
                    if s.link.is_some() {
                        let _ = write!(html, r#"<a style="color:{}">{text}</a>"#, css(*link));
                    } else if s.bold {
                        let _ = write!(html, "<b>{text}</b>");
                    } else {
                        html.push_str(&text);
                    }
                }
                let family = match own {
                    Some(true) => format!("font-family:{OWN_FAMILY};"),
                    Some(false) => format!("font-family:{SYSTEM_FAMILY};"),
                    None => String::new(),
                };
                let _ = write!(
                    out,
                    r#"<div class="t" dir="{dir}" style="{pos}height:auto;font-size:{}px;font-weight:{weight};color:{};text-align:{align};white-space:{ws};{family}">{html}</div>"#,
                    font.size,
                    css(*color)
                );
            }
            Kind::Logo => {
                let _ = write!(out, r#"<div style="{pos}">{}</div>"#, logo_img());
            }
            Kind::Field {
                text,
                font,
                color,
                caret,
            } => {
                let caret = (*caret).map_or(String::new(), |c| {
                    format!(
                        r#"<span style="border-left:1px solid {};margin-left:1px"></span>"#,
                        css(c)
                    )
                });
                let _ = write!(
                    out,
                    r#"<div style="{pos}overflow:hidden;font-size:{}px;line-height:{}px;color:{};white-space:normal">{}{caret}</div>"#,
                    font.size,
                    font.line(),
                    css(*color),
                    escape(text)
                );
            }
            Kind::Picture(scene) => {
                let _ = write!(
                    out,
                    r#"<div style="{pos}"><img src="file://{}/art/png/{}" width="100%" height="100%" alt=""></div>"#,
                    env!("CARGO_MANIFEST_DIR"),
                    scene.file(t.dark)
                );
            }
            Kind::Icon { icon, color } => {
                let _ = write!(
                    out,
                    r#"<div style="{pos}">{}</div>"#,
                    icon_svg(*icon, *color, rtl)
                );
            }
            Kind::Ring { color, width } => {
                let _ = write!(
                    out,
                    r#"<div style="{pos}border:{width}px solid {};border-radius:50%"></div>"#,
                    css(*color)
                );
            }
            Kind::Tail(color) => {
                let _ = write!(
                    out,
                    r#"<div style="{pos}background:{};transform:rotate(45deg) scale(.7)"></div>"#,
                    css(*color)
                );
            }
            Kind::Progress {
                value,
                track,
                fill,
                phase,
            } => {
                let _ = write!(out, r#"<div style="{pos}">"#);
                for (block, lit) in super::blocks(r, *value, *phase, rtl) {
                    for (part, c) in [(Some(block), track), (lit, fill)] {
                        if let Some(p) = part {
                            let _ = write!(
                                out,
                                r#"<div style="left:{}px;top:0;width:{}px;height:{}px;background:{};border-radius:2px"></div>"#,
                                p.x - r.x,
                                p.w,
                                p.h,
                                css(*c)
                            );
                        }
                    }
                }
                out.push_str("</div>");
            }
            Kind::Toggle { on } => {
                let (bg, knob) = if *on {
                    (t.accent, t.accent_contrast)
                } else {
                    (t.border_strong, t.surface)
                };
                let x = if *on != rtl { r.w - r.h + 3.0 } else { 3.0 };
                let _ = write!(
                    out,
                    r#"<div style="{pos}background:{};border-radius:999px"><div style="left:{x}px;top:3px;width:{d}px;height:{d}px;border-radius:50%;background:{}"></div></div>"#,
                    css(bg),
                    css(knob),
                    d = r.h - 6.0
                );
            }
            Kind::Checkbox { on } => {
                let (bg, border) = if *on {
                    (t.accent, t.accent)
                } else {
                    (t.surface, t.border_strong)
                };
                let check = if *on {
                    icon_svg(Icon::Check, t.accent_contrast, false)
                } else {
                    String::new()
                };
                let _ = write!(
                    out,
                    r#"<div style="{pos}background:{};border:1.5px solid {};border-radius:4px">{check}</div>"#,
                    css(bg),
                    css(border)
                );
            }
        }
        if item.clip.is_some() {
            out.push_str("</div>");
        }
    }
    out
}

#[test]
#[ignore = "writes pages for a person to look at"]
fn preview() {
    let Some(dir) = std::env::var_os("SETUP_PREVIEW_DIR") else {
        return;
    };
    let dir = std::path::PathBuf::from(dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, model) in layout::tests::all_samples() {
        let items = layout::build(&model, &layout::tests::Rough);
        std::fs::write(dir.join(format!("{name}.html")), page(&model, &items)).unwrap();
    }
}
