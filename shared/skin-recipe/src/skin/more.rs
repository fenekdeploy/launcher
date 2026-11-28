//! The parts that came after the first library: ears, wings, tails, a thing
//! on one side only, three hats and four things to carry. A skin has no
//! geometry of its own for wings or a tail, so they lie on the outer layer of
//! the back, as players draw them: the wings over the backs of the arms too,
//! the tail over the backs of the legs.

use super::{Canvas, Checked, Part, Side, Slot, hash01, outer, px, size};

/// A wing's half from its outer edge (column 0) to the middle of the back,
/// row by row from the shoulders: `#` cloth or feather, `+` a lighter one,
/// `-` a darker one, `o` a spot in the second colour.
const ANGEL: [&str; 12] = [
    "....-###", "..-#####", ".-######", "-#+#####", "-#+#####", ".-#+####", "..-#+###", "...-#+##",
    "....-###", ".....-##", "......-#", "........",
];
const BAT: [&str; 12] = [
    "-.......", "--....--", "-#-.-###", "-##-####", "-###-###", "-#.-####", "-..-.###", "....-.##",
    "......-#", "........", "........", "........",
];
const FAIRY: [&str; 12] = [
    "..-##-..", ".-#oo#-.", "-#o##o#.", "-#o##o#.", ".-####-.", "..-##-..", "..-##-..", ".-#o#-..",
    ".-##-...", "..--....", "........", "........",
];

/// A tail on the lower back, eight wide, from the body's row `from` on and
/// down over the legs: `#` fur or scale, `w` a white tip, `-` a darker edge,
/// `s` a spine in the second colour.
struct TailShape {
    from: usize,
    rows: &'static [&'static str],
}

const FOX: TailShape = TailShape {
    from: 7,
    rows: &[
        "...##...", "..-##-..", "..####..", ".-####-.", ".######.", ".-####-.", ".-####-.",
        "..wwww..", "..-ww-..", "...ww...",
    ],
};
const CAT: TailShape = TailShape {
    from: 3,
    rows: &[
        ".....-..", "......#.", "......#.", "......#.", ".....#..", ".....#..", "....#...",
        "....#...", "...##...",
    ],
};
const DEVIL: TailShape = TailShape {
    from: 10,
    rows: &[
        "...#....", "...#....", "....#...", "....#...", "....#...", "...#....", "..###...",
        "..-#-...", "...-....",
    ],
};
const DRAGON: TailShape = TailShape {
    from: 7,
    rows: &[
        "...ss...", "..#ss#..", ".-#ss#-.", ".##ss##.", "..#ss#..", "..#ss#..", "..-ss-..",
        "...s#...", "...##...", "....#...", "....-...",
    ],
};

impl Checked {
    /// The side a one-sided thing is on, by the seed (in every look).
    fn one_side(&self, arm: bool) -> Part {
        let right = hash01(self.r().seed, 91, 3, 17) < 0.5;
        match (arm, right) {
            (true, true) => Part::RArm,
            (true, false) => Part::LArm,
            (false, true) => Part::RLeg,
            (false, false) => Part::LLeg,
        }
    }

    pub(super) fn ears(&self, c: &mut Canvas) {
        let h = Part::Head;
        let fur = |t: i8| px(Slot::Hair, t);
        let inner = px(Slot::Blush, 0);
        match self.r().ears.as_str() {
            // Long and pointed, back and up along the sides, in the skin.
            "elf" => {
                let ear = [
                    (5, 5),
                    (4, 5),
                    (4, 4),
                    (3, 4),
                    (3, 3),
                    (2, 3),
                    (2, 2),
                    (1, 2),
                    (1, 1),
                ];
                for side in [Side::Right, Side::Left] {
                    for (k, &(u, v)) in ear.iter().enumerate() {
                        // The side's columns run from the back on the right
                        // and from the front on the left.
                        let u = if side == Side::Right { u } else { 7 - u };
                        let p = if k == 1 || k == 3 {
                            inner
                        } else {
                            px(Slot::Skin, if v == 1 { 1 } else { 0 })
                        };
                        c.put(true, h, side, u, v, p);
                    }
                }
            }
            "fox" | "bear" => {
                let fox = self.r().ears == "fox";
                let (wide, high) = if fox { (3, 4) } else { (2, 3) };
                for (from, to) in [(0, wide), (8 - wide, 8)] {
                    for u in from..to {
                        c.put(true, h, Side::Front, u, 0, fur(0));
                        for v in 8 - high..8 {
                            c.put(
                                true,
                                h,
                                Side::Top,
                                u,
                                v,
                                fur(if v == 8 - high { -1 } else { 0 }),
                            );
                        }
                    }
                }
                c.put(true, h, Side::Front, 0, 1, fur(-1));
                c.put(true, h, Side::Front, 7, 1, fur(-1));
                let insides = if fox { [1, 6] } else { [0, 7] };
                for u in insides {
                    c.put(
                        true,
                        h,
                        Side::Front,
                        u,
                        0,
                        if fox { px(Slot::White, 0) } else { inner },
                    );
                }
                if fox {
                    // Dark tips.
                    c.put(true, h, Side::Top, 0, 4, fur(-2));
                    c.put(true, h, Side::Top, 7, 4, fur(-2));
                }
            }
            // Long ears lying back over the top and falling down the back.
            "bunny" => {
                for u in [1, 2, 5, 6] {
                    let inside = u == 2 || u == 5;
                    c.put(true, h, Side::Front, u, 0, fur(1));
                    for v in 0..8 {
                        let p = if inside && (1..7).contains(&v) {
                            inner
                        } else {
                            fur(0)
                        };
                        c.put(true, h, Side::Top, u, v, p);
                    }
                    for v in 0..3 {
                        c.put(
                            true,
                            h,
                            Side::Back,
                            7 - u,
                            v,
                            fur(if v == 2 { -1 } else { 0 }),
                        );
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn wings(&self, c: &mut Canvas) {
        let (shape, slot) = match self.r().wings.as_str() {
            "angel" => (&ANGEL, Slot::White),
            "bat" => (&BAT, Slot::Accent),
            "fairy" => (&FAIRY, Slot::Accent),
            _ => return,
        };
        let (aw, _, _) = size(Part::LArm, c.slim);
        // The back from behind: the left arm, the body, the right arm.
        let width = 2 * aw + 8;
        let at = |x: usize| -> (Part, usize) {
            if x < aw {
                (Part::LArm, x)
            } else if x < aw + 8 {
                (Part::Body, x - aw)
            } else {
                (Part::RArm, x - aw - 8)
            }
        };
        let skip = 8 - (aw + 4);
        for (v, row) in shape.iter().enumerate() {
            for (k, ch) in row.bytes().enumerate().skip(skip) {
                let p = match ch {
                    b'#' => px(slot, 0),
                    b'+' => px(slot, 1),
                    b'-' => px(slot, -1),
                    b'o' => px(Slot::Top2, 0),
                    _ => continue,
                };
                let x = k - skip;
                for x in [x, width - 1 - x] {
                    let (part, u) = at(x);
                    c.put(true, part, Side::Back, u, v, p);
                }
            }
        }
    }

    pub(super) fn tail(&self, c: &mut Canvas) {
        let (shape, slot) = match self.r().tail.as_str() {
            "fox" => (&FOX, Slot::Hair),
            "cat" => (&CAT, Slot::Hair),
            "devil" => (&DEVIL, Slot::Accent),
            "dragon" => (&DRAGON, Slot::Accent),
            _ => return,
        };
        for (k, row) in shape.rows.iter().enumerate() {
            let v = shape.from + k;
            for (x, ch) in row.bytes().enumerate() {
                let p = match ch {
                    b'#' => px(slot, 0),
                    b'-' => px(slot, -1),
                    b'w' => px(Slot::White, 0),
                    b's' => px(Slot::Top2, 0),
                    _ => continue,
                };
                // On the body, then on the legs: from behind the left leg
                // is on the left.
                if v < 12 {
                    c.put(true, Part::Body, Side::Back, x, v, p);
                } else if x < 4 {
                    c.put(true, Part::LLeg, Side::Back, x, v - 12, p);
                } else {
                    c.put(true, Part::RLeg, Side::Back, x - 4, v - 12, p);
                }
            }
        }
    }

    pub(super) fn odd(&self, c: &mut Canvas) {
        let kind = self.r().odd.as_str();
        let arm = self.one_side(true);
        let leg = self.one_side(false);
        let a = |t: i8| Some(px(Slot::Accent, t));
        match kind {
            "one_glove" => {
                c.around(false, arm, 9..12, |_, _, _, v| {
                    a(if v == 9 { 1 } else { 0 })
                });
                c.cap(false, arm, Side::Bottom, px(Slot::Accent, -1));
            }
            "arm_band" => {
                c.around(false, arm, 2..4, |_, _, _, v| {
                    a(if v == 2 { 0 } else { -1 })
                });
            }
            "shoulder_pad" => {
                c.around(true, arm, 0..3, |_, _, _, v| a(1 - v as i8));
                c.cap(true, arm, Side::Top, px(Slot::Accent, 2));
            }
            "bandage" => {
                c.around(false, arm, 5..9, |k, _, _, v| {
                    Some(px(Slot::White, if (k + v) % 3 == 0 { -1 } else { 0 }))
                });
            }
            "knee_pad" => {
                c.around(false, leg, 5..8, |_, side, _, v| {
                    (side != Side::Back).then_some(px(Slot::Accent, if v == 6 { 1 } else { -1 }))
                });
            }
            "watch" => {
                c.around(false, arm, 9..10, |_, _, _, _| Some(px(Slot::Dark, 0)));
                c.put(false, arm, Side::Front, 1, 9, px(Slot::Accent, 2));
            }
            _ => {}
        }
    }

    pub(super) fn more_headwear(&self, c: &mut Canvas) {
        let h = Part::Head;
        let all = [Side::Front, Side::Right, Side::Back, Side::Left];
        match self.r().headwear.as_str() {
            // A white toque, puffed at the top.
            "chef_hat" => {
                c.cap(true, h, Side::Top, px(Slot::White, 1));
                for side in all {
                    for u in 0..8 {
                        for v in 0..4 {
                            let t = match v {
                                0 => i8::from(u % 3 != 1),
                                3 => -1,
                                _ => 0,
                            };
                            c.put(true, h, side, u, v, px(Slot::White, t));
                        }
                    }
                }
            }
            // A dark three-cornered hat with an edge in the accent.
            "pirate_hat" => {
                c.cap(true, h, Side::Top, px(Slot::Dark, 1));
                for side in all {
                    for u in 0..8 {
                        for v in 0..3 {
                            let p = if v == 2 {
                                px(Slot::Accent, 0)
                            } else {
                                px(Slot::Dark, i8::from(v == 0))
                            };
                            c.put(true, h, side, u, v, p);
                        }
                    }
                }
                for u in [0, 7] {
                    c.put(true, h, Side::Front, u, 3, px(Slot::Dark, -1));
                }
                c.put(true, h, Side::Front, 3, 1, px(Slot::White, 0));
                c.put(true, h, Side::Front, 4, 1, px(Slot::White, 0));
            }
            // A top hat: dark, with a band in the accent.
            "top_hat" => {
                c.cap(true, h, Side::Top, px(Slot::Dark, 1));
                for side in all {
                    for u in 0..8 {
                        for v in 0..3 {
                            let p = if v == 1 {
                                px(Slot::Accent, 0)
                            } else {
                                px(Slot::Dark, if v == 0 { 1 } else { -1 })
                            };
                            c.put(true, h, side, u, v, p);
                        }
                    }
                }
            }
            _ => {}
        }
    }

    pub(super) fn more_extra(&self, c: &mut Canvas) {
        let b = Part::Body;
        let a = |t: i8| px(Slot::Accent, t);
        match self.r().extra.as_str() {
            // A strap from one shoulder to the other hip and a bag there.
            "satchel" => {
                for v in 0..9 {
                    let u = 7 - v * 7 / 8;
                    c.put(true, b, Side::Front, u, v, a(-1));
                    c.put(true, b, Side::Back, 7 - u, v, a(-1));
                }
                for v in 8..12 {
                    for u in 0..3 {
                        c.put(true, b, Side::Front, u, v, a(if v == 8 { 1 } else { 0 }));
                    }
                    for u in 0..3 {
                        c.put(
                            true,
                            b,
                            Side::Right,
                            u + 1,
                            v,
                            a(if v == 8 { 1 } else { -1 }),
                        );
                    }
                }
            }
            // A belt with pouches.
            "tool_belt" => {
                c.around(true, b, 9..10, |_, _, _, _| Some(a(-1)));
                for u in [1, 2, 5, 6] {
                    for v in 10..12 {
                        c.put(true, b, Side::Front, u, v, a(if v == 10 { 1 } else { 0 }));
                    }
                }
                c.put(true, b, Side::Front, 3, 9, px(Slot::White, 0));
            }
            // A wide band across, shoulder to hip, in the second colour.
            "sash" => {
                for v in 0..12 {
                    for d in 0..2 {
                        let u = (v * 8 / 12 + d).min(7);
                        c.put(true, b, Side::Front, u, v, px(Slot::Top2, d as i8 - 1));
                        c.put(true, b, Side::Back, 7 - u, v, px(Slot::Top2, d as i8 - 1));
                    }
                }
            }
            // A holster on one thigh with its belt.
            "holster" => {
                let leg = self.one_side(false);
                c.around(true, b, 9..10, |_, _, _, _| Some(px(Slot::Dark, 0)));
                let side = outer(leg);
                for v in 0..5 {
                    for u in 1..3 {
                        c.put(true, leg, side, u, v, px(Slot::Dark, i8::from(v == 0)));
                    }
                }
                c.put(true, leg, side, 1, 1, a(1));
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_is_eight_wide() {
        for shape in [&ANGEL, &BAT, &FAIRY] {
            assert!(shape.iter().all(|row| row.len() == 8));
        }
        for shape in [&FOX, &CAT, &DEVIL, &DRAGON] {
            assert!(shape.rows.iter().all(|row| row.len() == 8));
            // Down to the legs' knees at most.
            assert!(shape.from + shape.rows.len() <= 12 + 8);
        }
    }
}
