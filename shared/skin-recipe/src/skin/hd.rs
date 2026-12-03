//! HD skins and moving ones (stage 5). The same recipe is painted on
//! the 64 grid as always; for 128 or 256 each face is made larger with its
//! staircases rounded (Scale2x, only where cloth, hair and skin meet, never
//! inside a face's features), and then gets what a 64 skin has no room for:
//! a thin line where one thing lies over another, strands in the hair, a
//! weave in the cloth, a pupil with a glint and a lid over each eye. Nothing
//! here is drawn by a model, and the same recipe and size always give the same
//! picture.
//!
//! A moving skin is a strip of whole skins one under another, as players
//! upload them: it blinks, or its eyes glow.

use super::*;

/// The sizes a recipe is drawn in: 64, 128 and 256 (512 is not worth its
/// weight, the design's decision).
pub const SIZES: [usize; 3] = [64, 128, 256];

/// How a skin moves.
pub const ANIMATIONS: [&str; 3] = ["none", "blink", "glow"];

/// Frames and how long each shows, in milliseconds.
pub fn timing(animation: &str) -> Vec<u32> {
    match animation {
        // Open for a while, then shut for a moment.
        "blink" => vec![2600, 140],
        "glow" => vec![140; 8],
        _ => vec![0],
    }
}

/// One cell of a face being made larger: what it is painted with and its tone
/// after the light, or nothing (the outer layer's holes).
type Cell = Option<(Slot, f64)>;

/// What the rounding may change: the large areas, never the eyes, the mouth
/// or what is drawn in white and dark.
fn rounds(cell: Cell) -> bool {
    match cell {
        None => true,
        Some((slot, _)) => matches!(
            slot,
            Slot::Skin | Slot::Hair | Slot::Top | Slot::Top2 | Slot::Bottom | Slot::Shoes
        ),
    }
}

/// Only an outline is rounded: hair, or the outer layer's edge. A pattern's
/// squares and stripes stay square.
fn outline(p: Cell, from: Cell) -> bool {
    let soft = |c: Cell| matches!(c, None | Some((Slot::Hair, _)));
    soft(p) || soft(from)
}

fn slot(cell: Cell) -> Option<Slot> {
    cell.map(|(s, _)| s)
}

/// Scale2x (EPX) on a face: twice as large, with a staircase's corners
/// filled from the two neighbours that agree. Nothing leaks across the face's
/// edge, so a box keeps its square corners.
fn twice(cells: &[Cell], w: usize, h: usize) -> Vec<Cell> {
    let at = |x: usize, y: usize| cells[y * w + x];
    let mut out = vec![None; 4 * w * h];
    for y in 0..h {
        for x in 0..w {
            let p = at(x, y);
            let a = if y > 0 { at(x, y - 1) } else { p };
            let b = if x + 1 < w { at(x + 1, y) } else { p };
            let c = if x > 0 { at(x - 1, y) } else { p };
            let d = if y + 1 < h { at(x, y + 1) } else { p };
            let same = |m: Cell, n: Cell| slot(m) == slot(n);
            let take = |from: Cell, ok: bool| {
                if ok && rounds(p) && rounds(from) && outline(p, from) {
                    from
                } else {
                    p
                }
            };
            let e0 = take(a, same(c, a) && !same(c, d) && !same(a, b));
            let e1 = take(b, same(a, b) && !same(a, c) && !same(b, d));
            let e2 = take(c, same(d, c) && !same(d, b) && !same(c, a));
            let e3 = take(d, same(b, d) && !same(b, a) && !same(d, c));
            let (x2, y2, w2) = (2 * x, 2 * y, 2 * w);
            out[y2 * w2 + x2] = e0;
            out[y2 * w2 + x2 + 1] = e1;
            out[(y2 + 1) * w2 + x2] = e2;
            out[(y2 + 1) * w2 + x2 + 1] = e3;
        }
    }
    out
}

impl Checked {
    /// The skin `size` px wide (64, 128 or 256), frame `frame` of its
    /// `animation`, RGBA. Any other size is drawn at 64.
    pub fn draw_at(&self, size: usize, animation: &str, frame: usize) -> Vec<u8> {
        self.frame_at(size, animation, frame).0
    }

    /// Frame `frame` drawn, and its glow mask: one level (0–15) per
    /// pixel, lit eyes only.
    fn frame_at(&self, size: usize, animation: &str, frame: usize) -> (Vec<u8>, Vec<u8>) {
        let k = match size {
            128 => 2,
            256 => 4,
            _ => 1,
        };
        let mut c = self.paint();
        self.animate(&mut c, animation, frame);
        let glow = if animation == "glow" {
            const RISE: [f64; 8] = [0.0, 0.15, 0.32, 0.5, 0.5, 0.32, 0.15, 0.0];
            RISE[frame % RISE.len()]
        } else {
            0.0
        };
        let n = S * k;
        let step = if self.shaded() { 0.12 } else { 0.09 };
        let mut out = vec![0u8; n * n * 4];
        let mut levels = vec![0u8; n * n];
        // Eyes drawn glowing shine in the dark too; moving ones as they light up.
        let eyes_level = {
            let still = if self.r().eyes == "glow" { 15 } else { 0 };
            let moving = if animation == "glow" {
                9 + (glow / 0.5 * 6.0).round() as u8
            } else {
                0
            };
            still.max(moving)
        };
        for over in [false, true] {
            for part in PARTS {
                for side in SIDES {
                    let (w, h) = c.dims(part, side);
                    let mut cells: Vec<Cell> = Vec::with_capacity(w * h);
                    for v in 0..h {
                        for u in 0..w {
                            cells.push(c.get(over, part, side, u, v).map(|p| {
                                let t = self.light(&c, over, part, side, (u, v), p);
                                (p.slot, f64::from(t))
                            }));
                        }
                    }
                    let (mut fw, mut fh) = (w, h);
                    let mut fine = cells.clone();
                    while fw < w * k {
                        fine = twice(&fine, fw, fh);
                        fw *= 2;
                        fh *= 2;
                    }
                    let (x0, y0, _, _) = rect(part, side, over, c.slim);
                    for y in 0..fh {
                        for x in 0..fw {
                            let Some((s, t)) = fine[y * fw + x] else {
                                continue;
                            };
                            let rgb = if k == 1 {
                                self.rgb(s).shade(t * step)
                            } else {
                                self.detail(
                                    &cells,
                                    &fine,
                                    Face {
                                        over,
                                        part,
                                        side,
                                        w,
                                        h,
                                        k,
                                    },
                                    (x, y),
                                    step,
                                )
                            };
                            // Glowing eyes go toward white and back.
                            let rgb = if s == Slot::Eyes && glow > 0.0 {
                                rgb.mix(WHITE, glow)
                            } else {
                                rgb
                            };
                            let p = (y0 * k + y) * n + x0 * k + x;
                            out[p * 4..p * 4 + 4].copy_from_slice(&[rgb.0, rgb.1, rgb.2, 255]);
                            levels[p] = if s == Slot::Eyes { eyes_level } else { 0 };
                        }
                    }
                }
            }
        }
        (out, levels)
    }

    /// The whole animation as a strip of frames one under another, and how
    /// long each shows.
    pub fn draw_strip(&self, size: usize, animation: &str) -> (Vec<u8>, Vec<u32>) {
        let ms = timing(animation);
        let mut out = Vec::new();
        for frame in 0..ms.len() {
            out.extend(self.draw_at(size, animation, frame));
        }
        (out, ms)
    }

    /// The glow mask of `draw_strip`'s strip, one level per pixel,
    /// or `None` when nothing in it glows.
    pub fn glow_strip(&self, size: usize, animation: &str) -> Option<Vec<u8>> {
        let mut out = Vec::new();
        for frame in 0..timing(animation).len() {
            out.extend(self.frame_at(size, animation, frame).1);
        }
        crate::glow::any(&out).then_some(out)
    }

    /// A frame's change on the 64 grid: the eyes shut. (A glow is a colour,
    /// made in `draw_at`.)
    fn animate(&self, c: &mut Canvas, animation: &str, frame: usize) {
        let (h, f) = (Part::Head, Side::Front);
        let (w, hh) = c.dims(h, f);
        let eyes = |p: Px| matches!(p.slot, Slot::Eyes | Slot::White);
        match animation {
            "blink" if frame == 1 => {
                for v in 0..hh {
                    for u in 0..w {
                        let Some(p) = c.get(false, h, f, u, v) else {
                            continue;
                        };
                        if !eyes(p) {
                            continue;
                        }
                        // The lid's lower edge where the eye was lowest.
                        let lowest = c.get(false, h, f, u, v + 1).is_none_or(|q| !eyes(q));
                        let lid = if lowest {
                            px(Slot::Skin, -3)
                        } else {
                            px(Slot::Skin, -1)
                        };
                        c.put(false, h, f, u, v, lid);
                    }
                }
            }
            _ => {}
        }
    }

    /// One pixel of a face made larger, with the detail its place calls for.
    fn detail(
        &self,
        cells: &[Cell],
        fine: &[Cell],
        face: Face,
        (x, y): (usize, usize),
        step: f64,
    ) -> Rgb {
        let Face {
            over,
            part,
            side,
            w,
            h,
            k,
        } = face;
        let (fw, fh) = (w * k, h * k);
        let Some((s, mut t)) = fine[y * fw + x] else {
            return Rgb(0, 0, 0);
        };
        let (u, v) = (x / k, y / k);
        let (fx, fy) = (x % k, y % k);
        let texel = |u: usize, v: usize| (u < w && v < h).then(|| cells[v * w + u]).flatten();
        let seed = self.r().seed;
        // The light runs smoothly across one colour instead of in steps: the
        // tone between the centres of the four nearest pixels of the same
        // slot on the 64 grid.
        {
            let cx = (x as f64 + 0.5) / k as f64 - 0.5;
            let cy = (y as f64 + 0.5) / k as f64 - 0.5;
            let (bx, by) = (cx.floor(), cy.floor());
            let (ax, ay) = (cx - bx, cy - by);
            let (mut sum, mut weight) = (0.0, 0.0);
            for (dx, dy, wgt) in [
                (0.0, 0.0, (1.0 - ax) * (1.0 - ay)),
                (1.0, 0.0, ax * (1.0 - ay)),
                (0.0, 1.0, (1.0 - ax) * ay),
                (1.0, 1.0, ax * ay),
            ] {
                let (tx, ty) = (bx + dx, by + dy);
                if tx < 0.0 || ty < 0.0 {
                    continue;
                }
                if let Some((n, nt)) = texel(tx as usize, ty as usize)
                    && n == s
                {
                    sum += nt * wgt;
                    weight += wgt;
                }
            }
            if weight > 0.0 {
                t = sum / weight + (t - texel(u, v).map_or(t, |(_, ct)| ct));
            }
        }
        let near = |dx: isize, dy: isize| -> Option<Cell> {
            let nx = x.checked_add_signed(dx)?;
            let ny = y.checked_add_signed(dy)?;
            (nx < fw && ny < fh).then(|| fine[ny * fw + nx])
        };

        // A thin line where this lies over something lower, or over nothing
        // on the outer layer: hair, a hood and clothes get an edge.
        if !matches!(
            s,
            Slot::Eyes | Slot::White | Slot::Dark | Slot::Mouth | Slot::Blush
        ) {
            let under = [(0, -1), (1, 0), (0, 1), (-1, 0)]
                .into_iter()
                .any(|(dx, dy)| match near(dx, dy) {
                    Some(None) => over,
                    Some(Some((n, _))) => n != s && n.rank() < s.rank(),
                    None => false,
                });
            if under {
                t -= 0.9;
            }
        }

        match s {
            Slot::Hair => {
                // Strands: thin columns a little darker or lighter, along the
                // hair (across it on the top).
                let along = if side == Side::Top || side == Side::Bottom {
                    x + y
                } else {
                    x
                };
                let r = hash01(
                    seed,
                    along as i64,
                    part as i64 * 8 + side as i64,
                    i64::from(over),
                );
                if r < 0.28 {
                    t -= 0.55;
                } else if r > 0.86 {
                    t += 0.5;
                }
            }
            Slot::Top | Slot::Top2 | Slot::Bottom if k >= 4 => {
                // A weave too fine to see as dots, seen as cloth.
                if (x + y) % 2 == 0 {
                    t += 0.18;
                }
                // A stitched seam where the two colours of a top meet.
                let seam = [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .any(|(dx, dy)| {
                        matches!(near(dx, dy), Some(Some((n, _))) if n != s
                        && matches!(n, Slot::Top | Slot::Top2 | Slot::Bottom))
                    });
                if seam && (x + y) % 3 == 0 {
                    t += 0.8;
                }
            }
            Slot::Shoes => {
                // A light rim along the top of a shoe.
                if fy == 0 && texel(u, v.wrapping_sub(1)).is_none_or(|(n, _)| n != Slot::Shoes) {
                    t += 0.8;
                }
            }
            Slot::Skin if part == Part::Head && side == Side::Front && !over => {
                // The lid: a darker line just over an eye.
                let eye_below =
                    texel(u, v + 1).is_some_and(|(n, _)| matches!(n, Slot::Eyes | Slot::White));
                if eye_below && fy == k - 1 {
                    t -= 1.6;
                }
            }
            Slot::Eyes if part == Part::Head && side == Side::Front => {
                // A pupil and a glint where the eye has a white beside it.
                let white_left = texel(u.wrapping_sub(1), v).is_some_and(|(n, _)| n == Slot::White);
                let white_right = texel(u + 1, v).is_some_and(|(n, _)| n == Slot::White);
                if white_left || white_right {
                    let top = texel(u, v.wrapping_sub(1)).is_none_or(|(n, _)| n != Slot::Eyes);
                    let inner = if white_left {
                        fx >= k / 2
                    } else {
                        fx < k.div_ceil(2)
                    };
                    if top && fy == 0 && !inner && k >= 2 {
                        return WHITE;
                    }
                    if inner || fy >= k / 2 {
                        t -= 2.2;
                    }
                }
            }
            _ => {}
        }
        self.rgb(s).shade((t * step).clamp(-0.6, 0.5))
    }
}

/// A face of a box on one layer, and how much larger it is drawn.
#[derive(Clone, Copy)]
struct Face {
    over: bool,
    part: Part,
    side: Side,
    w: usize,
    h: usize,
    k: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::skin::tests::recipe;

    #[test]
    fn sixty_four_is_the_skin_as_always() {
        let checked = recipe().check().expect("checked");
        assert_eq!(checked.draw_at(64, "none", 0), checked.draw());
    }

    #[test]
    fn hd_keeps_every_part_where_the_game_reads_it() {
        let checked = recipe().check().expect("checked");
        for size in [128, 256] {
            let rgba = checked.draw_at(size, "none", 0);
            assert_eq!(rgba.len(), size * size * 4);
            let k = size / 64;
            // Where the 64 skin has a pixel, the larger one has the whole block.
            let small = checked.draw();
            for y in 0..64 {
                for x in 0..64 {
                    let a = small[(y * 64 + x) * 4 + 3];
                    for dy in 0..k {
                        for dx in 0..k {
                            let b = rgba[((y * k + dy) * size + x * k + dx) * 4 + 3];
                            if a == 255 && part_of_base(x, y) {
                                assert_eq!(b, 255, "{size} at {x},{y}");
                            }
                        }
                    }
                }
            }
        }
    }

    /// Whether a pixel of the file belongs to the base layer's boxes.
    fn part_of_base(x: usize, y: usize) -> bool {
        PARTS.iter().any(|&part| {
            SIDES.iter().any(|&side| {
                let (rx, ry, w, h) = rect(part, side, false, false);
                (rx..rx + w).contains(&x) && (ry..ry + h).contains(&y)
            })
        })
    }

    #[test]
    fn the_same_recipe_and_size_draw_the_same_picture() {
        let checked = recipe().check().expect("checked");
        assert_eq!(
            checked.draw_at(256, "none", 0),
            checked.draw_at(256, "none", 0)
        );
    }

    #[test]
    fn a_blink_shuts_the_eyes_and_a_glow_lights_them() {
        let checked = recipe().check().expect("checked");
        let (strip, ms) = checked.draw_strip(64, "blink");
        assert_eq!(ms, vec![2600, 140]);
        assert_eq!(strip.len(), 2 * 64 * 64 * 4);
        assert_eq!(&strip[..64 * 64 * 4], checked.draw().as_slice());
        assert_ne!(&strip[64 * 64 * 4..], checked.draw().as_slice());
        let (strip, ms) = checked.draw_strip(128, "glow");
        assert_eq!(ms.len(), 8);
        assert_eq!(strip.len(), 8 * 128 * 128 * 4);
        let frame = |i: usize| &strip[i * 128 * 128 * 4..(i + 1) * 128 * 128 * 4];
        assert_eq!(frame(0), frame(7));
        assert_ne!(frame(0), frame(3));
        let (still, ms) = checked.draw_strip(64, "none");
        assert_eq!((still.len(), ms), (64 * 64 * 4, vec![0]));
    }

    #[test]
    fn lit_eyes_glow_in_the_dark() {
        let mut r = recipe();
        r.eyes = "normal".into();
        let checked = r.check().expect("checked");
        assert_eq!(checked.glow_strip(64, "none"), None);
        assert_eq!(checked.glow_strip(64, "blink"), None);
        // Moving glowing eyes: a mask per frame, brighter as they light up.
        let mask = checked.glow_strip(128, "glow").expect("a mask");
        assert_eq!(mask.len(), 8 * 128 * 128);
        let frame = |i: usize| &mask[i * 128 * 128..(i + 1) * 128 * 128];
        let top = |i: usize| frame(i).iter().copied().max().unwrap_or(0);
        assert_eq!((top(0), top(3), top(7)), (9, 15, 9));
        // Only the eyes: a few pixels of the face's front.
        let lit = frame(3).iter().filter(|&&l| l > 0).count();
        assert!(lit > 0 && lit < 64 * 4, "{lit}");
        // Eyes drawn glowing glow still.
        r.eyes = "glow".into();
        let checked = r.check().expect("checked");
        let mask = checked.glow_strip(64, "none").expect("a mask");
        assert_eq!(mask.iter().copied().max(), Some(15));
        assert_eq!(mask.len(), 64 * 64);
    }
}
