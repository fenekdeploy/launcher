//! Draws the window's picture (`ui::Item`s) with Direct2D and DirectWrite.
//! Text uses the launcher's own Public Sans, with Golos Text and Noto Sans
//! as the first fallbacks (`crate::fonts`), then the system's. Where DirectWrite cannot
//! unpack them (Windows 10 before 1709) it uses Segoe UI Variable or Segoe UI.

use windows::Win32::Foundation::E_FAIL;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_FIGURE_BEGIN_FILLED,
    D2D1_FIGURE_BEGIN_HOLLOW, D2D1_FIGURE_END_CLOSED, D2D1_FIGURE_END_OPEN, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_CAP_STYLE_ROUND,
    D2D1_DASH_STYLE_SOLID, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_HWND_RENDER_TARGET_PROPERTIES, D2D1_LINE_JOIN_ROUND, D2D1_PRESENT_OPTIONS_NONE,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1_STROKE_STYLE_PROPERTIES, D2D1CreateFactory, ID2D1Bitmap, ID2D1Factory,
    ID2D1HwndRenderTarget, ID2D1PathGeometry, ID2D1SolidColorBrush, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_CONTAINER_TYPE_WOFF2, DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL,
    DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_HIT_TEST_METRICS,
    DWRITE_LINE_SPACING_METHOD_UNIFORM, DWRITE_READING_DIRECTION_LEFT_TO_RIGHT,
    DWRITE_READING_DIRECTION_RIGHT_TO_LEFT, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_TEXT_ALIGNMENT_LEADING, DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TEXT_METRICS,
    DWRITE_TEXT_RANGE, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_UNICODE_RANGE, DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteFactory5, IDWriteFontCollection,
    IDWriteFontFallback, IDWriteInMemoryFontFileLoader, IDWriteTextFormat1, IDWriteTextLayout,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::core::{BOOL, HSTRING, Interface, Result};

use crate::fonts;
use crate::win::shell;
use windows_numerics::Vector2;

use crate::look::Scene;
use crate::ui::theme::Theme;
use crate::ui::{Action, Align, Color, Font, Item, Kind, Measure, Rect, Span, Stroke, Weight};

/// Something that takes a press: a control or a link in a text.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    pub rect: Rect,
    pub action: Action,
    pub radius: f32,
}

/// The result of one paint pass.
pub struct Drawn {
    pub targets: Vec<Target>,
    /// The Direct2D render target was lost and cleared; repaint once to recreate it.
    pub recreate: bool,
}

pub struct Renderer {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    family: HSTRING,
    /// Segoe UI Variable or Segoe UI, for a language our fonts do not draw.
    system: HSTRING,
    /// The launcher's fonts, when they could be loaded.
    own: Option<(IDWriteFontCollection, IDWriteFontFallback)>,
    target: Option<ID2D1HwndRenderTarget>,
    /// The app's icon made for the target, with its side in pixels.
    /// The logo at each size the window draws it (a header and a page's own), made once.
    logos: Vec<(u32, ID2D1Bitmap)>,
    /// The game look's pictures (`look.rs`) at the size in pixels they are drawn at,
    /// made once: scene, evening, width and height.
    pictures: Vec<((Scene, bool, u32, u32), ID2D1Bitmap)>,
    round: ID2D1StrokeStyle,
    pub rtl: bool,
    /// The language's letters are all in our fonts (`Lang::own_font`); else the text is
    /// in Windows' font, so that no word mixes two.
    pub own_font: bool,
}

fn color(c: Color) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: c.r(),
        g: c.g(),
        b: c.b(),
        a: c.a(),
    }
}

fn rect_f(r: Rect) -> D2D_RECT_F {
    D2D_RECT_F {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

fn v(x: f32, y: f32) -> Vector2 {
    Vector2 { X: x, Y: y }
}

fn weight(w: Weight) -> DWRITE_FONT_WEIGHT {
    match w {
        Weight::Regular => DWRITE_FONT_WEIGHT_NORMAL,
        Weight::Semibold => DWRITE_FONT_WEIGHT_SEMI_BOLD,
        Weight::Bold => DWRITE_FONT_WEIGHT_BOLD,
    }
}

/// The text of `spans` as UTF-16, with each span's place in it.
fn wide(spans: &[Span]) -> (Vec<u16>, Vec<DWRITE_TEXT_RANGE>) {
    let mut text = Vec::new();
    let mut ranges = Vec::with_capacity(spans.len());
    for s in spans {
        let start = text.len() as u32;
        text.extend(s.text.encode_utf16());
        ranges.push(DWRITE_TEXT_RANGE {
            startPosition: start,
            length: text.len() as u32 - start,
        });
    }
    (text, ranges)
}

impl Renderer {
    pub fn new() -> Result<Self> {
        // SAFETY: plain factory calls; the objects are reference counted.
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let round = factory.CreateStrokeStyle(
                &D2D1_STROKE_STYLE_PROPERTIES {
                    startCap: D2D1_CAP_STYLE_ROUND,
                    endCap: D2D1_CAP_STYLE_ROUND,
                    dashCap: D2D1_CAP_STYLE_ROUND,
                    lineJoin: D2D1_LINE_JOIN_ROUND,
                    miterLimit: 10.0,
                    dashStyle: D2D1_DASH_STYLE_SOLID,
                    dashOffset: 0.0,
                },
                None,
            )?;
            let own = own_fonts(&dwrite);
            let system = HSTRING::from(Self::pick_family(&dwrite));
            let family = if let Some((latin, _)) = &own {
                family_name(latin, fonts::PUBLIC_SANS)
            } else {
                system.clone()
            };
            Ok(Self {
                factory,
                dwrite,
                family,
                system,
                own,
                target: None,
                logos: Vec::new(),
                pictures: Vec::new(),
                round,
                rtl: false,
                own_font: true,
            })
        }
    }

    /// Windows 11's Segoe UI Variable, or Segoe UI.
    fn pick_family(dwrite: &IDWriteFactory) -> &'static str {
        let mut fonts: Option<IDWriteFontCollection> = None;
        // SAFETY: the collection is written into `fonts`, then only read.
        unsafe {
            if dwrite.GetSystemFontCollection(&mut fonts, false).is_ok()
                && let Some(fonts) = fonts
            {
                let (mut index, mut exists) = (0u32, BOOL(0));
                let name = HSTRING::from("Segoe UI Variable Text");
                if fonts.FindFamilyName(&name, &mut index, &mut exists).is_ok() && exists.as_bool()
                {
                    return "Segoe UI Variable Text";
                }
            }
        }
        "Segoe UI"
    }

    #[allow(clippy::too_many_arguments)]
    fn text_layout(
        &self,
        spans: &[Span],
        font: Font,
        width: f32,
        align: Align,
        wrap: bool,
        own_font: Option<bool>,
    ) -> Result<(IDWriteTextLayout, Vec<DWRITE_TEXT_RANGE>)> {
        let (text, ranges) = wide(spans);
        // SAFETY: DirectWrite copies the text; the format and layout are owned here.
        unsafe {
            let own = self
                .own
                .as_ref()
                .filter(|_| own_font.unwrap_or(self.own_font));
            let format = self.dwrite.CreateTextFormat(
                if own.is_some() {
                    &self.family
                } else {
                    &self.system
                },
                own.map(|(c, _)| c),
                weight(font.weight),
                DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL,
                font.size,
                &HSTRING::from(""),
            )?;
            if let Some((_, fallback)) = own {
                format
                    .cast::<IDWriteTextFormat1>()?
                    .SetFontFallback(fallback)?;
            }
            format.SetReadingDirection(if self.rtl {
                DWRITE_READING_DIRECTION_RIGHT_TO_LEFT
            } else {
                DWRITE_READING_DIRECTION_LEFT_TO_RIGHT
            })?;
            format.SetTextAlignment(match align {
                Align::Start => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::End => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })?;
            // The same line height the layout counts with.
            let line = font.line();
            format.SetLineSpacing(
                DWRITE_LINE_SPACING_METHOD_UNIFORM,
                line,
                (line * 0.78).round(),
            )?;
            if wrap {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP)?;
            } else {
                format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                let sign = self.dwrite.CreateEllipsisTrimmingSign(&format)?;
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                format.SetTrimming(&trimming, &sign)?;
            }
            let layout = self
                .dwrite
                .CreateTextLayout(&text, &format, width.max(1.0), 10_000.0)?;
            for (span, range) in spans.iter().zip(&ranges) {
                if span.bold {
                    layout.SetFontWeight(DWRITE_FONT_WEIGHT_BOLD, *range)?;
                }
                if span.link.is_some() {
                    layout.SetUnderline(true, *range)?;
                }
            }
            Ok((layout, ranges))
        }
    }

    fn metrics(&self, spans: &[Span], font: Font, width: f32, wrap: bool) -> DWRITE_TEXT_METRICS {
        let mut m = DWRITE_TEXT_METRICS::default();
        if let Ok((layout, _)) = self.text_layout(spans, font, width, Align::Start, wrap, None) {
            // SAFETY: writes the metrics into `m`.
            let _ = unsafe { layout.GetMetrics(&mut m) };
        }
        m
    }

    /// Makes the drawing surface for `hwnd` if there is none.
    fn ensure_target(
        &mut self,
        hwnd: HWND,
        width: u32,
        height: u32,
        dpi: u32,
    ) -> Result<ID2D1HwndRenderTarget> {
        if let Some(t) = &self.target {
            return Ok(t.clone());
        }
        // SAFETY: the window outlives the render target, which is dropped with `self`.
        let target = unsafe {
            let t = self.factory.CreateHwndRenderTarget(
                &D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 0.0,
                    dpiY: 0.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                },
                &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                    hwnd,
                    pixelSize: D2D_SIZE_U { width, height },
                    presentOptions: D2D1_PRESENT_OPTIONS_NONE,
                },
            )?;
            t.SetDpi(dpi as f32, dpi as f32);
            t
        };
        self.target = Some(target.clone());
        Ok(target)
    }

    /// The app's icon as a bitmap of `side` pixels on `rt`, made once per size and target.
    fn logo(&mut self, rt: &ID2D1HwndRenderTarget, side: u32) -> Option<ID2D1Bitmap> {
        let side = side.clamp(16, 256);
        if let Some((_, bitmap)) = self.logos.iter().find(|(made, _)| *made == side) {
            return Some(bitmap.clone());
        }
        let pixels = shell::app_icon_pixels(side)?;
        // SAFETY: `pixels` holds `side` rows of `side * 4` bytes, copied by the call.
        let bitmap = unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U {
                    width: side,
                    height: side,
                },
                Some(pixels.as_ptr().cast()),
                side * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                },
            )
            .ok()?
        };
        self.logos.push((side, bitmap.clone()));
        Some(bitmap)
    }

    /// The game look's picture of `scene` as a bitmap of `width` × `height` pixels on
    /// `rt`, made once per size and target.
    fn picture(
        &mut self,
        rt: &ID2D1HwndRenderTarget,
        scene: Scene,
        dark: bool,
        width: u32,
        height: u32,
    ) -> Option<ID2D1Bitmap> {
        let (most_w, most_h) = scene.size();
        let (width, height) = (width.clamp(1, 4 * most_w), height.clamp(1, 4 * most_h));
        let key = (scene, dark, width, height);
        if let Some((_, bitmap)) = self.pictures.iter().find(|(made, _)| *made == key) {
            return Some(bitmap.clone());
        }
        let pixels = png_pixels(scene.png(dark), width, height)?;
        // SAFETY: `pixels` holds `height` rows of `width * 4` bytes, copied by the call.
        let bitmap = unsafe {
            rt.CreateBitmap(
                D2D_SIZE_U { width, height },
                Some(pixels.as_ptr().cast()),
                width * 4,
                &D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                },
            )
            .ok()?
        };
        self.pictures.push((key, bitmap.clone()));
        Some(bitmap)
    }

    pub fn resize(&mut self, width: u32, height: u32, dpi: u32) {
        if let Some(t) = &self.target {
            // SAFETY: plain calls on a live render target.
            unsafe {
                if t.Resize(&D2D_SIZE_U { width, height }).is_err() {
                    self.target = None;
                    self.logos.clear();
                    self.pictures.clear();
                    return;
                }
                t.SetDpi(dpi as f32, dpi as f32);
            }
        }
    }

    fn polygon(&self, points: &[(f32, f32)], closed: bool) -> Result<ID2D1PathGeometry> {
        // SAFETY: the sink is closed before the geometry is used.
        unsafe {
            let geometry = self.factory.CreatePathGeometry()?;
            let sink = geometry.Open()?;
            let (x, y) = points[0];
            sink.BeginFigure(
                v(x, y),
                if closed {
                    D2D1_FIGURE_BEGIN_FILLED
                } else {
                    D2D1_FIGURE_BEGIN_HOLLOW
                },
            );
            for &(x, y) in &points[1..] {
                sink.AddLine(v(x, y));
            }
            sink.EndFigure(if closed {
                D2D1_FIGURE_END_CLOSED
            } else {
                D2D1_FIGURE_END_OPEN
            });
            sink.Close()?;
            Ok(geometry)
        }
    }

    /// Draws the picture; returns what takes presses, in focus order, and whether the
    /// render target was lost and needs a fresh paint.
    pub fn draw(
        &mut self,
        hwnd: HWND,
        size: (u32, u32),
        dpi: u32,
        theme: &Theme,
        items: &[Item],
        focus: Option<Target>,
    ) -> Drawn {
        let mut targets = Vec::new();
        let rt = match self.ensure_target(hwnd, size.0, size.1, dpi) {
            Ok(rt) => rt,
            Err(e) => {
                crate::log::line(&format!("paint_target err=0x{:08x}", e.code().0 as u32));
                return Drawn {
                    targets,
                    recreate: false,
                };
            }
        };
        // Each logo and picture from a bitmap of its own size in device pixels, never
        // stretched.
        let px = |v: f32| (v * dpi as f32 / 96.0).round() as u32;
        let logos: Vec<Option<ID2D1Bitmap>> = items
            .iter()
            .map(|i| match i.kind {
                Kind::Logo => self.logo(&rt, px(i.rect.w)),
                Kind::Picture(scene) => {
                    self.picture(&rt, scene, theme.dark, px(i.rect.w), px(i.rect.h))
                }
                _ => None,
            })
            .collect();
        // SAFETY: drawing calls between BeginDraw and EndDraw on a live render target;
        // every resource is created on it or on its factory.
        let mut recreate = false;
        unsafe {
            rt.BeginDraw();
            rt.Clear(Some(&color(theme.bg)));
            let Ok(brush) = rt.CreateSolidColorBrush(&color(theme.text), None) else {
                let _ = rt.EndDraw(None, None);
                return Drawn {
                    targets,
                    recreate: false,
                };
            };
            for (item, logo) in items.iter().zip(&logos) {
                self.draw_item(&rt, &brush, theme, item, logo.as_ref(), &mut targets);
            }
            if let Some(f) = focus {
                brush.SetColor(&color(theme.focus));
                let r = Rect::new(
                    f.rect.x - 3.0,
                    f.rect.y - 3.0,
                    f.rect.w + 6.0,
                    f.rect.h + 6.0,
                );
                let rounded = D2D1_ROUNDED_RECT {
                    rect: rect_f(r),
                    radiusX: f.radius + 3.0,
                    radiusY: f.radius + 3.0,
                };
                rt.DrawRoundedRectangle(&rounded, &brush, 2.0, None);
            }
            if let Err(e) = rt.EndDraw(None, None) {
                // The device was lost (D2DERR_RECREATE_TARGET): a new one next time.
                crate::log::line(&format!("paint_end err=0x{:08x}", e.code().0 as u32));
                self.target = None;
                self.logos.clear();
                self.pictures.clear();
                recreate = true;
            }
        }
        Drawn { targets, recreate }
    }

    unsafe fn draw_item(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        theme: &Theme,
        item: &Item,
        logo: Option<&ID2D1Bitmap>,
        targets: &mut Vec<Target>,
    ) {
        // A language scrolled out of the list's place is not there at all.
        let Some(seen) = item.visible() else {
            return;
        };
        if let Some(action) = item.action {
            targets.push(Target {
                rect: seen,
                action,
                radius: item.radius,
            });
        }
        // SAFETY: called from `draw`, between BeginDraw and EndDraw.
        unsafe {
            if let Some(clip) = item.clip {
                rt.PushAxisAlignedClip(&rect_f(clip), Default::default());
            }
            self.draw_kind(rt, brush, theme, item, logo, targets);
            if item.clip.is_some() {
                rt.PopAxisAlignedClip();
            }
        }
    }

    /// Draws one item's own kind.
    ///
    /// # Safety
    /// Called from `draw_item`, between BeginDraw and EndDraw.
    unsafe fn draw_kind(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        theme: &Theme,
        item: &Item,
        logo: Option<&ID2D1Bitmap>,
        targets: &mut Vec<Target>,
    ) {
        let r = item.rect;
        // SAFETY: as above.
        unsafe {
            match &item.kind {
                Kind::Box {
                    fill,
                    stroke,
                    radius,
                } => {
                    if let Some(fill) = fill {
                        brush.SetColor(&color(*fill));
                        let rounded = D2D1_ROUNDED_RECT {
                            rect: rect_f(r),
                            radiusX: *radius,
                            radiusY: *radius,
                        };
                        rt.FillRoundedRectangle(&rounded, brush);
                    }
                    if let Some(stroke) = stroke {
                        brush.SetColor(&color(*stroke));
                        let inner = r.inset(0.5);
                        let rounded = D2D1_ROUNDED_RECT {
                            rect: rect_f(inner),
                            radiusX: *radius,
                            radiusY: *radius,
                        };
                        rt.DrawRoundedRectangle(&rounded, brush, 1.0, None);
                    }
                }
                Kind::Text {
                    spans,
                    font,
                    color: c,
                    link,
                    align,
                    wrap,
                    own,
                } => {
                    let Ok((layout, ranges)) =
                        self.text_layout(spans, *font, r.w, *align, *wrap, *own)
                    else {
                        return;
                    };
                    let link_brush = rt.CreateSolidColorBrush(&color(*link), None).ok();
                    for (span, range) in spans.iter().zip(&ranges) {
                        let Some(action) = span.link else { continue };
                        if let Some(lb) = &link_brush {
                            let _ = layout.SetDrawingEffect(lb, *range);
                        }
                        let mut metrics = [DWRITE_HIT_TEST_METRICS::default(); 4];
                        let mut count = 0u32;
                        if layout
                            .HitTestTextRange(
                                range.startPosition,
                                range.length,
                                r.x,
                                r.y,
                                Some(&mut metrics),
                                &mut count,
                            )
                            .is_ok()
                        {
                            for m in &metrics[..(count as usize).min(4)] {
                                targets.push(Target {
                                    rect: Rect::new(m.left - 2.0, m.top, m.width + 4.0, m.height),
                                    action,
                                    radius: 4.0,
                                });
                            }
                        }
                    }
                    brush.SetColor(&color(*c));
                    rt.PushAxisAlignedClip(
                        &rect_f(Rect::new(r.x - 2.0, r.y - 2.0, r.w + 4.0, r.h + 4.0)),
                        Default::default(),
                    );
                    rt.DrawTextLayout(v(r.x, r.y), &layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    rt.PopAxisAlignedClip();
                }
                Kind::Logo | Kind::Picture(_) => {
                    if let Some(bitmap) = logo {
                        rt.DrawBitmap(
                            bitmap,
                            Some(&rect_f(r)),
                            1.0,
                            D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                }
                Kind::Ring { color: c, width } => {
                    brush.SetColor(&color(*c));
                    let inner = r.inset(width / 2.0);
                    let circle = D2D1_ROUNDED_RECT {
                        rect: rect_f(inner),
                        radiusX: inner.w / 2.0,
                        radiusY: inner.h / 2.0,
                    };
                    rt.DrawRoundedRectangle(&circle, brush, *width, None);
                }
                Kind::Tail(c) => {
                    brush.SetColor(&color(*c));
                    let (x, y) = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                    let corners = [(x, r.y), (r.right(), y), (x, r.bottom()), (r.x, y)];
                    if let Ok(shape) = self.polygon(&corners, true) {
                        rt.FillGeometry(&shape, brush, None);
                    }
                }
                Kind::Field {
                    text,
                    font,
                    color: c,
                    caret,
                } => {
                    let spans = [Span::plain(text.as_str())];
                    let Ok((layout, _)) =
                        self.text_layout(&spans, *font, r.w, Align::Start, true, None)
                    else {
                        return;
                    };
                    // Scrolled so the end of what was typed shows.
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let _ = layout.GetMetrics(&mut m);
                    let top = r.y - (m.height - r.h).max(0.0);
                    rt.PushAxisAlignedClip(&rect_f(r), Default::default());
                    brush.SetColor(&color(*c));
                    rt.DrawTextLayout(v(r.x, top), &layout, brush, D2D1_DRAW_TEXT_OPTIONS_NONE);
                    if let Some(cc) = caret {
                        let end = text.encode_utf16().count() as u32;
                        let (mut x, mut y) = (0.0f32, 0.0f32);
                        let mut hit = DWRITE_HIT_TEST_METRICS::default();
                        if layout
                            .HitTestTextPosition(end, false, &mut x, &mut y, &mut hit)
                            .is_ok()
                        {
                            brush.SetColor(&color(*cc));
                            let h = if hit.height > 0.0 {
                                hit.height
                            } else {
                                font.line()
                            };
                            rt.FillRectangle(
                                &rect_f(Rect::new(r.x + x, top + y + 1.0, 1.0, h - 2.0)),
                                brush,
                            );
                        }
                    }
                    rt.PopAxisAlignedClip();
                }
                Kind::Icon { icon, color: c } => {
                    brush.SetColor(&color(*c));
                    self.strokes(rt, brush, r, &icon.strokes(self.rtl));
                }
                Kind::Progress {
                    value,
                    track,
                    fill,
                    phase,
                } => {
                    // A row of blocks, lit from the start edge (ui::blocks).
                    for (block, lit) in crate::ui::blocks(r, *value, *phase, self.rtl) {
                        brush.SetColor(&color(*track));
                        rt.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: rect_f(block),
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            brush,
                        );
                        if let Some(lit) = lit {
                            brush.SetColor(&color(*fill));
                            rt.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT {
                                    rect: rect_f(lit),
                                    radiusX: 2.0,
                                    radiusY: 2.0,
                                },
                                brush,
                            );
                        }
                    }
                }
                Kind::Toggle { on } => {
                    let (bg, knob) = if *on {
                        (theme.accent, theme.accent_contrast)
                    } else {
                        (theme.border_strong, theme.surface)
                    };
                    let radius = r.h / 2.0;
                    brush.SetColor(&color(bg));
                    rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: rect_f(r),
                            radiusX: radius,
                            radiusY: radius,
                        },
                        brush,
                    );
                    let right = *on != self.rtl;
                    let cx = if right {
                        r.right() - radius
                    } else {
                        r.x + radius
                    };
                    brush.SetColor(&color(knob));
                    rt.FillEllipse(
                        &D2D1_ELLIPSE {
                            point: v(cx, r.y + radius),
                            radiusX: radius - 3.0,
                            radiusY: radius - 3.0,
                        },
                        brush,
                    );
                }
                Kind::Checkbox { on } => {
                    let rounded = D2D1_ROUNDED_RECT {
                        rect: rect_f(r),
                        radiusX: 4.0,
                        radiusY: 4.0,
                    };
                    if *on {
                        brush.SetColor(&color(theme.accent));
                        rt.FillRoundedRectangle(&rounded, brush);
                        brush.SetColor(&color(theme.accent_contrast));
                        self.strokes(rt, brush, r, &crate::ui::Icon::Check.strokes(false));
                    } else {
                        brush.SetColor(&color(theme.surface));
                        rt.FillRoundedRectangle(&rounded, brush);
                        brush.SetColor(&color(theme.border_strong));
                        let inner = D2D1_ROUNDED_RECT {
                            rect: rect_f(r.inset(0.75)),
                            radiusX: 4.0,
                            radiusY: 4.0,
                        };
                        rt.DrawRoundedRectangle(&inner, brush, 1.5, None);
                    }
                }
            }
        }
    }

    unsafe fn strokes(
        &self,
        rt: &ID2D1HwndRenderTarget,
        brush: &ID2D1SolidColorBrush,
        r: Rect,
        strokes: &[Stroke],
    ) {
        let k = r.w / 20.0;
        let at = |x: f32, y: f32| (r.x + x * k, r.y + y * k);
        let width = 1.46 * k;
        // SAFETY: called while drawing, on a live render target.
        unsafe {
            for s in strokes {
                match *s {
                    Stroke::Line(a, b, c, d) => {
                        let (x1, y1) = at(a, b);
                        let (x2, y2) = at(c, d);
                        rt.DrawLine(v(x1, y1), v(x2, y2), brush, width, &self.round);
                    }
                    Stroke::Bend(points) => {
                        let pts: Vec<(f32, f32)> = points.iter().map(|&(x, y)| at(x, y)).collect();
                        if let Ok(g) = self.polygon(&pts, false) {
                            rt.DrawGeometry(&g, brush, width, &self.round);
                        }
                    }
                    Stroke::Circle(x, y, radius) => {
                        let (cx, cy) = at(x, y);
                        let e = D2D1_ELLIPSE {
                            point: v(cx, cy),
                            radiusX: radius * k,
                            radiusY: radius * k,
                        };
                        rt.DrawEllipse(&e, brush, width, &self.round);
                    }
                    Stroke::Dot(x, y, radius) => {
                        let (cx, cy) = at(x, y);
                        let e = D2D1_ELLIPSE {
                            point: v(cx, cy),
                            radiusX: radius * k,
                            radiusY: radius * k,
                        };
                        rt.FillEllipse(&e, brush);
                    }
                }
            }
        }
    }
}

impl Measure for Renderer {
    fn width(&self, spans: &[Span], font: Font) -> f32 {
        self.metrics(spans, font, 10_000.0, false)
            .widthIncludingTrailingWhitespace
            .ceil()
    }

    fn height(&self, spans: &[Span], font: Font, width: f32) -> f32 {
        self.metrics(spans, font, width, true).height.ceil()
    }
}

/// One of the launcher's WOFF2 files as a collection of its own: its named weights
/// (Regular, SemiBold, Bold…) are its faces.
///
/// # Safety
/// `loader` is registered with `factory`.
unsafe fn collection(
    factory: &IDWriteFactory5,
    loader: &IDWriteInMemoryFontFileLoader,
    woff2: &[u8],
) -> Result<IDWriteFontCollection> {
    // SAFETY: DirectWrite reads `woff2` during the call; the unpacked fragment is
    // copied out before it is released, and the loader keeps its own copy.
    unsafe {
        let stream = factory.UnpackFontFile(
            DWRITE_CONTAINER_TYPE_WOFF2,
            woff2.as_ptr().cast(),
            woff2.len() as u32,
        )?;
        let size = stream.GetFileSize()?;
        // The fonts in this program unpack to well under this.
        if size == 0 || size > 4 << 20 {
            return Err(windows::core::Error::from_hresult(E_FAIL));
        }
        let mut start = std::ptr::null_mut();
        let mut context = std::ptr::null_mut();
        stream.ReadFileFragment(&mut start, 0, size, &mut context)?;
        let bytes = std::slice::from_raw_parts(start.cast::<u8>(), size as usize).to_vec();
        stream.ReleaseFileFragment(context);
        let file = loader.CreateInMemoryFontFileReference(
            factory,
            bytes.as_ptr().cast(),
            bytes.len() as u32,
            None,
        )?;
        let builder = factory.CreateFontSetBuilder()?;
        builder.AddFontFile(&file)?;
        let set = builder.CreateFontSet()?;
        Ok(factory.CreateFontCollectionFromFontSet(&set)?.into())
    }
}

/// The name DirectWrite gives the family of a font loaded from our files: the shortest
/// of the collection's names, since a variable font's named instances can add names such
/// as "Public Sans Thin" beside "Public Sans"; `fallback` when it has none.
fn family_name(collection: &IDWriteFontCollection, fallback: &str) -> HSTRING {
    let mut best: Option<String> = None;
    // SAFETY: plain reads of reference-counted objects; `name` is sized from the length
    // DirectWrite reports, plus its closing zero.
    unsafe {
        for i in 0..collection.GetFontFamilyCount() {
            let Ok(names) = collection
                .GetFontFamily(i)
                .and_then(|family| family.GetFamilyNames())
            else {
                continue;
            };
            let Ok(len) = names.GetStringLength(0) else {
                continue;
            };
            let mut name = vec![0u16; len as usize + 1];
            if names.GetString(0, &mut name).is_err() {
                continue;
            }
            let name = String::from_utf16_lossy(&name[..len as usize]);
            if !name.is_empty() && best.as_ref().is_none_or(|b| name.len() < b.len()) {
                best = Some(name);
            }
        }
    }
    HSTRING::from(best.as_deref().unwrap_or(fallback))
}

/// The launcher's fonts and the fallback that joins them: Public Sans's Latin part
/// first, its other Latin letters, Golos Text's parts and Noto Sans for
/// their letters, then the system's.
fn own_fonts(dwrite: &IDWriteFactory) -> Option<(IDWriteFontCollection, IDWriteFontFallback)> {
    let factory = dwrite.cast::<IDWriteFactory5>().ok()?;
    // SAFETY: plain factory calls; the objects are reference counted and the loader
    // stays registered for the life of the process.
    unsafe {
        let loader = factory.CreateInMemoryFontFileLoader().ok()?;
        factory.RegisterFontFileLoader(&loader).ok()?;
        let latin = collection(&factory, &loader, fonts::LATIN).ok()?;
        let latin_ext = collection(&factory, &loader, fonts::LATIN_EXT).ok()?;
        let cyrillic = collection(&factory, &loader, fonts::CYRILLIC).ok()?;
        let cyrillic_ext = collection(&factory, &loader, fonts::CYRILLIC_EXT).ok()?;
        let arabic = collection(&factory, &loader, fonts::ARABIC).ok()?;
        let builder = factory.CreateFontFallbackBuilder().ok()?;
        let golos = HSTRING::from(fonts::GOLOS);
        let latin_ext_name = family_name(&latin_ext, fonts::PUBLIC_SANS);
        let noto = HSTRING::from(fonts::NOTO_ARABIC);
        let ranges = |list: &[(u32, u32)]| -> Vec<DWRITE_UNICODE_RANGE> {
            list.iter()
                .map(|&(first, last)| DWRITE_UNICODE_RANGE { first, last })
                .collect()
        };
        builder
            .AddMapping(
                &ranges(fonts::CYRILLIC_RANGES),
                &[golos.as_ptr()],
                &cyrillic,
                None,
                None,
                1.0,
            )
            .ok()?;
        for (list, name, part) in [
            (fonts::LATIN_EXT_RANGES, &latin_ext_name, &latin_ext),
            (fonts::CYRILLIC_EXT_RANGES, &golos, &cyrillic_ext),
        ] {
            builder
                .AddMapping(&ranges(list), &[name.as_ptr()], part, None, None, 1.0)
                .ok()?;
        }
        builder
            .AddMapping(
                &ranges(fonts::ARABIC_RANGES),
                &[noto.as_ptr()],
                &arabic,
                None,
                None,
                1.0,
            )
            .ok()?;
        builder
            .AddMappings(&factory.GetSystemFontFallback().ok()?)
            .ok()?;
        let fallback = builder.CreateFontFallback().ok()?;
        Some((latin, fallback))
    }
}

/// A PNG of ours as premultiplied BGRA pixels, rows from the top, shrunk to `width` ×
/// `height` by Windows' imaging component (Fant's averaging, sharp at every size).
fn png_pixels(png: &[u8], width: u32, height: u32) -> Option<Vec<u8>> {
    let len = usize::try_from(u64::from(width) * u64::from(height) * 4).ok()?;
    let mut pixels = vec![0u8; len];
    // SAFETY: COM calls on objects made here; `CopyPixels` writes at most `pixels.len()`
    // bytes, `height` rows of `width * 4`. The stream reads `png`, which outlives it.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = factory.CreateStream().ok()?;
        stream.InitializeFromMemory(png).ok()?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        // Premultiplied before the shrink, so the edges against the clear parts stay clean.
        let premultiplied = factory.CreateFormatConverter().ok()?;
        premultiplied
            .Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .ok()?;
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler
            .Initialize(
                &premultiplied,
                width,
                height,
                WICBitmapInterpolationModeFant,
            )
            .ok()?;
        scaler
            .CopyPixels(std::ptr::null(), width * 4, &mut pixels)
            .ok()?;
    }
    Some(pixels)
}
