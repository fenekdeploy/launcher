//! A call's sound without devices or network: the microphone's
//! samples become frames to send, friends' frames become what the speakers
//! play. The call thread feeds it from the devices and the connections; the
//! tests feed it directly.

use std::collections::HashMap;

use super::capture::{Capture, FLOOR_DB, Shaping};
use super::codec::{Decoder, Encoder, FRAME};
use super::frame::Frame;
use super::jitter::{Jitter, Next};
use super::mix;

/// While silent, a beat every 25 frames (500 ms) says the player is there.
const BEAT: u32 = 25;
/// A friend counts as speaking this long after their last sound (300 ms).
const SPEAKING_TICKS: u32 = 15;
/// Friends whose own volume is kept, at most: more than any friends list.
pub const MAX_VOLUMES: usize = 512;
/// Maximum simultaneous peers Opus-decoded and mixed per 20 ms tick so weak
/// mobile CPUs stay responsive in a full 10-seat call.
pub const MAX_MIXED: usize = 5;

struct Peer {
    jitter: Jitter,
    decoder: Decoder,
    /// 0 to 2.
    volume: f32,
    muted: bool,
    /// Play ticks left in which they count as speaking.
    speaking: u32,
    /// Monotonic receive counter of the peer's latest speaking packet.
    last_heard: u64,
}

impl Peer {
    fn new(volume: f32) -> Self {
        Self {
            jitter: Jitter::default(),
            decoder: Decoder::new(),
            volume,
            muted: false,
            speaking: 0,
            last_heard: 0,
        }
    }
}

pub struct Engine {
    capture: Capture,
    encoder: Encoder,
    seq: u16,
    silent_for: u32,
    /// The player turned their microphone off (or is under the owner's mute).
    pub muted: bool,
    /// The player turned friends off.
    pub deafened: bool,
    /// The speakers' volume, 0 to 2.
    pub volume: f32,
    peers: HashMap<String, Peer>,
    /// Each friend's volume the player chose, 0 to 2, also for friends who
    /// join later.
    volumes: HashMap<String, f32>,
    level_db: f32,
    sending: bool,
    heard_seq: u64,
}

/// How the call sounds now, for the interface.
#[derive(Debug, Clone, PartialEq)]
pub struct Sound {
    /// The microphone's level, in dBFS.
    pub level_db: f32,
    /// The player's own sound goes out now.
    pub speaking: bool,
    /// Friends heard now.
    pub speakers: Vec<String>,
    /// Friends whose microphone is off.
    pub muted: Vec<String>,
}

impl Engine {
    pub fn new(shaping: Shaping) -> Self {
        Self {
            capture: Capture::new(shaping),
            encoder: Encoder::new(),
            seq: 0,
            silent_for: BEAT,
            muted: false,
            deafened: false,
            volume: 1.0,
            peers: HashMap::new(),
            volumes: HashMap::new(),
            level_db: FLOOR_DB,
            sending: false,
            heard_seq: 0,
        }
    }

    pub fn set_shaping(&mut self, shaping: Shaping) {
        self.capture.set_shaping(shaping);
    }

    pub fn hold(&mut self, held: bool) {
        self.capture.held = held;
    }

    /// The friends in the call now; others are forgotten.
    pub fn set_peers(&mut self, ids: &[String]) {
        self.peers.retain(|id, _| ids.contains(id));
        for id in ids {
            let volume = self.volumes.get(id).copied().unwrap_or(1.0);
            self.peers
                .entry(id.clone())
                .or_insert_with(|| Peer::new(volume));
        }
    }

    /// One friend's volume, now and when they join (again).
    pub fn set_peer_volume(&mut self, id: &str, volume: f32) {
        let volume = volume.clamp(0.0, 2.0);
        if self.volumes.len() < MAX_VOLUMES || self.volumes.contains_key(id) {
            self.volumes.insert(id.to_owned(), volume);
        }
        if let Some(peer) = self.peers.get_mut(id) {
            peer.volume = volume;
        }
    }

    /// Microphone samples (48 kHz mono) in, frames to send out.
    pub fn capture(&mut self, samples: &[f32]) -> Vec<Frame> {
        let mut frames = Vec::new();
        for out in self.capture.push(samples) {
            self.level_db = out.level_db;
            let pcm = out.pcm.filter(|_| !self.muted);
            self.sending = pcm.is_some();
            let opus = pcm.and_then(|pcm| self.encoder.encode(&pcm));
            match opus {
                Some(opus) => {
                    self.silent_for = 0;
                    frames.push(self.frame(opus));
                }
                None => {
                    self.silent_for += 1;
                    if self.silent_for >= BEAT {
                        self.silent_for = 0;
                        frames.push(self.frame(Vec::new()));
                    }
                }
            }
        }
        frames
    }

    fn frame(&mut self, opus: Vec<u8>) -> Frame {
        let frame = Frame {
            seq: self.seq,
            muted: self.muted,
            opus,
        };
        // Only sound moves the count, so a pause leaves no gap to hide.
        if frame.speaking() {
            self.seq = self.seq.wrapping_add(1);
        }
        frame
    }

    /// A datagram from a friend in the call; anything else is dropped.
    pub fn receive(&mut self, id: &str, wire: &[u8]) {
        let (Some(peer), Some(frame)) = (self.peers.get_mut(id), Frame::decode(wire)) else {
            return;
        };
        peer.muted = frame.muted;
        if frame.speaking() {
            self.heard_seq = self.heard_seq.wrapping_add(1);
            peer.last_heard = self.heard_seq;
            peer.jitter.insert(frame.seq, frame.opus);
        }
    }

    /// The next 20 ms for the speakers.
    pub fn play(&mut self) -> Vec<f32> {
        let mut out = vec![0.0; FRAME];
        // Pop every peer's jitter buffer first so unmixed peers never build up lag.
        let mut active: Vec<(String, Next, u64)> = Vec::with_capacity(self.peers.len());
        for (id, peer) in &mut self.peers {
            match peer.jitter.pop() {
                Next::Idle => {
                    peer.speaking = peer.speaking.saturating_sub(1);
                }
                next => {
                    if matches!(next, Next::Play(_)) {
                        peer.speaking = SPEAKING_TICKS;
                    }
                    active.push((id.clone(), next, peer.last_heard));
                }
            }
        }
        if self.deafened {
            return out;
        }
        if active.len() > MAX_MIXED {
            active.sort_by(|a, b| b.2.cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            active.truncate(MAX_MIXED);
        }
        let master = self.volume.clamp(0.0, 2.0);
        for (id, next, _) in active {
            let Some(peer) = self.peers.get_mut(&id) else {
                continue;
            };
            let pcm = match next {
                Next::Play(opus) => peer.decoder.decode(Some(&opus)),
                Next::Recover(next) => peer.decoder.recover(&next),
                Next::Conceal => peer.decoder.decode(None),
                Next::Idle => continue,
            };
            mix::add(&mut out, &pcm, peer.volume * master);
        }
        mix::limit(&mut out);
        out
    }

    pub fn sound(&self) -> Sound {
        let mut speakers: Vec<String> = self
            .peers
            .iter()
            .filter(|(_, p)| p.speaking > 0)
            .map(|(id, _)| id.clone())
            .collect();
        speakers.sort();
        let mut muted: Vec<String> = self
            .peers
            .iter()
            .filter(|(_, p)| p.muted)
            .map(|(id, _)| id.clone())
            .collect();
        muted.sort();
        Sound {
            level_db: self.level_db,
            speaking: self.sending,
            speakers,
            muted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::voice::capture::Activation;
    use crate::voice::codec::tests::voice;

    fn always() -> Engine {
        Engine::new(Shaping {
            activation: Activation::Always,
            noise_suppression: false,
            ..Shaping::default()
        })
    }

    #[test]
    fn one_players_voice_plays_at_the_other_and_volumes_and_mutes_hold() {
        let (mut a, mut b) = (always(), always());
        b.set_peers(&["a".into()]);
        let sound = voice(FRAME * 30);
        let mut heard = Vec::new();
        for chunk in sound.chunks(FRAME) {
            for frame in a.capture(chunk) {
                b.receive("a", &frame.encode());
                b.receive("stranger", &frame.encode());
            }
            heard.extend(b.play());
        }
        let loud = |s: &[f32]| s.iter().map(|x| x * x).sum::<f32>();
        assert!(loud(&heard[FRAME * 10..]) > loud(&sound[FRAME * 10..]) * 0.3);
        assert_eq!(b.sound().speakers, ["a"]);

        b.set_peer_volume("a", 0.0);
        let mut quiet = Vec::new();
        for chunk in sound.chunks(FRAME).take(10) {
            for frame in a.capture(chunk) {
                b.receive("a", &frame.encode());
            }
            quiet.extend(b.play());
        }
        assert!(loud(&quiet[FRAME * 4..]) < 1e-6, "turned all the way down");

        // A muted player sends only beats, and the other side sees it.
        a.muted = true;
        let mut sent = Vec::new();
        for chunk in sound.chunks(FRAME) {
            sent.extend(a.capture(chunk));
        }
        assert!(sent.iter().all(|f| !f.speaking()));
        assert!(!sent.is_empty() && sent.len() <= 2, "a beat each 500 ms");
        b.receive("a", &sent[0].encode());
        assert_eq!(b.sound().muted, ["a"]);
        assert!(!a.sound().speaking);
    }

    #[test]
    fn a_chosen_volume_holds_for_a_friend_who_joins_later_or_again() {
        let mut b = always();
        b.set_peer_volume("a", 0.3);
        b.set_peers(&["a".into()]);
        assert_eq!(b.peers["a"].volume, 0.3);
        b.set_peers(&[]);
        b.set_peers(&["a".into(), "c".into()]);
        assert_eq!(b.peers["a"].volume, 0.3);
        assert_eq!(b.peers["c"].volume, 1.0);
        b.set_peer_volume("c", 9.0);
        assert_eq!(b.peers["c"].volume, 2.0, "bounded");
        for n in 0..MAX_VOLUMES * 2 {
            b.set_peer_volume(&format!("f{n}"), 0.5);
        }
        assert_eq!(b.volumes.len(), MAX_VOLUMES);
    }

    #[test]
    fn friends_leaving_are_forgotten_and_deafened_hears_nothing() {
        let (mut a, mut b) = (always(), always());
        b.set_peers(&["a".into(), "c".into()]);
        b.set_peers(&["a".into()]);
        assert_eq!(b.peers.len(), 1);
        b.deafened = true;
        let mut heard = Vec::new();
        for chunk in voice(FRAME * 10).chunks(FRAME) {
            for frame in a.capture(chunk) {
                b.receive("a", &frame.encode());
            }
            heard.extend(b.play());
        }
        assert!(heard.iter().all(|s| *s == 0.0));
    }

    #[test]
    fn ten_seat_call_caps_concurrent_decodes_and_stays_within_bounds() {
        let mut speakers: Vec<Engine> = (0..9).map(|_| always()).collect();
        let peer_ids: Vec<String> = (0..9).map(|i| format!("p{i}")).collect();
        let mut listener = always();
        listener.set_peers(&peer_ids);
        let sound = voice(FRAME * 20);
        let mut heard = Vec::new();
        for chunk in sound.chunks(FRAME) {
            for (i, speaker) in speakers.iter_mut().enumerate() {
                for frame in speaker.capture(chunk) {
                    listener.receive(&peer_ids[i], &frame.encode());
                }
            }
            heard.extend(listener.play());
        }
        assert!(heard.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
        let energy: f32 = heard[FRAME * 8..].iter().map(|s| s * s).sum();
        assert!(energy > 1.0, "mixed voices audible: {energy}");
        assert_eq!(listener.sound().speakers.len(), 9);
        // After everyone stops speaking, jitter buffers drain quickly (no backlog built up).
        for _ in 0..SPEAKING_TICKS + 10 {
            let _ = listener.play();
        }
        assert!(listener.sound().speakers.is_empty());
    }
}
