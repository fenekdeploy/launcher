//! A voice call between our own runners (stage 5): two to five
//! launchers' voice cores, each on a computer of its own, call each other
//! over the internet the way a call does, and say what each heard. Ignored
//! by default; the Voice live workflow runs it, one runner per seat:
//!
//! `VOICE_SEED=<64 hex> VOICE_SEATS=<2-5> VOICE_SEAT=<n> VOICE_PATH=<direct|relay>
//!  VOICE_SECONDS=<20-600> cargo test --test live_voice -- --ignored --nocapture`
//!
//! Each run is seat `VOICE_SEAT` of the call. `VOICE_PATH=direct` binds the
//! endpoint as a call does (through relay.lapi.sh, then straight once a path
//! is found); `relay` as with Settings → Voice → relay only. It waits for
//! every other seat (30 minutes at most: jobs wait for free runners), then
//! speaks and listens for `VOICE_SECONDS`: the first half everyone talks at
//! once, the second half in turns of three seconds. A synthetic voice stands
//! in for the microphone and goes through the same chain as a call's: noise
//! suppression, voice activation, Opus, the connections, the jitter buffer
//! and the mix.
//!
//! The seats' keys are those of room 0 of `relay-load` with the same seed
//! (seat 1 its host, seat n its guest n - 1), so `relay-load keys 0 1
//! <seats - 1>` lists them for the relay's allow list (`lapi-worlds
//! load-allow`).
//!
//! Prints, for each other seat, how it was reached and its round trip, the
//! frames heard, lost and late, and the jitter; for each phase, the packets
//! and bytes a second each way (the relay load's voice profile); and, to tell
//! why a call did or did not go straight, how many addresses of each kind the
//! endpoint found and the most straight paths open to each seat (counts
//! only, never an address). Fails when
//! a seat never connects, is never heard, loses more than 2 % of its frames,
//! or, with `relay`, goes any other way. Prints seat numbers and figures
//! only: the repository and its logs are public.

#![allow(clippy::print_stdout, clippy::unwrap_used, clippy::expect_used)] // a harness: prints its evidence

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::f32::consts::TAU;
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use iroh::{Endpoint, EndpointId, RelayMode, SecretKey};
use launcher_lib::tunnel::endpoint::{Reach, bind_for};
use launcher_lib::voice::call::Voice;
use launcher_lib::voice::capture::Shaping;
use launcher_lib::voice::codec::{FRAME, RATE};
use launcher_lib::voice::engine::Engine;
use launcher_lib::voice::frame::{ALPN, Frame};
use launcher_lib::voice::net::{Link, Mesh, Sink};
use launcher_lib::worlds::joining::PathKind;
use launcher_lib::worlds::relays;
use sha2::{Digest as _, Sha256};

/// How long a seat waits for the others.
const CONNECT_WAIT: Duration = Duration::from_secs(30 * 60);
/// After everyone is in, before counting: a direct path is looked for.
const SETTLE: Duration = Duration::from_secs(15);
/// After counting, the seat goes on talking, so a later seat finishes too.
const LINGER: Duration = Duration::from_secs(30);
/// One speaker's turn in the second phase.
const TURN_MS: u64 = 3000;
/// The most of a seat's frames that may be lost.
const MOST_LOSS_PCT: f64 = 2.0;
/// A gap this long between two frames is a pause, not jitter.
const PAUSE: Duration = Duration::from_millis(300);

const CONNECTING: u8 = 0;
const TOGETHER: u8 = 1;
const TURNS: u8 = 2;
const PHASES: [(u8, &str); 2] = [(TOGETHER, "together"), (TURNS, "turns")];

fn env(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
}

/// `name` as a number in `least..=most`.
fn number(name: &str, least: u32, most: u32) -> u32 {
    let n: u32 = env(name)
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("{name} is a number"));
    assert!((least..=most).contains(&n), "{name} is {least} to {most}");
    n
}

/// The seed: exactly 64 lowercase hex digits.
fn parse_seed(text: &str) -> Option<[u8; 32]> {
    let fits = text.len() == 64 && text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'));
    if !fits {
        return None;
    }
    hex::decode(text).ok()?.try_into().ok()
}

fn seed() -> [u8; 32] {
    parse_seed(&env("VOICE_SEED").unwrap_or_default()).expect("VOICE_SEED is 64 lowercase hex")
}

/// As `relay-load` makes room 0's keys.
fn seat_key(seed: &[u8; 32], seat: u32) -> SecretKey {
    let label = if seat <= 1 {
        "relay-load room 0 host".to_owned()
    } else {
        format!("relay-load room 0 guest {}", seat - 1)
    };
    let mut hash = Sha256::new();
    hash.update(label.as_bytes());
    hash.update(seed);
    SecretKey::from_bytes(&hash.finalize().into())
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX))
}

// The voice.

/// Formants of five vowels (F1, F2, in Hz).
const VOWELS: [(f32, f32); 5] = [
    (730.0, 1090.0),
    (270.0, 2290.0),
    (300.0, 870.0),
    (530.0, 1840.0),
    (570.0, 840.0),
];
const HARMONICS: usize = 24;

/// A voice-like sound, the same for a seat on every computer: syllables of
/// a gliding pitch whose overtones follow a vowel's formants, in words with
/// pauses between them.
struct Speech {
    rng: u64,
    pitch: f32,
    phases: [f32; HARMONICS],
    t: u64,
    /// Samples left of the syllable or the silence, and its length.
    left: u32,
    length: u32,
    voiced: bool,
    syllables: u32,
    vowel: (f32, f32),
}

impl Speech {
    fn new(seat: u32) -> Self {
        Self {
            rng: 0x9e37_79b9_7f4a_7c15 ^ u64::from(seat),
            pitch: 95.0 + 25.0 * seat as f32,
            phases: [0.0; HARMONICS],
            t: 0,
            left: 0,
            length: 1,
            voiced: false,
            syllables: 0,
            vowel: VOWELS[0],
        }
    }

    fn random(&mut self, least: u32, most: u32) -> u32 {
        // xorshift64
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        least + u32::try_from(self.rng % u64::from(most - least + 1)).unwrap_or(0)
    }

    fn ms(n: u32) -> u32 {
        n * RATE / 1000
    }

    fn next_part(&mut self) {
        if self.voiced {
            // A short gap between syllables, a longer pause after a word.
            self.voiced = false;
            self.length = if self.syllables == 0 {
                Self::ms(self.random(250, 700))
            } else {
                Self::ms(self.random(30, 80))
            };
        } else {
            if self.syllables == 0 {
                self.syllables = self.random(2, 6);
            }
            self.syllables -= 1;
            self.voiced = true;
            self.length = Self::ms(self.random(120, 260));
            self.vowel = VOWELS[self.random(0, 4) as usize];
        }
        self.left = self.length;
    }

    fn sample(&mut self) -> f32 {
        if self.left == 0 {
            self.next_part();
        }
        self.left -= 1;
        self.t += 1;
        if !self.voiced {
            return 0.0;
        }
        let t = self.t as f32 / RATE as f32;
        let done = 1.0 - self.left as f32 / self.length as f32;
        let envelope = (std::f32::consts::PI * done).sin();
        // A little vibrato, and the pitch falling through the syllable.
        let pitch = self.pitch * (1.0 + 0.02 * (TAU * 5.0 * t).sin()) * (1.1 - 0.2 * done);
        let (f1, f2) = self.vowel;
        let mut sum = 0.0;
        for (h, phase) in self.phases.iter_mut().enumerate() {
            let f = pitch * (h + 1) as f32;
            *phase = (*phase + TAU * f / RATE as f32) % TAU;
            let gain = 1.0 / (1.0 + ((f - f1) / 110.0).powi(2))
                + 0.7 / (1.0 + ((f - f2) / 140.0).powi(2))
                + 0.3 / (1.0 + ((f - 2600.0) / 200.0).powi(2))
                + 0.03;
            sum += phase.sin() * gain;
        }
        sum * envelope * 0.12
    }

    fn take(&mut self, n: usize) -> Vec<f32> {
        (0..n).map(|_| self.sample()).collect()
    }
}

// What one seat hears of another.

#[derive(Default)]
struct Heard {
    frames: u64,
    seen: HashSet<u64>,
    first: Option<u64>,
    highest: Option<u64>,
    late: u64,
    last: Option<(u64, Instant)>,
    /// RFC 3550's running estimate, in milliseconds.
    jitter_ms: f64,
}

impl Heard {
    /// The sequence number a 16-bit one stands for, nearest the highest.
    fn unwrap(&self, seq: u16) -> u64 {
        let Some(highest) = self.highest else {
            return 1 << 32 | u64::from(seq);
        };
        let base = highest & !0xffff;
        [base.wrapping_sub(1 << 16), base, base + (1 << 16)]
            .into_iter()
            .map(|b| b | u64::from(seq))
            .min_by_key(|c| c.abs_diff(highest))
            .unwrap_or(base | u64::from(seq))
    }

    fn record(&mut self, seq: u16, at: Instant) {
        let seq = self.unwrap(seq);
        if !self.seen.insert(seq) {
            return;
        }
        self.frames += 1;
        self.first = Some(self.first.map_or(seq, |f| f.min(seq)));
        match self.highest {
            Some(highest) if seq < highest => self.late += 1,
            _ => self.highest = Some(seq),
        }
        if let Some((last, then)) = self.last
            && seq == last + 1
        {
            let gap = at.saturating_duration_since(then);
            if gap < PAUSE {
                let d = (gap.as_secs_f64() * 1000.0 - 20.0).abs();
                self.jitter_ms += (d - self.jitter_ms) / 16.0;
            }
        }
        self.last = Some((seq, at));
    }

    fn lost(&self) -> u64 {
        match (self.first, self.highest) {
            (Some(first), Some(highest)) => (highest - first + 1).saturating_sub(self.frames),
            _ => 0,
        }
    }

    fn lost_pct(&self) -> f64 {
        let due = self.frames + self.lost();
        if due == 0 {
            return 100.0;
        }
        self.lost() as f64 * 100.0 / due as f64
    }
}

/// How each link went, second by second.
#[derive(Default)]
struct Seen {
    seconds: u64,
    direct: u64,
    /// The most straight paths open at once.
    ip_paths: usize,
    rtt_ms: Vec<f64>,
}

/// The sound of one seat, every 20 ms on a thread of its own as in a call:
/// what it says goes to everyone connected, what it hears is played.
struct Mouth {
    stop: Arc<AtomicBool>,
    thread: std::thread::JoinHandle<(f64, BTreeSet<String>)>,
}

fn speak(
    seat: u32,
    seats: u32,
    engine: Arc<Mutex<Engine>>,
    sender: launcher_lib::voice::net::Sender,
    phase: Arc<AtomicU8>,
) -> Mouth {
    let stop = Arc::new(AtomicBool::new(false));
    let stopping = Arc::clone(&stop);
    let thread = std::thread::spawn(move || {
        let mut speech = Speech::new(seat);
        let (mut played, mut speakers) = (0.0f64, BTreeSet::new());
        let mut next = Instant::now();
        while !stopping.load(Ordering::Relaxed) {
            let now = phase.load(Ordering::Relaxed);
            let talking = match now {
                TURNS => (now_ms() / TURN_MS) % u64::from(seats) == u64::from(seat - 1),
                _ => true,
            };
            let chunk = if talking {
                speech.take(FRAME)
            } else {
                vec![0.0; FRAME]
            };
            let frames = engine.lock().unwrap().capture(&chunk);
            for frame in frames {
                sender.send(frame.encode());
            }
            let out = engine.lock().unwrap().play();
            if now != CONNECTING {
                played += out.iter().map(|s| f64::from(s * s)).sum::<f64>();
                speakers.extend(engine.lock().unwrap().sound().speakers);
            }
            next += Duration::from_millis(20);
            let wait = next.saturating_duration_since(Instant::now());
            if wait.is_zero() {
                // Behind (a busy runner): catch up, never pile up.
                next = Instant::now();
            } else {
                std::thread::sleep(wait);
            }
        }
        (played, speakers)
    });
    Mouth { stop, thread }
}

/// The kinds of the endpoint's own direct addresses: (local network, public,
/// IPv6 of either), never the addresses.
fn address_kinds(endpoint: &Endpoint) -> (usize, usize, usize) {
    let (mut local, mut public, mut v6) = (0, 0, 0);
    for addr in endpoint.addr().ip_addrs() {
        match addr.ip() {
            IpAddr::V4(ip) => {
                // 100.64/10 is a carrier's shared space, as private as the rest.
                let shared = ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1]);
                if ip.is_private() || ip.is_link_local() || ip.is_loopback() || shared {
                    local += 1;
                } else {
                    public += 1;
                }
            }
            IpAddr::V6(_) => v6 += 1,
        }
    }
    (local, public, v6)
}

fn print_endpoint(seat: u32, endpoint: &Endpoint) {
    let (local, public, v6) = address_kinds(endpoint);
    println!("endpoint,seat,addrs_local,addrs_public,addrs_v6");
    println!("endpoint,{seat},{local},{public},{v6}");
}

/// Each link's packets and bytes out, packets and bytes in, so far.
type Totals = BTreeMap<String, [u64; 4]>;

fn totals(links: &HashMap<String, Link>) -> Totals {
    links
        .iter()
        .map(|(peer, l)| {
            (
                peer.clone(),
                [l.packets_out, l.bytes_out, l.packets_in, l.bytes_in],
            )
        })
        .collect()
}

async fn member() {
    let seed = seed();
    let seats = number("VOICE_SEATS", 2, 5);
    let seat = number("VOICE_SEAT", 1, seats);
    let seconds = u64::from(number("VOICE_SECONDS", 20, 600));
    let relay_only = match env("VOICE_PATH").as_deref() {
        Some("relay") => true,
        Some("direct") => false,
        _ => panic!("VOICE_PATH is direct or relay"),
    };
    println!(
        "voice seat {seat} of {seats} path {}",
        if relay_only { "relay" } else { "direct" }
    );

    let relays = RelayMode::custom(relays::default_list().into_iter().map(|r| r.url));
    let reach = if relay_only {
        Reach::RelayOnly(relays)
    } else {
        Reach::Network(relays)
    };
    let endpoint = bind_for(reach, Some(ALPN), seat_key(&seed, seat))
        .await
        .expect("the call's endpoint");
    let peers: HashMap<EndpointId, String> = (1..=seats)
        .filter(|s| *s != seat)
        .map(|s| (seat_key(&seed, s).public(), s.to_string()))
        .collect();
    let mut names: Vec<String> = peers.values().cloned().collect();
    names.sort();

    let engine = Arc::new(Mutex::new(Engine::new(Shaping::default())));
    engine.lock().unwrap().set_peers(&names);
    let heard: Arc<Mutex<HashMap<String, Heard>>> = Arc::default();
    let counting = Arc::new(AtomicBool::new(false));
    let sink: Sink = {
        let (engine, heard, counting) = (
            Arc::clone(&engine),
            Arc::clone(&heard),
            Arc::clone(&counting),
        );
        Arc::new(move |peer, wire| {
            if counting.load(Ordering::Relaxed)
                && let Some(frame) = Frame::decode(wire)
                && frame.speaking()
            {
                heard
                    .lock()
                    .unwrap()
                    .entry(peer.to_owned())
                    .or_default()
                    .record(frame.seq, Instant::now());
            }
            engine.lock().unwrap().receive(peer, wire);
        })
    };
    let probe = endpoint.clone();
    let mesh = Mesh::start(endpoint, Voice::relay_addr(), sink);
    mesh.set_peers(peers);
    let sender = mesh.sender();
    let phase = Arc::new(AtomicU8::new(CONNECTING));
    let mouth = speak(
        seat,
        seats,
        Arc::clone(&engine),
        sender.clone(),
        Arc::clone(&phase),
    );

    let began = Instant::now();
    let others = names.len();
    let mut told = 0;
    loop {
        let up = sender.links().len();
        if up == others {
            break;
        }
        assert!(
            began.elapsed() < CONNECT_WAIT,
            "only {up} of {others} seats connected"
        );
        if up != told {
            println!("connected {up} of {others}");
            told = up;
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    println!("everyone in after {:.1} s", began.elapsed().as_secs_f64());
    tokio::time::sleep(SETTLE).await;
    print_endpoint(seat, &probe);

    let mut seen: BTreeMap<String, Seen> = BTreeMap::new();
    let mut traffic: Vec<(&str, f64, Totals)> = Vec::new();
    counting.store(true, Ordering::Relaxed);
    for (index, (id, name)) in PHASES.iter().enumerate() {
        phase.store(*id, Ordering::Relaxed);
        let length = if index == 0 {
            seconds / 2
        } else {
            seconds - seconds / 2
        };
        let start = totals(&sender.links());
        let started = Instant::now();
        for _ in 0..length {
            tokio::time::sleep(Duration::from_secs(1)).await;
            for (peer, link) in sender.links() {
                let s = seen.entry(peer).or_default();
                s.seconds += 1;
                s.direct += u64::from(link.path == PathKind::Direct);
                s.ip_paths = s.ip_paths.max(link.ip_paths);
                if let Some(rtt) = link.rtt {
                    s.rtt_ms.push(rtt.as_secs_f64() * 1000.0);
                }
            }
        }
        let end = totals(&sender.links());
        let delta = end
            .into_iter()
            .map(|(peer, e)| {
                let s = start.get(&peer).copied().unwrap_or_default();
                (peer, std::array::from_fn(|i| e[i].saturating_sub(s[i])))
            })
            .collect();
        traffic.push((name, started.elapsed().as_secs_f64(), delta));
    }
    counting.store(false, Ordering::Relaxed);
    phase.store(TOGETHER, Ordering::Relaxed);
    tokio::time::sleep(LINGER).await;
    mouth.stop.store(true, Ordering::Relaxed);
    let (played, speakers) = mouth.thread.join().expect("the sound thread");
    print_endpoint(seat, &probe);
    drop(probe);
    mesh.close().await;

    println!(
        "link,seat,peer,direct_pct,ip_paths_max,rtt_ms_mean,rtt_ms_max,frames,lost,lost_pct,late,jitter_ms"
    );
    let heard = heard.lock().unwrap();
    let mut failures = Vec::new();
    for peer in &names {
        let s = seen.get(peer);
        let h = heard.get(peer);
        let seconds = s.map_or(0, |s| s.seconds);
        let direct_pct = s.map_or(0.0, |s| s.direct as f64 * 100.0 / s.seconds.max(1) as f64);
        let ip_paths = s.map_or(0, |s| s.ip_paths);
        let rtts = s.map(|s| s.rtt_ms.as_slice()).unwrap_or_default();
        let mean = rtts.iter().sum::<f64>() / rtts.len().max(1) as f64;
        let max = rtts.iter().copied().fold(0.0, f64::max);
        let (frames, lost, lost_pct, late, jitter) = h.map_or((0, 0, 100.0, 0, 0.0), |h| {
            (h.frames, h.lost(), h.lost_pct(), h.late, h.jitter_ms)
        });
        println!(
            "link,{seat},{peer},{direct_pct:.0},{ip_paths},{mean:.1},{max:.1},{frames},{lost},{lost_pct:.2},{late},{jitter:.1}"
        );
        if seconds == 0 {
            failures.push(format!("seat {peer} was not connected while counting"));
        }
        if frames == 0 || !speakers.contains(peer) {
            failures.push(format!("seat {peer} was never heard"));
        }
        if lost_pct > MOST_LOSS_PCT {
            failures.push(format!("seat {peer} lost {lost_pct:.2} % of its frames"));
        }
        if relay_only && s.is_some_and(|s| s.direct > 0) {
            failures.push(format!("seat {peer} went straight with relay only"));
        }
    }
    println!("traffic,seat,phase,peer,packets_out_ps,bytes_out_ps,packets_in_ps,bytes_in_ps");
    for (name, length, delta) in &traffic {
        for (peer, [po, bo, pi, bi]) in delta {
            let per = |v: &u64| *v as f64 / length;
            println!(
                "traffic,{seat},{name},{peer},{:.1},{:.0},{:.1},{:.0}",
                per(po),
                per(bo),
                per(pi),
                per(bi)
            );
        }
    }
    println!("played_energy {played:.1}");
    if played <= 0.0 {
        failures.push("nothing was played".to_owned());
    }
    assert!(failures.is_empty(), "{}", failures.join("; "));
    println!("voice seat {seat} passed");
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "a live call between computers; run by the Voice live workflow"]
async fn voice_between_computers() {
    member().await;
}

#[test]
fn the_seed_is_read_with_care() {
    assert!(parse_seed(&"ab".repeat(32)).is_some());
    for junk in [
        String::new(),
        "AB".repeat(32),
        "ab".repeat(31),
        "ab".repeat(33),
        format!("{}g", "a".repeat(63)),
    ] {
        assert!(parse_seed(&junk).is_none(), "{junk}");
    }
    let seed = [7; 32];
    assert_ne!(seat_key(&seed, 1).public(), seat_key(&seed, 2).public());
    // The same keys as relay-load's room 0 (its test holds these too).
    let hex_of = |seat| hex::encode(seat_key(&seed, seat).public().as_bytes());
    assert_eq!(
        hex_of(1),
        "f8e1f9de9681cd9fc569e1b73171cedfee23e10f0b882978db8f5c916b43eb07"
    );
    assert_eq!(
        hex_of(2),
        "bf1ed5866856f102c0250ec1a4f03f007b6f340549e82672e12bfe18da314aee"
    );
}

#[test]
fn sequence_numbers_count_across_the_wrap() {
    let mut heard = Heard::default();
    let start = Instant::now();
    for (i, seq) in (65_530u16..=65_535).chain(0..5).enumerate() {
        if seq == 2 {
            continue; // lost
        }
        heard.record(seq, start + Duration::from_millis(20 * i as u64));
    }
    heard.record(65_534, start); // a copy
    assert_eq!(heard.frames, 10);
    assert_eq!(heard.lost(), 1);
    heard.record(2, start + Duration::from_millis(400)); // late after all
    assert_eq!((heard.lost(), heard.late), (0, 1));
    assert!(heard.jitter_ms < 1.0, "{}", heard.jitter_ms);
}

#[test]
fn the_synthetic_voice_opens_the_microphone() {
    // Through the call's default chain: noise suppression and voice
    // activation. Most of what it says must go out.
    let mut engine = Engine::new(Shaping::default());
    let mut speech = Speech::new(2);
    let (mut voiced, mut sent) = (0, 0);
    for _ in 0..150 {
        let chunk = speech.take(FRAME);
        voiced += usize::from(chunk.iter().any(|s| s.abs() > 1e-4));
        sent += engine
            .capture(&chunk)
            .iter()
            .filter(|f| f.speaking())
            .count();
    }
    assert!(voiced > 60, "{voiced} voiced frames");
    assert!(sent * 10 >= voiced * 8, "{sent} sent of {voiced}");
}
