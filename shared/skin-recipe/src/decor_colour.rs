//! Colours of 3D cosmetics: the colours of a skin, and an item's texture
//! turned to them, the same in the skins service (what others see in the game)
//! and in the launcher (what a player tries on).
//!
//! An item's slot map paints each of its pixels red (main), green (second),
//! blue (accent), yellow (glows, kept) or grey (fixed, kept). "Auto" takes the
//! main and second colours from the skin's hair for head items and from its
//! clothes elsewhere, the accent from its most colourful part, each kept in a
//! band of lightness that shows on any skin, and a body item apart from the
//! clothes it hangs on.

pub type Rgb = [f64; 3];

pub fn hsl(c: Rgb) -> Rgb {
    let [r, g, b] = c.map(|v| v / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    if (max - min).abs() < 1e-9 {
        return [0.0, 0.0, l];
    }
    let d = max - min;
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if (max - r).abs() < 1e-9 {
        (g - b) / d + if g < b { 6.0 } else { 0.0 }
    } else if (max - g).abs() < 1e-9 {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l]
}

pub fn rgb(h: Rgb) -> Rgb {
    let [h, s, l] = h;
    if s == 0.0 {
        return [l * 255.0; 3];
    }
    let q = if l < 0.5 {
        l * (1.0 + s)
    } else {
        l + s - l * s
    };
    let p = 2.0 * l - q;
    let f = |mut t: f64| {
        if t < 0.0 {
            t += 1.0;
        }
        if t > 1.0 {
            t -= 1.0;
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    [
        f(h + 1.0 / 3.0) * 255.0,
        f(h) * 255.0,
        f(h - 1.0 / 3.0) * 255.0,
    ]
}

fn dist(a: Rgb, b: Rgb) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// A skin's colours: hair (head) and clothes (body), two each, and its most
/// colourful one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Palette {
    head: [Rgb; 2],
    body: [Rgb; 2],
    accent: Rgb,
}

struct Cluster {
    colour: Rgb,
    sum: Rgb,
    n: usize,
}

fn clusters(pixels: impl Iterator<Item = Rgb>) -> Vec<Cluster> {
    let mut list: Vec<Cluster> = Vec::new();
    for p in pixels {
        if let Some(c) = list.iter_mut().find(|c| dist(c.colour, p) < 36.0) {
            c.n += 1;
            for (sum, v) in c.sum.iter_mut().zip(p) {
                *sum += v;
            }
        } else if list.len() < 256 {
            list.push(Cluster {
                colour: p,
                sum: p,
                n: 1,
            });
        }
    }
    for c in &mut list {
        c.colour = c.sum.map(|v| v / c.n as f64);
    }
    list.sort_by_key(|c| std::cmp::Reverse(c.n));
    list
}

/// The palette of a skin (its first frame), or none when it has too little
/// to go by.
pub fn palette(rgba: &[u8], width: u32, height: u32) -> Option<Palette> {
    let s = (width / 64) as usize;
    if s == 0 || rgba.len() < width as usize * height as usize * 4 {
        return None;
    }
    // A 64×32 skin has no lower half.
    let rows = (height as usize).min(width as usize) / s;
    let w = width as usize;
    let area = |x0: usize, y0: usize, x1: usize, y1: usize| {
        let y1 = y1.min(rows);
        (y0 * s..y1 * s).flat_map(move |y| (x0 * s..x1 * s).map(move |x| (y * w + x) * 4))
    };
    let take = |boxes: &[(usize, usize, usize, usize)]| -> Vec<Rgb> {
        boxes
            .iter()
            .flat_map(|&(a, b, c, d)| area(a, b, c, d))
            .filter(|&i| rgba[i + 3] > 200)
            .map(|i| {
                [
                    f64::from(rgba[i]),
                    f64::from(rgba[i + 1]),
                    f64::from(rgba[i + 2]),
                ]
            })
            .collect()
    };
    let hair = clusters(
        take(&[
            (8, 0, 16, 8),
            (40, 0, 48, 8),
            (0, 8, 32, 10),
            (32, 8, 64, 10),
        ])
        .into_iter(),
    );
    let mut clothes_boxes = vec![(20, 20, 28, 32), (44, 20, 48, 32), (4, 20, 8, 32)];
    if rows >= 48 {
        clothes_boxes.push((20, 36, 28, 48));
    }
    let clothes = clusters(take(&clothes_boxes).into_iter());
    let all = clusters(take(&[(0, 0, 64, 16), (16, 16, 56, 32), (0, 16, 16, 32)]).into_iter());
    let first = |c: &[Cluster]| c.first().map(|c| c.colour);
    let second = |c: &[Cluster]| -> Option<Rgb> {
        let main = first(c)?;
        Some(
            c.iter()
                .find(|x| dist(x.colour, main) > 50.0)
                .map_or_else(|| main.map(|v| (v * 1.35 + 30.0).min(255.0)), |x| x.colour),
        )
    };
    let enough = 3 * s * s;
    let accent = all
        .iter()
        .filter(|c| c.n >= enough)
        .map(|c| {
            let [_, sat, l] = hsl(c.colour);
            (sat * (1.0 - (l - 0.5).abs()), c.colour)
        })
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, c)| c)
        .or_else(|| first(&all))?;
    Some(Palette {
        head: [first(&hair)?, second(&hair)?],
        body: [first(&clothes)?, second(&clothes)?],
        accent,
    })
}

/// Lightness kept where an item can be seen on any skin.
fn band(c: Rgb) -> Rgb {
    let [h, s, l] = hsl(c);
    rgb([h, s, l.clamp(0.3, 0.78)])
}

/// Whether two colours tell apart: another hue, or another lightness.
fn apart(a: Rgb, b: Rgb) -> bool {
    let (x, y) = (hsl(a), hsl(b));
    let dh = (x[0] - y[0]).abs().min(1.0 - (x[0] - y[0]).abs());
    (dh > 0.09 && x[1] > 0.2 && y[1] > 0.2) || (x[2] - y[2]).abs() > 0.28
}

/// Main, second and accent for an item in this slot on a skin of this palette.
pub fn targets(slot: &str, p: &Palette) -> [Rgb; 3] {
    let head = matches!(slot, "head" | "face");
    let [main, second] = if head { p.head } else { p.body };
    let mut out = [band(main), band(second), band(p.accent)];
    if !head && !apart(out[0], p.body[0]) {
        let clothes = p.body[0];
        out[0] = [p.head[0], p.accent, p.head[1], p.body[1]]
            .into_iter()
            .map(band)
            .find(|c| apart(*c, clothes))
            .unwrap_or_else(|| {
                let [h, s, l] = hsl(clothes);
                rgb([h, s, if l > 0.45 { l - 0.35 } else { l + 0.35 }])
            });
    }
    out
}

const KEYS: [[f64; 3]; 5] = [
    [255.0, 0.0, 0.0],
    [0.0, 255.0, 0.0],
    [0.0, 0.0, 255.0],
    [255.0, 255.0, 0.0],
    [128.0, 128.0, 128.0],
];

/// The slot of a pixel of the slot map: 0 main, 1 second, 2 accent, 3 glow,
/// 4 fixed; none where it is see-through.
fn slot_of(p: &[u8]) -> Option<usize> {
    if p[3] < 10 {
        return None;
    }
    let c = [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])];
    (0..KEYS.len()).min_by(|&a, &b| dist(KEYS[a], c).total_cmp(&dist(KEYS[b], c)))
}

/// The item's pixels in these colours, each pixel keeping how much lighter or
/// darker it is than its slot's middle.
pub fn recolour(recolor: [bool; 3], rgba: &mut [u8], slots: &[u8], targets: [Rgb; 3]) {
    let mut mean = [0.0f64; 3];
    let mut count = [0usize; 3];
    for (p, s) in rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(slots.as_chunks::<4>().0.iter())
    {
        if p[3] < 10 {
            continue;
        }
        if let Some(k) = slot_of(s).filter(|k| *k < 3) {
            mean[k] += hsl([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])[2];
            count[k] += 1;
        }
    }
    for k in 0..3 {
        if count[k] > 0 {
            mean[k] /= count[k] as f64;
        }
    }
    let goal = targets.map(hsl);
    for (p, s) in rgba
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip(slots.as_chunks::<4>().0.iter())
    {
        if p[3] < 10 {
            continue;
        }
        let Some(k) = slot_of(s).filter(|k| *k < 3 && recolor[*k]) else {
            continue;
        };
        let l = hsl([f64::from(p[0]), f64::from(p[1]), f64::from(p[2])])[2];
        let [h, sat, tl] = goal[k];
        let c = rgb([h, sat, (tl + l - mean[k]).clamp(0.06, 0.95)]);
        for (out, v) in p.iter_mut().zip(c) {
            *out = v.round().clamp(0.0, 255.0) as u8;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(hair: [u8; 3], clothes: [u8; 3]) -> Vec<u8> {
        let mut rgba = vec![0u8; 64 * 64 * 4];
        for y in 0..64 {
            for x in 0..64 {
                let i = (y * 64 + x) * 4;
                let c = if y < 10 { hair } else { clothes };
                rgba[i..i + 4].copy_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        rgba
    }

    #[test]
    fn back_items_stand_apart_from_the_clothes() {
        let purple = [90, 40, 160];
        let p = palette(&skin([200, 160, 40], purple), 64, 64).unwrap();
        let [main, _, _] = targets("back", &p);
        assert!(apart(main, [90.0, 40.0, 160.0]), "{main:?}");
        // A dark skin gives items that can still be seen.
        let p = palette(&skin([10, 10, 14], [12, 14, 30]), 64, 64).unwrap();
        for c in targets("head", &p).into_iter().chain(targets("back", &p)) {
            assert!(hsl(c)[2] >= 0.29, "{c:?}");
        }
    }

    #[test]
    fn a_see_through_skin_has_no_palette() {
        assert!(palette(&vec![0; 64 * 64 * 4], 64, 64).is_none());
        assert!(palette(&[0; 16], 64, 64).is_none());
        // 64×32 skins are read too.
        assert!(palette(&skin([1, 2, 3], [200, 100, 50])[..64 * 32 * 4], 64, 32).is_some());
    }
}
