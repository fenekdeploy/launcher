//! "Worried it's a virus": is the launcher's file the one the antiviruses looked
//! at? Its SHA-256 is looked up in what the mods service last read at VirusTotal; where
//! that says nothing, its signature is looked at. Nothing about the computer is sent: the
//! whole list comes, and the file is found in it here.

use std::io::Read as _;
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use super::http::WinHttp;
use super::trust;
use crate::help::{self, Verdict};
use crate::log;
use crate::plan::LAUNCHER_EXE;
use crate::ui::layout::Scanned;
use crate::webview::Http as _;

/// What VirusTotal said of our files, as the mods service read it.
const LIST: &str = "/v1/site/virustotal";
/// The service's own address and its edges, for a network without the first.
const HOSTS: [&str; 3] = ["mods.lapi.sh", "mods.eu.lapi.sh", "mods.cn.lapi.sh"];
/// The screen that says what goes on is there this long at least.
const SEEN: Duration = Duration::from_millis(700);

/// What was found, and the file's SHA-256 for its report's address.
pub type Found = (Scanned, String);

pub struct Scanner {
    found: Arc<Mutex<Option<Found>>>,
}

impl Scanner {
    pub fn start(program: String) -> Self {
        let found = Arc::new(Mutex::new(None));
        let result = Arc::clone(&found);
        std::thread::spawn(move || {
            let started = Instant::now();
            let end = scan(&Path::new(&program).join(LAUNCHER_EXE));
            log::line(match end.0 {
                Scanned::Verdict(v) if v.flagged > 0 => "scan end=flagged",
                Scanned::Verdict(_) => "scan end=clean",
                Scanned::Signed => "scan end=signed",
                Scanned::Changed => "scan end=changed",
                Scanned::Unknown => "scan end=unknown",
            });
            std::thread::sleep(SEEN.saturating_sub(started.elapsed()));
            *result.lock().unwrap_or_else(PoisonError::into_inner) = Some(end);
        });
        Self { found }
    }

    pub fn result(&self) -> Option<Found> {
        let mut found = self.found.lock().unwrap_or_else(PoisonError::into_inner);
        found.take()
    }
}

fn scan(exe: &Path) -> Found {
    let sha256 = std::fs::read(exe)
        .ok()
        .map(|bytes| crate::reason::hex(&crate::reason::sha256(&bytes)));
    // Read of this very file: no signature is needed on top. A file that cannot be read
    // has nothing to be looked up by.
    let verdict = sha256.as_deref().and_then(verdict);
    let sha256 = sha256.unwrap_or_default();
    if let Some(verdict) = verdict {
        return (Scanned::Verdict(verdict), sha256);
    }
    let scanned = if trust::changed(exe) {
        Scanned::Changed
    } else if trust::signed_as_we_are(exe) {
        Scanned::Signed
    } else {
        Scanned::Unknown
    };
    (scanned, sha256)
}

fn verdict(sha256: &str) -> Option<Verdict> {
    let mut http = WinHttp::for_records()?;
    let files = HOSTS.iter().find_map(|host| {
        let (head, body) = http.get(&format!("https://{host}{LIST}"), None).ok()?;
        let mut list = String::new();
        let most = help::MAX_LIST as u64 + 1;
        body.take(most).read_to_string(&mut list).ok()?;
        (head.status == 200).then(|| help::scanned_files(&list))?
    })?;
    help::verdict(&files, sha256)
}
