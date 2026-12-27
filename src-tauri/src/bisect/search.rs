//! Which groups the next run turns on, and what a run's result says.
//!
//! 1. Everything that was on: does the crash come back before the menu?
//! 2. No mods at all: does the game crash without them?
//! 3. Only the common libraries.
//! 4. Halving among the groups left. When neither half crashes alone, the
//!    culprits are in both: the least part of one half that crashes with the
//!    other half on is found, then the least part of the other with that (as in
//!    QuickXplain). One culprit takes about 1.5 runs for each halving, a pair
//!    about twice that.
//! 5. What the groups found need, without them: a mod is only ever tried with its
//!    needs, so the crash may be a needed one's. Only a game that reaches the menu
//!    clears them; when they crash alone, the search goes on among them.
//!
//! The whole state is plain data, kept in `bisect.json` after every step, so a
//! search goes on after the launcher was closed.

use serde::{Deserialize, Serialize};

/// What one run showed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// The same crash as the one searched for.
    Crash,
    /// The game reached its menu.
    Menu,
    /// Neither: another crash, a game that hung or was closed.
    Unclear,
}

/// How a search ended.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "end", content = "groups")]
pub enum Finding {
    /// The crash comes from these groups (one, or several only together).
    Found(Vec<u32>),
    /// The game crashes without any of the player's mods.
    NotMods,
    /// The crash did not come back before the menu.
    NotAgain,
    /// Groups were found, but what they need fails in another way without them.
    Unclear,
}

/// The step the search is at.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "step", deny_unknown_fields)]
pub enum Step {
    All,
    Nothing,
    Common,
    Narrow {
        frames: Vec<Frame>,
    },
    /// `needs` are on alone, to clear or blame them for what `found` crashes with;
    /// `again`: once more, after a run that showed neither.
    Needed {
        found: Vec<u32>,
        needs: Vec<u32>,
        again: bool,
    },
    Done {
        finding: Finding,
    },
}

/// Finding the fewest groups of `set` that still crash with `base` on, which
/// is known to crash while `base` alone does not. Halves are tried first; when
/// neither crashes alone, the culprits are in both: the least part of the first
/// that crashes with the whole second is found, then the least part of the
/// second that crashes with that.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Frame {
    pub base: Vec<u32>,
    pub set: Vec<u32>,
    pub phase: Phase,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "phase", deny_unknown_fields)]
pub enum Phase {
    /// The first half alone, then the second.
    First,
    Second,
    /// Waiting for the least part of the first half (found with the second on).
    WithSecond,
    /// Waiting for the least part of the second half, with `first` on.
    WithFirst {
        first: Vec<u32>,
    },
}

/// The most frames: a search never goes deeper than twice the bits of
/// [`super::groups::MAX_UNITS`].
const MAX_FRAMES: usize = 64;

fn halves(set: &[u32]) -> (&[u32], &[u32]) {
    set.split_at(set.len() / 2)
}

fn union(a: &[u32], b: &[u32]) -> Vec<u32> {
    let mut all: Vec<u32> = a.iter().chain(b).copied().collect();
    all.sort_unstable();
    all.dedup();
    all
}

fn frame(base: Vec<u32>, set: Vec<u32>) -> Frame {
    Frame {
        base,
        set,
        phase: Phase::First,
    }
}

/// The search among `set` with `base` on.
fn narrow(base: Vec<u32>, set: Vec<u32>) -> Step {
    settle(vec![frame(base, set)], None)
}

/// Hands the result of the top frame down the stack until a frame needs a run.
fn settle(mut frames: Vec<Frame>, mut result: Option<Vec<u32>>) -> Step {
    loop {
        if let Some(found) = result.take() {
            let Some(parent) = frames.last_mut() else {
                return Step::Done {
                    finding: Finding::Found(found),
                };
            };
            let (_, second) = halves(&parent.set);
            let second = second.to_vec();
            match std::mem::replace(&mut parent.phase, Phase::First) {
                Phase::WithSecond => {
                    let base = union(&parent.base, &found);
                    parent.phase = Phase::WithFirst { first: found };
                    frames.push(frame(base, second));
                }
                Phase::WithFirst { first } => {
                    frames.pop();
                    result = Some(union(&first, &found));
                }
                // A frame that ran never has a result handed to it.
                _ => {
                    return Step::Done {
                        finding: Finding::Found(found),
                    };
                }
            }
            continue;
        }
        match frames.last() {
            None => {
                return Step::Done {
                    finding: Finding::Found(Vec::new()),
                };
            }
            Some(top) if top.set.len() <= 1 => {
                let top = frames.pop().map(|f| f.set).unwrap_or_default();
                result = Some(top);
            }
            Some(_) if frames.len() > MAX_FRAMES => {
                return Step::Done {
                    finding: Finding::NotAgain,
                };
            }
            Some(_) => return Step::Narrow { frames },
        }
    }
}

impl Frame {
    /// The groups the run tries.
    fn tried(&self) -> Vec<u32> {
        let (first, second) = halves(&self.set);
        match &self.phase {
            Phase::First => union(&self.base, first),
            Phase::Second => union(&self.base, second),
            // Never run: their children are on top.
            Phase::WithSecond | Phase::WithFirst { .. } => self.base.clone(),
        }
    }
}

/// Feeds a run to the top frame.
fn feed_frames(mut frames: Vec<Frame>, verdict: Verdict) -> Step {
    let Some(top) = frames.last_mut() else {
        return settle(frames, None);
    };
    let (first, second) = halves(&top.set);
    let (first, second) = (first.to_vec(), second.to_vec());
    let crashed = verdict == Verdict::Crash;
    match top.phase {
        Phase::First if crashed => top.set = first,
        Phase::First => top.phase = Phase::Second,
        Phase::Second if crashed => {
            top.set = second;
            top.phase = Phase::First;
        }
        // Neither half alone: the least of the first with the whole second on.
        Phase::Second => {
            top.phase = Phase::WithSecond;
            let base = union(&top.base, &second);
            frames.push(frame(base, first));
        }
        Phase::WithSecond | Phase::WithFirst { .. } => {}
    }
    settle(frames, None)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Search {
    /// The groups searched first, and the common libraries.
    pub searched: Vec<u32>,
    pub common: Vec<u32>,
    pub step: Step,
    /// The common libraries alone reached the menu.
    #[serde(default)]
    pub common_fine: bool,
}

impl Search {
    pub fn new(searched: Vec<u32>, common: Vec<u32>) -> Self {
        Self {
            searched,
            common,
            step: Step::All,
            common_fine: false,
        }
    }

    /// Has the groups `needs`, which the groups found need, tried without them. False
    /// when nothing was found or a run already cleared them.
    pub fn check_needs(&mut self, needs: Vec<u32>) -> bool {
        let Step::Done {
            finding: Finding::Found(found),
        } = &self.step
        else {
            return false;
        };
        if needs.is_empty() || (self.common_fine && needs.iter().all(|g| self.common.contains(g))) {
            return false;
        }
        self.step = Step::Needed {
            found: found.clone(),
            needs,
            again: false,
        };
        true
    }

    /// The groups the next run turns on, or `None` when the search is done.
    pub fn next(&self) -> Option<Vec<u32>> {
        let mut on = match &self.step {
            Step::All => self.searched.iter().chain(&self.common).copied().collect(),
            Step::Nothing => Vec::new(),
            Step::Common => self.common.clone(),
            Step::Narrow { frames } => frames.last()?.tried(),
            Step::Needed { needs, .. } => needs.clone(),
            Step::Done { .. } => return None,
        };
        on.sort_unstable();
        on.dedup();
        Some(on)
    }

    pub fn finding(&self) -> Option<&Finding> {
        match &self.step {
            Step::Done { finding } => Some(finding),
            _ => None,
        }
    }

    /// Takes the result of the run [`Search::next`] asked for.
    pub fn feed(&mut self, verdict: Verdict) {
        let step = std::mem::replace(&mut self.step, Step::All);
        let all = || -> Vec<u32> {
            let mut all: Vec<u32> = self.searched.iter().chain(&self.common).copied().collect();
            all.sort_unstable();
            all
        };
        if step == Step::Common && verdict == Verdict::Menu {
            self.common_fine = true;
        }
        self.step = match (step, verdict) {
            (Step::All, Verdict::Crash) => Step::Nothing,
            (Step::All, _) => Step::Done {
                finding: Finding::NotAgain,
            },
            // Another crash without mods is no mod's either.
            (Step::Nothing, Verdict::Crash | Verdict::Unclear) => Step::Done {
                finding: Finding::NotMods,
            },
            (Step::Nothing, Verdict::Menu)
                if !self.common.is_empty() && !self.searched.is_empty() =>
            {
                Step::Common
            }
            (Step::Nothing, Verdict::Menu) => narrow(Vec::new(), all()),
            (Step::Common, Verdict::Crash) => narrow(Vec::new(), self.common.clone()),
            (Step::Common, Verdict::Menu) => narrow(self.common.clone(), self.searched.clone()),
            // Common libraries that crash otherwise: everything is searched.
            (Step::Common, Verdict::Unclear) => narrow(Vec::new(), all()),
            (Step::Narrow { frames }, verdict) => feed_frames(frames, verdict),
            (Step::Needed { needs, .. }, Verdict::Crash) => narrow(Vec::new(), needs),
            (Step::Needed { found, .. }, Verdict::Menu) => Step::Done {
                finding: Finding::Found(found),
            },
            (
                Step::Needed {
                    found,
                    needs,
                    again: false,
                },
                Verdict::Unclear,
            ) => Step::Needed {
                found,
                needs,
                again: true,
            },
            (Step::Needed { .. }, Verdict::Unclear) => Step::Done {
                finding: Finding::Unclear,
            },
            (done @ Step::Done { .. }, _) => done,
        };
    }

    /// Whether it is one this module could have made for `groups` groups.
    pub fn is_sound(&self, groups: usize) -> bool {
        let in_range = |list: &[u32]| {
            list.len() <= groups
                && list.iter().all(|&g| (g as usize) < groups)
                && list.windows(2).all(|w| w[0] < w[1])
        };
        let step = match &self.step {
            Step::Narrow { frames } => {
                !frames.is_empty()
                    && frames.len() <= MAX_FRAMES
                    && frames.iter().all(|f| {
                        in_range(&f.base)
                            && in_range(&f.set)
                            && match &f.phase {
                                Phase::WithFirst { first } => in_range(first),
                                _ => true,
                            }
                    })
                    && frames.last().is_some_and(|f| {
                        f.set.len() >= 2 && matches!(f.phase, Phase::First | Phase::Second)
                    })
                    && frames[..frames.len() - 1]
                        .iter()
                        .all(|f| matches!(f.phase, Phase::WithSecond | Phase::WithFirst { .. }))
            }
            Step::Done {
                finding: Finding::Found(found),
            } => in_range(found),
            Step::Needed { found, needs, .. } => {
                !needs.is_empty() && in_range(found) && in_range(needs)
            }
            _ => true,
        };
        in_range(&self.searched) && in_range(&self.common) && step
    }

    /// About how many runs are left, for the offer and the progress.
    pub fn runs_left(&self) -> u32 {
        let narrow = |n: usize| -> u32 {
            // Halving with about one and a half runs a level.
            let levels = usize::BITS - n.saturating_sub(1).leading_zeros();
            (levels * 3).div_ceil(2)
        };
        let all = self.searched.len() + self.common.len();
        match &self.step {
            Step::All => {
                2 + u32::from(!self.common.is_empty()) + narrow(self.searched.len().max(all.min(1)))
            }
            Step::Nothing => 1 + u32::from(!self.common.is_empty()) + narrow(self.searched.len()),
            Step::Common => 1 + narrow(self.searched.len()),
            Step::Narrow { frames } => frames
                .iter()
                .map(|f| match f.phase {
                    Phase::First => narrow(f.set.len()),
                    Phase::Second => narrow(f.set.len()).saturating_sub(1).max(1),
                    // The second half is still to search.
                    Phase::WithSecond => narrow(f.set.len() - f.set.len() / 2),
                    Phase::WithFirst { .. } => 0,
                })
                .sum(),
            Step::Needed { .. } => 1,
            Step::Done { .. } => 0,
        }
    }
}
