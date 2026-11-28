//! A chest print of the model's own (the "in words" mode): eight rows of
//! eight inks, drawn over the chest when the pattern is `emblem`. The model
//! only names inks from a small set; our code checks the grid and draws it.
//! A shape with the turned symmetry of a swastika is refused, in any window
//! of the grid, in any one ink and in the gaps, even with a stray pixel.

use super::{Canvas, Checked, Part, Side, Slot, px};

/// The grid's side.
pub const EMBLEM: usize = 8;
/// The inks: `.` leaves the top as it is, `a` the accent, `b` the top's
/// second colour, `w` white, `k` near black.
pub const INKS: &str = ".abwk";
/// Pixels drawn at least, and at most: a mark, not a stray dot or a block.
const FILLED_MIN: usize = 6;
const FILLED_MAX: usize = 56;
/// The chest's first row.
const TOP_ROW: usize = 2;

/// Whether `rows` is a grid we draw: its shape, its inks and its look.
pub fn emblem_ok(rows: &[String]) -> bool {
    if rows.len() != EMBLEM
        || !rows
            .iter()
            .all(|row| row.len() == EMBLEM && row.bytes().all(|b| INKS.as_bytes().contains(&b)))
    {
        return false;
    }
    let cells: Vec<u8> = rows.iter().flat_map(|row| row.bytes()).collect();
    let filled = cells.iter().filter(|&&b| b != b'.').count();
    if !(FILLED_MIN..=FILLED_MAX).contains(&filled) {
        return false;
    }
    // The filled cells, each ink, and the gaps.
    let masks: Vec<Vec<bool>> = std::iter::once(cells.iter().map(|&b| b != b'.').collect())
        .chain(
            INKS.bytes()
                .map(|ink| cells.iter().map(|&b| b == ink).collect()),
        )
        .collect();
    !masks.iter().any(|mask| turned_symmetry(mask))
}

/// A window of the mask that looks the same turned a quarter but not in a
/// mirror: the swastika's symmetry (one cell's difference forgiven).
fn turned_symmetry(mask: &[bool]) -> bool {
    for n in 4..=EMBLEM {
        for y in 0..=EMBLEM - n {
            for x in 0..=EMBLEM - n {
                let at = |u: usize, v: usize| mask[(y + v) * EMBLEM + x + u];
                let count = (0..n)
                    .flat_map(|v| (0..n).map(move |u| (u, v)))
                    .filter(|&(u, v)| at(u, v))
                    .count();
                // A shape with arms, not a near block or a near blank.
                if count < 8 || count * 10 < n * n * 3 || count * 100 > n * n * 72 {
                    continue;
                }
                let mut turned = 0;
                let mut mirrored = 0;
                for v in 0..n {
                    for u in 0..n {
                        if at(u, v) != at(n - 1 - v, u) {
                            turned += 1;
                        }
                        if at(u, v) != at(n - 1 - u, v) {
                            mirrored += 1;
                        }
                    }
                }
                // One stray cell differs from two places when turned.
                if turned <= 2 && mirrored >= 4 {
                    return true;
                }
            }
        }
    }
    false
}

impl Checked {
    /// The model's chest print, when the pattern is `emblem` and the top is on.
    pub(super) fn emblem(&self, c: &mut Canvas) {
        let r = self.r();
        let Some(rows) = r.emblem.as_ref() else {
            return;
        };
        if r.pattern != "emblem" || r.top == "none" {
            return;
        }
        for (v, row) in rows.iter().enumerate() {
            for (u, ink) in row.bytes().enumerate() {
                let slot = match ink {
                    b'a' => Slot::Accent,
                    b'b' => Slot::Top2,
                    b'w' => Slot::White,
                    b'k' => Slot::Dark,
                    _ => continue,
                };
                c.put(false, Part::Body, Side::Front, u, TOP_ROW + v, px(slot, 0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(rows: [&str; 8]) -> Vec<String> {
        rows.iter().map(|r| (*r).to_owned()).collect()
    }

    const HEART: [&str; 8] = [
        "........", ".aa..aa.", "aaaaaaaa", "aaaaaaaa", ".aaaaaa.", "..aaaa..", "...aa...",
        "........",
    ];
    const SWASTIKA: [&str; 8] = [
        "........", ".a.aaa..", ".a.a....", ".aaaaa..", "...a.a..", ".aaa.a..", "........",
        "........",
    ];

    #[test]
    fn plain_marks_pass() {
        for rows in [
            HEART,
            // A star, a plus, a ring, a flame, a bolt.
            [
                "...a....", "...a....", "aaaaaaa.", ".aaaaa..", "..aaa...", ".aa.aa..", "a.....a.",
                "........",
            ],
            [
                "...ww...", "...ww...", "...ww...", "wwwwwwww", "wwwwwwww", "...ww...", "...ww...",
                "...ww...",
            ],
            [
                "..kkkk..", ".k....k.", "k......k", "k......k", "k......k", "k......k", ".k....k.",
                "..kkkk..",
            ],
            [
                "...a....", "..aa....", "..aab...", ".aabba..", ".abbba..", "aabbbaa.", ".aaaaa..",
                "..aaa...",
            ],
            [
                "....aa..", "...aa...", "..aa....", ".aaaaa..", "....aa..", "...aa...", "..aa....",
                ".a......",
            ],
        ] {
            assert!(emblem_ok(&grid(rows)), "{rows:?}");
        }
    }

    #[test]
    fn a_swastika_is_refused_however_it_is_hidden() {
        assert!(!emblem_ok(&grid(SWASTIKA)));
        // Mirrored, moved, in another ink, with a stray pixel, in the gaps.
        let mirrored: Vec<String> = SWASTIKA.iter().map(|r| r.chars().rev().collect()).collect();
        assert!(!emblem_ok(&mirrored));
        let moved: Vec<String> = std::iter::once("........".to_owned())
            .chain(SWASTIKA[..7].iter().map(|r| format!(".{}", &r[..7])))
            .collect();
        assert!(!emblem_ok(&moved));
        let inked: Vec<String> = SWASTIKA.iter().map(|r| r.replace('a', "k")).collect();
        assert!(!emblem_ok(&inked));
        let mut stray = grid(SWASTIKA);
        stray[6] = "......a.".to_owned();
        assert!(!emblem_ok(&stray));
        let mut two_inks = grid(SWASTIKA);
        two_inks[0] = "bbbbbbbb".to_owned();
        assert!(!emblem_ok(&two_inks));
        let gaps: Vec<String> = SWASTIKA
            .iter()
            .map(|r| {
                r.chars()
                    .map(|c| if c == '.' { 'b' } else { '.' })
                    .collect()
            })
            .collect();
        assert!(!emblem_ok(&gaps));
    }

    #[test]
    fn a_large_swastika_is_refused_too() {
        let big = grid([
            "a..aaaa.", "a..a....", "a..a....", "aaaaaaa.", "...a..a.", "...a..a.", "aaaa..a.",
            "........",
        ]);
        assert!(!emblem_ok(&big));
    }

    /// Marks that mirror left for right, as most players' prints do, are not
    /// taken for one.
    #[test]
    fn mirrored_marks_are_never_taken_for_one() {
        let mut d = crate::make::Dice::new(5);
        let mut refused = 0;
        for _ in 0..3000 {
            let rows: Vec<String> = (0..EMBLEM)
                .map(|_| {
                    let half: String = (0..4)
                        .map(|_| if d.chance(45) { 'a' } else { '.' })
                        .collect();
                    format!("{half}{}", half.chars().rev().collect::<String>())
                })
                .collect();
            let filled = rows
                .iter()
                .flat_map(|r| r.bytes())
                .filter(|&b| b != b'.')
                .count();
            if (FILLED_MIN..=FILLED_MAX).contains(&filled) && !emblem_ok(&rows) {
                refused += 1;
            }
        }
        assert!(refused < 60, "{refused}");
    }

    #[test]
    fn junk_grids_are_refused() {
        for rows in [
            vec![],
            vec!["aaaaaaaa".to_owned(); 7],
            vec!["aaaaaaaa".to_owned(); 9],
            vec!["aaaaaaaa".to_owned(); 8],
            vec!["........".to_owned(); 8],
            vec!["aaaaaaa".to_owned(); 8],
            vec!["aaaaaaaaa".to_owned(); 8],
            vec!["aaaazaaa".to_owned(); 8],
            vec!["aaaaaaa\u{e9}".to_owned(); 8],
            vec!["<script>".to_owned(); 8],
        ] {
            assert!(!emblem_ok(&rows), "{rows:?}");
        }
    }
}
