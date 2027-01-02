//! The relays of worlds with friends by region, and this computer's round
//! trips to them (ADAPTATION A5).
//!
//! A guest reaches the host through a relay only while the host is connected
//! there, so the host keeps an endpoint on each relay (its gates). Both sides
//! time each relay; the worlds service gives every guest the host's gate
//! whose relay makes the shortest way between the two, and keeps the host's
//! times to itself. The list comes from the service, so a relay in a new
//! region needs no new launcher; a direct path, when the networks allow one,
//! is still taken over any relay.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use iroh::RelayUrl;

use super::joining;

/// Relays a list names at most, as the service allows.
pub const MOST: usize = 16;
/// Times are measured again after this.
const FRESH: Duration = Duration::from_secs(5 * 60);
/// Requests to each relay: the first also opens the connection, so only the
/// later ones are counted.
const PROBES: usize = 4;
const PROBE_TIMEOUT: Duration = Duration::from_secs(2);
/// The first request opens the connection: name, TCP and TLS, whose certificate check
/// on a phone can fetch a revocation list first. It took up to 1.2 s on the lab's phones
/// more than [`PROBE_TIMEOUT`] left once in a while, so they were never timed.
/// It is not counted, so it may take longer.
const FIRST_TIMEOUT: Duration = Duration::from_secs(8);
/// A relay that answered once but was not timed yet is tried again until this.
const PROBE_MOST: Duration = Duration::from_secs(10);
/// Between two such tries, for a line that refuses at once.
const PROBE_PAUSE: Duration = Duration::from_millis(250);
/// A round trip longer than this is not counted.
pub const MAX_MS: u32 = 10_000;
/// "Check again" measures anew at most this often.
pub const AGAIN_EVERY: Duration = Duration::from_secs(15);

/// One relay, by the address the service lists it with (the key of every
/// time sent back) and as iroh reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relay {
    pub name: String,
    pub url: RelayUrl,
}

/// The relay a test build was made for, or relay.lapi.sh.
pub fn default_list() -> Vec<Relay> {
    joining::relay_url()
        .ok()
        .map(|url| Relay {
            name: url.as_str().trim_end_matches('/').to_owned(),
            url,
        })
        .into_iter()
        .collect()
}

/// Whether a test build set its own relay; it then uses that one only.
pub fn test_build() -> bool {
    option_env!("LAUNCHER_RELAY_URL").is_some_and(|u| !u.trim().is_empty())
}

/// The relays of a list from the service: HTTPS addresses of our domain,
/// each once, at most [`MOST`]; the first is the default. An empty or junk
/// list gives the default relay.
pub fn parse(listed: &[String]) -> Vec<Relay> {
    let mut relays: Vec<Relay> = Vec::new();
    for relay in listed.iter().take(MOST).filter_map(|name| ours(name)) {
        if !relays.iter().any(|r| r.name == relay.name) {
            relays.push(relay);
        }
    }
    if relays.is_empty() {
        default_list()
    } else {
        relays
    }
}

/// A relay by the address the service names it with, when it is an HTTPS
/// address of our domain.
pub fn ours(name: &str) -> Option<Relay> {
    let host = name.strip_prefix("https://").unwrap_or_default();
    let fits = name.len() <= 200
        && (host == "lapi.sh" || host.ends_with(".lapi.sh"))
        && host
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'.' || b == b'-');
    let url = fits.then(|| name.parse::<RelayUrl>().ok()).flatten()?;
    Some(Relay {
        name: name.to_owned(),
        url,
    })
}

/// The city of a relay for the anonymous statistics: the three letters its name starts
/// with (`ist` of `https://ist1.relay.lapi.sh`), so a relay in a new city is counted
/// without a new launcher; `other` for anything else. The service knows our cities.
pub fn city_code(relay_url: Option<&str>) -> String {
    let host = relay_url
        .map(str::trim)
        .and_then(|url| url.strip_prefix("https://"))
        .and_then(|rest| rest.split(['/', ':']).next())
        .unwrap_or_default();
    if host == "relay.lapi.sh" {
        return "fra".to_owned();
    }
    host.strip_suffix(".relay.lapi.sh")
        .map(|name| name.trim_end_matches(|c: char| c.is_ascii_digit()))
        .filter(|code| crate::stats::usage::relay_city_fine(code))
        .unwrap_or("other")
        .to_owned()
}

/// Milliseconds to each relay, by the relay's listed address.
pub type Times = BTreeMap<String, u32>;

/// Where a relay stands, as the service lists it, for the interface's map:
/// the city's code and its name in the interface's language, the country and the point.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Place {
    /// Three lowercase letters, such as `fra`.
    pub code: String,
    /// The city in the language [`super::service::Client::relays`] asked for, else in
    /// the default one.
    pub name: String,
    /// ISO 3166-1 alpha-2, such as `DE`.
    pub country: String,
    pub lat: f64,
    pub lon: f64,
}

impl Place {
    fn fits(&self) -> bool {
        let name = self.name.chars().count();
        self.code.len() == 3
            && self.code.bytes().all(|b| b.is_ascii_lowercase())
            && (1..=40).contains(&name)
            && self.name.trim() == self.name
            && self.name.chars().all(name_char)
            && self.country.len() == 2
            && self.country.bytes().all(|b| b.is_ascii_uppercase())
            && self.lat.is_finite()
            && self.lon.is_finite()
            && (-90.0..=90.0).contains(&self.lat)
            && (-180.0..=180.0).contains(&self.lon)
    }
}

/// Whether a city's name may have `c`: a letter, or a mark or joiner that scripts write
/// words with, never a control, a sign that turns the text around or ASCII's own signs.
fn name_char(c: char) -> bool {
    match c {
        ' ' | '-' | '.' | '\'' | '\u{200C}' | '\u{200D}' => true,
        '\u{200B}'..='\u{206F}' | '\u{61C}' | '\u{FEFF}' => false,
        c if c.is_ascii() => c.is_ascii_alphabetic(),
        c => !c.is_control() && !c.is_whitespace(),
    }
}

/// Places by the relay's listed address.
pub type Places = BTreeMap<String, Place>;

/// The places the service gave for `relays`: only listed relays, only sane
/// places; anything else is left out, and the relay keeps no point.
pub fn places(relays: &[Relay], listed: &serde_json::Value) -> Places {
    let Some(listed) = listed.as_object() else {
        return Places::new();
    };
    relays
        .iter()
        .filter_map(|relay| {
            let place: Place = serde_json::from_value(listed.get(&relay.name)?.clone()).ok()?;
            place.fits().then(|| (relay.name.clone(), place))
        })
        .collect()
}

/// This computer's round trips to the relays, measured at most every few
/// minutes.
pub struct RelayTimes {
    http: reqwest::Client,
    last: tokio::sync::Mutex<Option<(Instant, Vec<Relay>, Times)>>,
}

impl RelayTimes {
    pub fn new(app_version: &str) -> Result<Self, String> {
        // Straight to the relays, as iroh's own connections go.
        let http = reqwest::Client::builder()
            .no_gzip()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(FIRST_TIMEOUT)
            .pool_max_idle_per_host(1)
            .user_agent(format!("Launcher/{app_version}"))
            .build()
            .map_err(|_| "The HTTPS client could not be created.".to_owned())?;
        Ok(Self {
            http,
            last: tokio::sync::Mutex::new(None),
        })
    }

    /// The times to `relays`, all measured at once; a relay that did not
    /// answer is left out.
    pub async fn times(&self, relays: &[Relay]) -> Times {
        self.measured(relays, FRESH).await.0
    }

    /// The times as [`Self::times`] gives them, and how long ago they were
    /// measured.
    pub async fn times_and_age(&self, relays: &[Relay]) -> (Times, Option<Duration>) {
        self.measured(relays, FRESH).await
    }

    /// The times measured anew, unless they were within [`AGAIN_EVERY`].
    pub async fn again(&self, relays: &[Relay]) -> (Times, Option<Duration>) {
        self.measured(relays, AGAIN_EVERY).await
    }

    /// The last times while younger than `fresh` and for the same relays,
    /// else new ones.
    async fn measured(&self, relays: &[Relay], fresh: Duration) -> (Times, Option<Duration>) {
        let mut last = self.last.lock().await;
        if let Some((at, measured, times)) = last.as_ref()
            && at.elapsed() < fresh
            && measured == relays
        {
            return (times.clone(), Some(at.elapsed()));
        }
        let probes = relays.iter().map(|relay| async {
            let ms = probe(&self.http, relay.url.as_str()).await?;
            Some((relay.name.clone(), ms))
        });
        let times: Times = futures_util::future::join_all(probes)
            .await
            .into_iter()
            .flatten()
            .collect();
        *last = Some((Instant::now(), relays.to_vec(), times.clone()));
        (times, Some(Duration::ZERO))
    }
}

/// The shortest of the later round trips of [`PROBES`] requests to the
/// relay's `/ping`, in milliseconds (at least 1).
///
/// A line that stalls for a moment stops only a near relay's short requests: a far one
/// is still at its first, which waits longer. So a relay that answered once is opened
/// anew, until one round trip is counted or [`PROBE_MOST`] is over.
async fn probe(http: &reqwest::Client, url: &str) -> Option<u32> {
    let ping = format!("{}/ping", url.trim_end_matches('/'));
    let begun = Instant::now();
    let mut best: Option<Duration> = None;
    let mut answered = false;
    while best.is_none() {
        let first = FIRST_TIMEOUT.min(PROBE_MOST.saturating_sub(begun.elapsed()));
        if !answers(http, &ping, first).await {
            // Not there, or refuses; one that answered before gets the time left.
            if !answered || begun.elapsed() >= PROBE_MOST {
                return None;
            }
            tokio::time::sleep(PROBE_PAUSE).await;
            continue;
        }
        answered = true;
        for _ in 1..PROBES {
            let started = Instant::now();
            // One that failed ends the timing with what it has.
            if !answers(http, &ping, PROBE_TIMEOUT).await {
                break;
            }
            let took = started.elapsed();
            best = Some(best.map_or(took, |b| b.min(took)));
        }
        if best.is_none() {
            if begun.elapsed() >= PROBE_MOST {
                return None;
            }
            tokio::time::sleep(PROBE_PAUSE).await;
        }
    }
    let ms = u32::try_from(best?.as_millis()).ok()?.max(1);
    (ms <= MAX_MS).then_some(ms)
}

/// Whether `ping` answers well within `wait`.
async fn answers(http: &reqwest::Client, ping: &str, wait: Duration) -> bool {
    match http.get(ping).timeout(wait).send().await {
        Ok(answer) if answer.status().is_success() => {
            // The body is the relay's own few bytes.
            let _ = answer.bytes().await;
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    #[test]
    fn only_our_relays_are_taken() {
        let mut listed: Vec<String> = [
            "https://relay.lapi.sh",
            "https://relay-asia.lapi.sh",
            "https://relay.lapi.sh",
            "http://relay-us.lapi.sh",
            "https://relay.example",
            "https://evil.lapi.sh.example",
            "https://RELAY.lapi.sh",
            "https://relay.lapi.sh/path",
            "https://relay.lapi.sh:8443",
        ]
        .map(str::to_owned)
        .into();
        while listed.len() < MOST {
            listed.push("https://relay.example".to_owned());
        }
        listed.push("https://relay-eu.lapi.sh".to_owned());
        let names: Vec<String> = parse(&listed).into_iter().map(|r| r.name).collect();
        assert_eq!(
            names,
            ["https://relay.lapi.sh", "https://relay-asia.lapi.sh"],
            "past the sixteenth entry nothing is read"
        );
        let names: Vec<String> = parse(&listed[MOST..]).into_iter().map(|r| r.name).collect();
        assert_eq!(names, ["https://relay-eu.lapi.sh"]);
        // Nothing usable: the default relay.
        assert_eq!(parse(&[]), default_list());
        assert_eq!(parse(&["junk".to_owned()]), default_list());
        let many: Vec<String> = (0..24).map(|n| format!("https://r{n}.lapi.sh")).collect();
        assert_eq!(parse(&many).len(), MOST);
    }

    #[test]
    fn only_sane_places_of_listed_relays_are_kept() {
        let relays = parse(&[
            "https://relay.lapi.sh".to_owned(),
            "https://ist1.relay.lapi.sh".to_owned(),
            "https://gru1.relay.lapi.sh".to_owned(),
            "https://ams1.relay.lapi.sh".to_owned(),
        ]);
        let good = serde_json::json!({"code": "fra", "name": "Frankfurt", "country": "DE", "lat": 50.11, "lon": 8.68});
        let listed = serde_json::json!({
            "https://relay.lapi.sh": good,
            "https://ist1.relay.lapi.sh": {"code": "IST", "name": "Istanbul", "country": "TR", "lat": 41.0, "lon": 29.0},
            "https://gru1.relay.lapi.sh": {"code": "gru", "name": "<b>São Paulo</b>", "country": "BR", "lat": -23.5, "lon": -46.6},
            "https://ams1.relay.lapi.sh": {"code": "ams", "name": "Amsterdam", "country": "NL", "lat": 152.0, "lon": 4.9},
            "https://evil.lapi.sh": good,
        });
        let kept = places(&relays, &listed);
        assert_eq!(kept.keys().collect::<Vec<_>>(), ["https://relay.lapi.sh"]);
        assert_eq!(kept["https://relay.lapi.sh"].name, "Frankfurt");
        // Marks and joiners of a script are part of its words; signs that turn the text
        // around or hide in it are not.
        for (name, fine) in [
            ("สันติอาโก", true),
            ("फ़्रैंकफ़र्ट", true),
            ("هنگ\u{200C}کنگ", true),
            ("Sant\u{202E}iago", false),
            ("Sant\u{200B}iago", false),
            ("Santiago\n", false),
            ("Santiago 2", false),
        ] {
            let listed = serde_json::json!({"https://relay.lapi.sh": {"code": "scl", "name": name, "country": "CL", "lat": 1.0, "lon": 1.0}});
            assert_eq!(
                places(&relays, &listed).len(),
                usize::from(fine),
                "{name:?}"
            );
        }
        // A name with letters of any script is fine; extra fields, junk types and
        // a list that is not an object give nothing.
        let ok = serde_json::json!({"https://relay.lapi.sh": {"code": "gru", "name": "São Paulo", "country": "BR", "lat": -23.5, "lon": -46.6}});
        assert_eq!(places(&relays, &ok).len(), 1);
        let extra = serde_json::json!({"https://relay.lapi.sh": {"code": "fra", "name": "Frankfurt", "country": "DE", "lat": 1.0, "lon": 1.0, "ip": "x"}});
        assert!(places(&relays, &extra).is_empty());
        assert!(places(&relays, &serde_json::json!(["x"])).is_empty());
        assert!(places(&relays, &serde_json::Value::Null).is_empty());
        let long = serde_json::json!({"https://relay.lapi.sh": {"code": "fra", "name": "a".repeat(41), "country": "DE", "lat": 1.0, "lon": 1.0}});
        assert!(places(&relays, &long).is_empty());
    }

    /// Every name the service may send, in every translation, is one the launcher shows.
    #[cfg(dev_tree)]
    #[test]
    fn every_city_the_service_names_is_shown() {
        let texts =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../services/worlds/texts");
        let mut names = 0;
        for file in std::fs::read_dir(texts).unwrap() {
            let file = std::fs::read_to_string(file.unwrap().path()).unwrap();
            let words: BTreeMap<String, String> = serde_json::from_str(&file).unwrap();
            for (key, name) in words {
                let place = Place {
                    code: key.strip_prefix("city.").unwrap().to_owned(),
                    name,
                    country: "DE".to_owned(),
                    lat: 0.0,
                    lon: 0.0,
                };
                assert!(place.fits(), "{place:?}");
                names += 1;
            }
        }
        assert!(names > 100, "{names}");
    }

    /// A local server that answers every request on one connection.
    async fn answering(status: &'static str) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    while let Ok(read) = socket.read(&mut buffer).await {
                        if read == 0 {
                            break;
                        }
                        let answer = format!("HTTP/1.1 {status}\r\ncontent-length: 0\r\n\r\n");
                        if socket.write_all(answer.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        format!("http://{address}")
    }

    #[tokio::test]
    async fn a_relay_is_timed_by_its_later_answers() {
        let times = RelayTimes::new("test").unwrap();
        let ms = probe(&times.http, &answering("200 OK").await)
            .await
            .unwrap();
        assert!((1..100).contains(&ms), "{ms}");
        assert_eq!(
            probe(&times.http, &answering("404 Not Found").await).await,
            None
        );
        // Nothing listens there.
        let closed = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}", listener.local_addr().unwrap())
        };
        assert_eq!(probe(&times.http, &closed).await, None);
    }

    #[tokio::test]
    async fn a_slow_first_answer_still_gets_the_relay_timed() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            let mut buffer = [0u8; 4096];
            let mut first = true;
            while let Ok(read) = socket.read(&mut buffer).await {
                if read == 0 {
                    break;
                }
                // Longer than a later request may take, as a phone's first one did.
                if first {
                    tokio::time::sleep(PROBE_TIMEOUT + Duration::from_millis(500)).await;
                    first = false;
                }
                let answer = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n";
                if socket.write_all(answer.as_bytes()).await.is_err() {
                    break;
                }
            }
        });
        let times = RelayTimes::new("test").unwrap();
        let ms = probe(&times.http, &format!("http://{address}"))
            .await
            .unwrap();
        assert!((1..100).contains(&ms), "{ms}");
    }

    /// A relay `far` away on a line that carries nothing in `quiet`, counted from `start`.
    async fn behind_a_stall(
        far: Duration,
        start: Instant,
        quiet: std::ops::Range<Duration>,
    ) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let quiet = quiet.clone();
                tokio::spawn(async move {
                    let mut buffer = [0u8; 4096];
                    while let Ok(read) = socket.read(&mut buffer).await {
                        if read == 0 {
                            break;
                        }
                        tokio::time::sleep(far).await;
                        if quiet.contains(&start.elapsed()) {
                            tokio::time::sleep(quiet.end.saturating_sub(start.elapsed())).await;
                        }
                        let answer = "HTTP/1.1 200 OK\r\ncontent-length: 0\r\n\r\n";
                        if socket.write_all(answer.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                });
            }
        });
        format!("http://{address}")
    }

    /// The near relay is already past its first, patient request when the line stalls, the
    /// far one is not: the near one alone went untimed, and friends side by side played
    /// through another continent.
    #[tokio::test]
    async fn a_line_that_stalls_does_not_hide_the_near_relay() {
        // Made first: reading the system's certificates takes longer than the near relay.
        let times = RelayTimes::new("test").unwrap();
        let start = Instant::now();
        let quiet = Duration::from_millis(30)..Duration::from_millis(2_600);
        let near = behind_a_stall(Duration::from_millis(20), start, quiet.clone()).await;
        let far = behind_a_stall(Duration::from_millis(200), start, quiet).await;
        let (near, far) = tokio::join!(probe(&times.http, &near), probe(&times.http, &far));
        let (near, far) = (near.expect("the near relay is timed"), far.unwrap());
        assert!((20..150).contains(&near), "{near}");
        assert!(near < far, "{near} {far}");
    }
}
