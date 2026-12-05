//! A friend's frames in order, a little late on purpose: 40 to 120
//! ms of them wait, so that frames the network delays or reorders still play
//! in turn. The wait grows when frames come too late and shrinks again when
//! the network is calm.

use std::collections::HashMap;

use super::frame::after;

/// Frames waited for at least, at most, and at first (20 ms each).
const LEAST: usize = 2;
const MOST: usize = 6;
const START: usize = 3;
/// Frames held at most (1 s); older ones go first.
const HELD: usize = 50;
/// Ticks without a late frame before the wait shrinks by one (10 s).
const CALM: u32 = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// Nothing to play: the friend is silent.
    Idle,
    /// The next frame.
    Play(Vec<u8>),
    /// It was lost, and the one after it is here to rebuild it from.
    Recover(Vec<u8>),
    /// It was lost: hide the gap.
    Conceal,
}

pub struct Jitter {
    frames: HashMap<u16, Vec<u8>>,
    /// The sequence number played next, while playing.
    next: Option<u16>,
    target: usize,
    calm: u32,
}

impl Default for Jitter {
    fn default() -> Self {
        Self {
            frames: HashMap::new(),
            next: None,
            target: START,
            calm: 0,
        }
    }
}

impl Jitter {
    pub fn wait_ms(&self) -> usize {
        self.target * 20
    }

    pub fn insert(&mut self, seq: u16, opus: Vec<u8>) {
        if let Some(next) = self.next
            && seq != next
            && !after(seq, next)
        {
            // Too late to play: wait a little longer from now on.
            self.target = (self.target + 1).min(MOST);
            self.calm = 0;
            return;
        }
        if self.frames.len() >= HELD
            && let Some(oldest) = self.oldest()
        {
            self.frames.remove(&oldest);
        }
        self.frames.insert(seq, opus);
    }

    fn oldest(&self) -> Option<u16> {
        self.frames.keys().copied().min_by(|a, b| {
            if after(*a, *b) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Less
            }
        })
    }

    /// What plays in this 20 ms.
    pub fn pop(&mut self) -> Next {
        self.calm += 1;
        if self.calm >= CALM {
            self.calm = 0;
            self.target = (self.target.saturating_sub(1)).max(LEAST);
        }
        let next = match self.next {
            Some(next) => next,
            None => {
                if self.frames.len() < self.target {
                    return Next::Idle;
                }
                let Some(first) = self.oldest() else {
                    return Next::Idle;
                };
                first
            }
        };
        if self.frames.is_empty() {
            // The friend stopped talking (or the network stalled): wait
            // for enough frames again before playing on.
            self.next = None;
            return Next::Idle;
        }
        // Behind by much more than the wait (a burst after a stall): skip
        // ahead so the delay does not stay. Frame by frame, never number by number:
        // a friend's numbers far apart would make that thousands of steps.
        let mut next = next;
        while self.frames.len() > self.target + 3 {
            let Some(oldest) = self.oldest() else {
                break;
            };
            self.frames.remove(&oldest);
            // Play on from the first frame kept, not through the gap before it.
            next = self.oldest().unwrap_or(oldest.wrapping_add(1));
        }
        self.next = Some(next.wrapping_add(1));
        if let Some(opus) = self.frames.remove(&next) {
            return Next::Play(opus);
        }
        match self.frames.get(&next.wrapping_add(1)) {
            Some(after) => Next::Recover(after.clone()),
            None => Next::Conceal,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(seq: u16) -> Vec<u8> {
        seq.to_be_bytes().to_vec()
    }

    #[test]
    fn frames_wait_then_play_in_order_even_when_they_come_reordered() {
        let mut jitter = Jitter::default();
        jitter.insert(11, packet(11));
        jitter.insert(10, packet(10));
        assert_eq!(jitter.pop(), Next::Idle, "waits for three");
        jitter.insert(12, packet(12));
        assert_eq!(jitter.pop(), Next::Play(packet(10)));
        jitter.insert(14, packet(14));
        assert_eq!(jitter.pop(), Next::Play(packet(11)));
        assert_eq!(jitter.pop(), Next::Play(packet(12)));
        assert_eq!(jitter.pop(), Next::Recover(packet(14)), "13 was lost");
        assert_eq!(jitter.pop(), Next::Play(packet(14)));
        assert_eq!(jitter.pop(), Next::Idle, "silent again");
    }

    #[test]
    fn late_frames_grow_the_wait_and_calm_shrinks_it() {
        let mut jitter = Jitter::default();
        for seq in 65534..=65535 {
            jitter.insert(seq, packet(seq));
        }
        jitter.insert(0, packet(0));
        assert_eq!(jitter.pop(), Next::Play(packet(65534)));
        assert_eq!(jitter.pop(), Next::Play(packet(65535)));
        jitter.insert(65533, packet(65533));
        assert_eq!(jitter.wait_ms(), 80);
        for _ in 0..10 {
            jitter.insert(65533, packet(65533));
        }
        assert_eq!(jitter.wait_ms(), 120, "at most");
        assert_eq!(jitter.pop(), Next::Play(packet(0)), "across the wrap");
        for _ in 0..CALM * 10 {
            jitter.pop();
        }
        assert_eq!(jitter.wait_ms(), 40, "at least");
    }

    #[test]
    fn a_burst_after_a_stall_is_cut_back_and_holding_is_bounded() {
        let mut jitter = Jitter::default();
        for seq in 0..3 {
            jitter.insert(seq, packet(seq));
        }
        assert_eq!(jitter.pop(), Next::Play(packet(0)));
        for seq in 3..20 {
            jitter.insert(seq, packet(seq));
        }
        let Next::Play(played) = jitter.pop() else {
            panic!("plays on");
        };
        assert!(
            u16::from_be_bytes([played[0], played[1]]) > 10,
            "skipped ahead"
        );
        let mut jitter = Jitter::default();
        for seq in (0..1000).step_by(2) {
            jitter.insert(seq, packet(seq));
        }
        assert!(jitter.frames.len() <= HELD);
    }

    #[test]
    fn numbers_far_apart_are_skipped_frame_by_frame() {
        let mut jitter = Jitter::default();
        for seq in 0..3 {
            jitter.insert(seq, packet(seq));
        }
        assert_eq!(jitter.pop(), Next::Play(packet(0)));
        // A friend sends numbers spread over the whole window ahead.
        for k in 1..48u16 {
            jitter.insert(k * 650, packet(k * 650));
        }
        let Next::Play(played) = jitter.pop() else {
            panic!("plays on");
        };
        assert!(jitter.frames.len() <= jitter.target + 3);
        assert!(u16::from_be_bytes([played[0], played[1]]) > 650);
    }
}
