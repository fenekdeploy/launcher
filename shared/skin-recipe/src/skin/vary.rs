//! The seed's variants of each part (look 1). A recipe names a hoodie; its
//! seed then picks which of two or three hoodies it is: a zip or longer
//! strings, a ribbed or a coloured hem, rolled sleeves, a parting on the
//! other side, a dyed streak, a band on the hat, ripped knees, the weave of
//! the cloth. Most parts can also be drawn turned left for right. A recipe
//! of look 0 is drawn as before, pixel for pixel.

use super::{ARM_PARTS, Canvas, Checked, LEG_PARTS, Part, Px, Side, Slot, hash01, outer, px};

/// The newest look: what new recipes are drawn with.
pub const LOOK: u8 = 1;

// What a choice is for: each has its own throw of the seed.
pub(super) const FACE: i64 = 1;
pub(super) const TOP: i64 = 2;
pub(super) const HAIR: i64 = 3;
pub(super) const HAT: i64 = 4;
pub(super) const EXTRA: i64 = 5;
const NECK: i64 = 10;
const CUFF: i64 = 11;
const HEM: i64 = 12;
const LEGS: i64 = 20;
const ONE_LEG: i64 = 21;
const SHOES: i64 = 30;
const FRINGE: i64 = 40;
const PARTING: i64 = 41;
const STREAK: i64 = 42;
const STREAK_AT: i64 = 43;
const BAND: i64 = 50;
const WEAVE_TOP: i64 = 60;
const WEAVE_BOTTOM: i64 = 61;

impl Checked {
    fn varies(&self) -> bool {
        self.r().v >= 1
    }

    /// One of `n` for `what`, by the seed; always 0 in look 0.
    pub(super) fn choice(&self, what: i64, n: usize) -> usize {
        if !self.varies() || n < 2 {
            return 0;
        }
        let x = hash01(self.r().seed, what, 7, 0x5eed);
        ((x * n as f64) as usize).min(n - 1)
    }

    /// Whether the part `what` is drawn turned left for right.
    pub(super) fn flips(&self, what: i64) -> bool {
        self.choice(what, 2) == 1
    }

    /// The neck, the sleeves' ends and the hem of the top.
    pub(super) fn top_detail(&self, c: &mut Canvas) {
        let kind = self.r().top.as_str();
        if !self.varies() || kind == "none" {
            return;
        }
        let b = Part::Body;
        let f = Side::Front;
        let is_top = |c: &Canvas, part: Part, side: Side, u: usize, v: usize| {
            c.get(false, part, side, u, v)
                .is_some_and(|p| p.slot == Slot::Top)
        };
        let set_top = |c: &mut Canvas, part: Part, side: Side, u: usize, v: usize, p: Px| {
            if is_top(c, part, side, u, v) {
                c.put(false, part, side, u, v, p);
            }
        };
        match (kind, self.choice(NECK, 3)) {
            // A V-neck.
            ("tshirt" | "longsleeve" | "sweater" | "dress" | "tank", 1) => {
                for u in [3, 4] {
                    c.put(false, b, f, u, 1, px(Slot::Skin, 0));
                }
            }
            // A ringed neck in the second colour.
            ("tshirt" | "longsleeve" | "dress" | "tank", 2) => {
                let (from, to) = if kind == "tank" { (1, 7) } else { (2, 6) };
                for u in [from, to - 1] {
                    set_top(c, b, f, u, 0, px(Slot::Top2, 0));
                }
                for u in from + 1..to - 1 {
                    set_top(c, b, f, u, 1, px(Slot::Top2, 0));
                }
            }
            // A raised collar.
            ("jacket" | "coat" | "suit" | "uniform", 1) => {
                c.around(true, b, 0..1, |_, side, u, _| {
                    (side != Side::Front || !(2..6).contains(&u)).then_some(px(Slot::Top, 1))
                });
            }
            // Lapels in the second colour.
            ("jacket" | "coat" | "uniform" | "vest", 2) => {
                for v in 1..3 {
                    set_top(c, b, f, 2, v, px(Slot::Top2, 0));
                    set_top(c, b, f, 5, v, px(Slot::Top2, 0));
                }
            }
            // A zip down the front.
            ("hoodie", 1) => {
                for v in 1..12 {
                    set_top(c, b, f, 3, v, px(Slot::Accent, if v == 1 { 1 } else { -1 }));
                }
            }
            // Longer strings with tips.
            ("hoodie", 2) => {
                for u in [3, 4] {
                    c.put(false, b, f, u, 4, px(Slot::Top2, 0));
                    c.put(false, b, f, u, 5, px(Slot::Accent, 0));
                }
            }
            // Shoulder plates.
            ("armor", 1 | 2) => {
                for arm in ARM_PARTS {
                    let rows = if self.choice(NECK, 3) == 1 { 3 } else { 2 };
                    c.around(true, arm, 0..rows, |_, _, _, v| {
                        Some(px(Slot::Top, if v == 0 { 2 } else { 0 }))
                    });
                    c.cap(true, arm, Side::Top, px(Slot::Top, 2));
                }
            }
            // A patch on the shoulder.
            ("spacesuit", 1 | 2) => {
                let arm = if self.choice(NECK, 3) == 1 {
                    Part::RArm
                } else {
                    Part::LArm
                };
                let side = outer(arm);
                for v in 1..4 {
                    for u in 1..3 {
                        let slot = if (u + v) % 2 == 0 {
                            Slot::Top2
                        } else {
                            Slot::Accent
                        };
                        c.put(false, arm, side, u, v, px(slot, 0));
                    }
                }
            }
            _ => {}
        }
        let rows = self.sleeves();
        let plain_sleeves = !matches!(kind, "armor" | "robe" | "kimono" | "spacesuit" | "vest");
        match self.choice(CUFF, 3) {
            // Cuffs in the second colour.
            1 if rows > 0 && plain_sleeves => {
                for arm in ARM_PARTS {
                    for (side, u) in c.ring(arm) {
                        set_top(c, arm, side, u, rows - 1, px(Slot::Top2, 0));
                    }
                }
            }
            // Sleeves rolled up to the elbow.
            2 if rows == 12
                && matches!(
                    kind,
                    "longsleeve" | "hoodie" | "sweater" | "jacket" | "uniform"
                ) =>
            {
                for arm in ARM_PARTS {
                    for (side, u) in c.ring(arm) {
                        for v in 8..12 {
                            c.put(false, arm, side, u, v, px(Slot::Skin, 0));
                        }
                        c.put(false, arm, side, u, 7, px(Slot::Top, 1));
                    }
                    c.cap(false, arm, Side::Bottom, px(Slot::Skin, -1));
                }
            }
            // Sleeves one row longer.
            2 if rows == 4 => {
                for arm in ARM_PARTS {
                    for (side, u) in c.ring(arm) {
                        c.put(false, arm, side, u, 3, px(Slot::Top, 0));
                        c.put(false, arm, side, u, 4, px(Slot::Top, -1));
                    }
                }
            }
            _ => {}
        }
        if matches!(
            kind,
            "dress" | "robe" | "coat" | "kimono" | "armor" | "spacesuit"
        ) {
            return;
        }
        match self.choice(HEM, 3) {
            // A hem band in the second colour.
            1 => {
                for (side, u) in c.ring(b) {
                    if c.get(false, b, side, u, 11)
                        .is_some_and(|p| matches!(p.slot, Slot::Top | Slot::Top2))
                    {
                        c.put(false, b, side, u, 11, px(Slot::Top2, -1));
                    }
                }
            }
            // A ribbed hem.
            2 => {
                for (k, (side, u)) in c.ring(b).into_iter().enumerate() {
                    set_top(c, b, side, u, 11, px(Slot::Top, -1));
                    if k % 2 == 0 {
                        set_top(c, b, side, u, 10, px(Slot::Top, -1));
                    }
                }
            }
            _ => {}
        }
    }

    /// Turned-up legs, a stripe down the side, a torn knee, a longer skirt.
    pub(super) fn bottom_detail(&self, c: &mut Canvas) {
        if !self.varies() {
            return;
        }
        let kind = self.r().bottom.as_str();
        let choice = self.choice(LEGS, 3);
        let torn = if self.choice(ONE_LEG, 2) == 0 {
            Part::RLeg
        } else {
            Part::LLeg
        };
        let is_bottom = |c: &Canvas, leg: Part, side: Side, u: usize, v: usize| {
            c.get(false, leg, side, u, v)
                .is_some_and(|p| p.slot == Slot::Bottom)
        };
        for leg in LEG_PARTS {
            let out = outer(leg);
            match (kind, choice) {
                ("pants" | "jeans" | "cargo" | "overalls", 1) => {
                    for (side, u) in c.ring(leg) {
                        c.put(false, leg, side, u, 8, px(Slot::Bottom, 1));
                        c.put(false, leg, side, u, 9, px(Slot::Bottom, 0));
                    }
                }
                ("pants" | "leggings" | "cargo" | "shorts", 2) => {
                    for v in 0..12 {
                        if is_bottom(c, leg, out, 2, v) {
                            c.put(false, leg, out, 2, v, px(Slot::Accent, 0));
                        }
                    }
                }
                ("jeans", 2) if leg == torn => {
                    for u in 1..3 {
                        c.put(false, leg, Side::Front, u, 5, px(Slot::Bottom, 1));
                        c.put(false, leg, Side::Front, u, 6, px(Slot::Skin, 0));
                        c.put(false, leg, Side::Front, u, 7, px(Slot::Bottom, 1));
                    }
                }
                ("shorts", 1) => {
                    for (side, u) in c.ring(leg) {
                        for v in 4..7 {
                            c.put(false, leg, side, u, v, px(Slot::Bottom, 0));
                        }
                        c.put(false, leg, side, u, 4, px(Slot::Bottom, 0));
                        c.put(false, leg, side, u, 6, px(Slot::Bottom, -1));
                    }
                }
                ("skirt", 1) => {
                    c.around(true, leg, 5..8, |_, _, u, v| {
                        if v == 7 && u % 2 == 0 {
                            None
                        } else {
                            Some(px(Slot::Bottom, if u % 2 == 1 { -1 } else { 0 }))
                        }
                    });
                }
                ("skirt", 2) => {
                    c.around(true, leg, 0..1, |_, _, _, _| Some(px(Slot::Accent, 0)));
                }
                ("armor", 1 | 2) => {
                    for u in 0..4 {
                        c.put(false, leg, Side::Front, u, 5, px(Slot::Accent, 1));
                        c.put(false, leg, Side::Front, u, 6, px(Slot::Accent, -1));
                    }
                }
                _ => {}
            }
        }
    }

    /// A dark sole, coloured laces, laced or turned-down boots.
    pub(super) fn shoes_detail(&self, c: &mut Canvas) {
        if !self.varies() {
            return;
        }
        let kind = self.r().shoes.as_str();
        let top = match kind {
            "boots" => 9,
            "high_boots" => 6,
            _ => 10,
        };
        for leg in LEG_PARTS {
            match (kind, self.choice(SHOES, 3)) {
                ("sneakers", 1) => {
                    for (side, u) in c.ring(leg) {
                        c.put(false, leg, side, u, 11, px(Slot::Dark, 0));
                    }
                }
                ("sneakers", 2) => {
                    for u in 1..3 {
                        c.put(false, leg, Side::Front, u, 10, px(Slot::Accent, 0));
                    }
                }
                ("boots" | "high_boots", 1) => {
                    for v in top + 1..11 {
                        for u in 1..3 {
                            if (u + v) % 2 == 0 {
                                c.put(false, leg, Side::Front, u, v, px(Slot::Accent, -1));
                            }
                        }
                    }
                }
                ("boots" | "high_boots", 2) => {
                    for (side, u) in c.ring(leg) {
                        c.put(false, leg, side, u, top, px(Slot::Accent, 0));
                    }
                }
                _ => {}
            }
        }
    }

    /// On hair alone (drawn on a canvas of its own): a jagged fringe, a
    /// parting, a lighter or a dyed streak.
    pub(super) fn hair_detail(&self, c: &mut Canvas) {
        let kind = self.r().hair.as_str();
        if !self.varies() || matches!(kind, "none" | "mohawk" | "buzz") {
            return;
        }
        let h = Part::Head;
        let f = Side::Front;
        let hair_at = |c: &Canvas, over: bool, side: Side, u: usize, v: usize| {
            c.get(over, h, side, u, v)
                .is_some_and(|p| p.slot == Slot::Hair)
        };
        // How far the fringe comes down in each column.
        let reach =
            |c: &Canvas, u: usize| (0..8).take_while(|&v| hair_at(c, false, f, u, v)).count();
        match self.choice(FRINGE, 3) {
            // Jagged: every other column a pixel longer.
            1 => {
                let odd = self.r().seed as usize % 2;
                for u in 1..7 {
                    let n = reach(c, u);
                    if u % 2 == odd && (2..4).contains(&n) {
                        c.put(false, h, f, u, n - 1, px(Slot::Hair, 0));
                        c.put(false, h, f, u, n, px(Slot::Hair, -1));
                    }
                }
            }
            // A parting: one column of the fringe left bare, a line over the top.
            2 => {
                let at = 2 + self.choice(PARTING, 4);
                for v in 1..reach(c, at) {
                    c.clear(false, h, f, at, v);
                }
                for v in 4..8 {
                    if hair_at(c, false, Side::Top, at, v) {
                        c.put(false, h, Side::Top, at, v, px(Slot::Hair, -2));
                    }
                }
            }
            _ => {}
        }
        let streak = match self.choice(STREAK, 4) {
            2 => px(Slot::Hair, 2),
            3 => px(Slot::Accent, 0),
            _ => return,
        };
        let at = 1 + self.choice(STREAK_AT, 6);
        for over in [false, true] {
            for side in [f, Side::Top] {
                for v in 0..8 {
                    if hair_at(c, over, side, at, v) {
                        c.put(over, h, side, at, v, streak);
                    }
                }
            }
        }
    }

    /// On a hat alone: a band or a badge in the second colour.
    pub(super) fn hat_detail(&self, c: &mut Canvas) {
        let kind = self.r().headwear.as_str();
        if !self.varies()
            || !matches!(
                kind,
                "cap" | "beanie" | "wizard_hat" | "straw_hat" | "bandana" | "helmet"
            )
        {
            return;
        }
        let h = Part::Head;
        let accent_at = |c: &Canvas, side: Side, u: usize, v: usize| {
            c.get(true, h, side, u, v)
                .is_some_and(|p| p.slot == Slot::Accent)
        };
        // The hat's lowest row on the front.
        let Some(low) = (0..8)
            .rev()
            .find(|&v| (0..8).any(|u| accent_at(c, Side::Front, u, v)))
        else {
            return;
        };
        match self.choice(BAND, 3) {
            1 => {
                for side in [Side::Front, Side::Right, Side::Back, Side::Left] {
                    for u in 0..8 {
                        if accent_at(c, side, u, low) {
                            c.put(true, h, side, u, low, px(Slot::Top2, 0));
                        }
                    }
                }
            }
            2 if low >= 1 => {
                let at = low.saturating_sub(1);
                for u in 3..5 {
                    if accent_at(c, Side::Front, u, at) {
                        c.put(true, h, Side::Front, u, at, px(Slot::Top2, 1));
                    }
                }
            }
            _ => {}
        }
    }

    /// The cloth's weave in the shaded style: smooth, ribbed, grained or
    /// twilled, a tone up or down on a few pixels.
    pub(super) fn weave(&self, part: Part, side: Side, (u, v): (usize, usize), slot: Slot) -> i8 {
        if !self.varies() || part == Part::Head {
            return 0;
        }
        let r = self.r();
        let kind = if slot == Slot::Bottom {
            if matches!(r.bottom.as_str(), "armor" | "jeans") {
                return 0;
            }
            [0, 2, 3][self.choice(WEAVE_BOTTOM, 3)]
        } else {
            if matches!(r.top.as_str(), "armor" | "spacesuit" | "sweater") {
                return 0;
            }
            self.choice(WEAVE_TOP, 4)
        };
        match kind {
            1 => -i8::from(u % 3 == 2),
            2 => {
                let n = hash01(
                    r.seed,
                    u as i64,
                    v as i64,
                    300 + part as i64 * 8 + side as i64,
                );
                if n < 0.12 {
                    -1
                } else if n > 0.94 {
                    1
                } else {
                    0
                }
            }
            3 => -i8::from((u + v) % 4 == 0),
            _ => 0,
        }
    }
}
