//! Microsoft WebView2 put in before the launcher. Without it the launcher
//! cannot open its window. The installer downloads Microsoft's standalone installer
//! itself, so the window can show real megabytes, speed and time left, resumes a broken
//! download where it stopped, checks Microsoft's signature on the file (whichever
//! source it came from) and runs it silently. The NSIS package inside then finds
//! WebView2 in place and skips its own download.
//!
//! This part knows nothing of Windows: the HTTP client comes in through [`Http`], so the
//! download's rules are tested on any system.

use std::collections::VecDeque;
use std::fs::{self, OpenOptions};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Microsoft's «Evergreen Standalone Installer» for x64 and arm64 (go.microsoft.com
/// redirects to the current version on Microsoft's download service).
pub const X64: &str = "https://go.microsoft.com/fwlink/?linkid=2124701";
pub const ARM64: &str = "https://go.microsoft.com/fwlink/?linkid=2099616";
/// Microsoft's page with the same installers, for "Download manually".
pub const MANUAL: &str = "https://developer.microsoft.com/microsoft-edge/webview2/#download";
/// About three times today's size (205 MB on 2026-11-01): anything larger is not it.
pub const MAX_BYTES: u64 = 640 * 1024 * 1024;
/// How the standalone installer is run: no window, for this user without UAC when the
/// player is not an administrator.
pub const INSTALL_ARGS: [&str; 2] = ["/silent", "/install"];
/// After this long Microsoft's installer is slower than usual; the window says so.
pub const SLOW_AFTER: Duration = Duration::from_secs(4 * 60);

/// Our mirror's copy of the same installers (services/mirror/src/webview2.rs): a
/// redirect to the current version it keeps.
pub const MIRROR_X64: &str = "https://mirror.lapi.sh/webview2/x64";
pub const MIRROR_ARM64: &str = "https://mirror.lapi.sh/webview2/arm64";

/// Where to download from, in order: Microsoft first, our mirror only when Microsoft
/// does not answer (the mirror rule). The signature check is the same for both.
pub fn sources(arm64: bool) -> Vec<&'static str> {
    if arm64 {
        vec![ARM64, MIRROR_ARM64]
    } else {
        vec![X64, MIRROR_X64]
    }
}

/// The name both of Microsoft's standalone installers carry in their version resource
/// (`OriginalFilename`), whatever their download is called: they are Edge Update's setup
/// with the runtime inside (checked on the x64 and ARM64 files, 2026-12-19).
pub const ORIGINAL_NAME: &str = "MicrosoftEdgeUpdateSetup.exe";

pub fn file_name(arm64: bool) -> &'static str {
    if arm64 {
        "MicrosoftEdgeWebView2RuntimeInstallerARM64.exe"
    } else {
        "MicrosoftEdgeWebView2RuntimeInstallerX64.exe"
    }
}

/// An address the client may ask: `https://host[:port]/path[?query]`, nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub host: String,
    pub port: u16,
    /// The path with its query, starting with `/`.
    pub path: String,
}

impl Url {
    pub fn parse(url: &str) -> Option<Self> {
        if url.len() > 2048 || !url.is_ascii() || url.bytes().any(|b| b <= b' ' || b == 0x7f) {
            return None;
        }
        let rest = url.strip_prefix("https://")?;
        let (authority, path) = match rest.find(['/', '?']) {
            Some(i) => (&rest[..i], &rest[i..]),
            None => (rest, "/"),
        };
        let path = if path.starts_with('?') {
            format!("/{path}")
        } else {
            path.to_owned()
        };
        let path = path.split('#').next().unwrap_or("/").to_owned();
        // No user names or passwords, no IPv6 brackets: none of our sources has them.
        if authority.contains(['@', '[', ']', '\\']) {
            return None;
        }
        let (host, port) = match authority.split_once(':') {
            Some((h, p)) => (h, p.parse::<u16>().ok().filter(|&p| p > 0)?),
            None => (authority, 443),
        };
        let host_ok = !host.is_empty()
            && host.len() <= 253
            && host.split('.').all(|label| {
                !label.is_empty()
                    && label.len() <= 63
                    && label
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'-')
                    && !label.starts_with('-')
                    && !label.ends_with('-')
            });
        host_ok.then(|| Self {
            host: host.to_ascii_lowercase(),
            port,
            path,
        })
    }
}

/// What a server answered, before its body.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Head {
    pub status: u16,
    /// The address after redirects: a resume asks it directly.
    pub final_url: String,
    pub etag: Option<String>,
    pub length: Option<u64>,
    /// `Content-Range: bytes <start>-<end>/<total>`.
    pub range: Option<(u64, Option<u64>)>,
}

/// `bytes 100-199/1000` as (100, Some(1000)); `/*` as no total.
pub fn parse_content_range(value: &str) -> Option<(u64, Option<u64>)> {
    let rest = value.trim().strip_prefix("bytes ")?;
    let (span, total) = rest.split_once('/')?;
    let (start, end) = span.split_once('-')?;
    let (start, end) = (start.parse::<u64>().ok()?, end.parse::<u64>().ok()?);
    if end < start {
        return None;
    }
    let total = match total {
        "*" => None,
        t => Some(t.parse::<u64>().ok().filter(|&t| t > end)?),
    };
    Some((start, total))
}

#[derive(Debug)]
// The details are for tests and debugging; the window tells only the kind.
#[allow(dead_code)]
pub enum NetError {
    /// No answer, or the connection broke (Windows' number, 0 without one): what came is
    /// kept for a resume.
    Offline(u32),
    /// An answer that is not the file.
    Refused(u16),
    /// Larger than any WebView2 installer, or larger than it said.
    TooLarge,
    /// The download folder cannot be written (full disk, no access).
    Disk(io::Error),
    Canceled,
}

/// An HTTP client: GET with an optional resume (`from` bytes, `If-Range` tag).
pub trait Http {
    type Body: Read;
    fn get(
        &mut self,
        url: &str,
        resume: Option<(u64, &str)>,
    ) -> Result<(Head, Self::Body), NetError>;
}

/// The download's files in its folder: the finished installer, the part being written
/// and where the part came from (its final address and version tag).
struct Files {
    done: PathBuf,
    part: PathBuf,
    tag: PathBuf,
    /// Which source the finished file came from, for a later try that finds it.
    from: PathBuf,
}

/// The names a download keeps in its folder: the file, its part, the part's tag and the
/// finished file's source. Whoever tidies the folder leaves all of them.
pub fn own_names(name: &str) -> [String; 4] {
    [
        name.to_owned(),
        format!("{name}.part"),
        format!("{name}.tag"),
        format!("{name}.from"),
    ]
}

impl Files {
    fn new(dir: &Path, name: &str) -> Self {
        let [done, part, tag, from] = own_names(name).map(|name| dir.join(name));
        Self {
            done,
            part,
            tag,
            from,
        }
    }

    /// The part's address and tag, if both look sane.
    fn read_tag(&self) -> Option<(String, String)> {
        let text = fs::read_to_string(&self.tag).ok()?;
        if text.len() > 4096 {
            return None;
        }
        let (url, etag) = text.split_once('\n')?;
        let etag = etag.trim_end_matches('\n');
        (Url::parse(url).is_some() && !etag.is_empty() && !etag.contains(['\r', '\n']))
            .then(|| (url.to_owned(), etag.to_owned()))
    }

    fn write_tag(&self, head: &Head) -> io::Result<()> {
        match &head.etag {
            Some(etag)
                if Url::parse(&head.final_url).is_some()
                    && etag.len() < 512
                    && !etag.contains(['\r', '\n']) =>
            {
                fs::write(&self.tag, format!("{}\n{etag}", head.final_url))
            }
            // Without a tag a resume cannot be sure it is the same file.
            _ => match fs::remove_file(&self.tag) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }
}

/// Bytes so far and the total when known.
pub type OnProgress<'a> = &'a mut dyn FnMut(u64, Option<u64>);

/// The standalone installer in `dir`: an earlier finished download, or downloaded now
/// from the first source that answers, resuming a part left by a break.
#[cfg(test)]
pub fn fetch<H: Http>(
    http: &mut H,
    sources: &[&str],
    dir: &Path,
    name: &str,
    progress: OnProgress,
    cancel: &dyn Fn() -> bool,
) -> Result<PathBuf, NetError> {
    fetch_noting(http, sources, dir, name, progress, cancel).map(|(path, _)| path)
}

/// [`fetch`], with the place in `sources` the file came from (for the statistics:
/// Microsoft or the mirror), `None` for a file an earlier try finished.
pub fn fetch_noting<H: Http>(
    http: &mut H,
    sources: &[&str],
    dir: &Path,
    name: &str,
    progress: OnProgress,
    cancel: &dyn Fn() -> bool,
) -> Result<(PathBuf, Option<usize>), NetError> {
    let files = Files::new(dir, name);
    if fs::metadata(&files.done).is_ok_and(|m| m.is_file() && m.len() > 0) {
        // Where it came from, as the try that finished it noted: a file from
        // Microsoft is checked as Microsoft's (no revocation lists needed) again.
        let from = fs::read_to_string(&files.from)
            .ok()
            .filter(|t| t.len() <= 4096)
            .and_then(|t| sources.iter().position(|source| *source == t));
        return Ok((files.done, from));
    }
    // A part left by a break is resumed from the servers it came from first: another
    // source would start it again from nothing (`fetch_from` keeps one part).
    let from = files
        .read_tag()
        .filter(|_| fs::metadata(&files.part).is_ok_and(|m| m.len() > 0))
        .map(|(url, _)| url);
    let mut order: Vec<(usize, &&str)> = sources.iter().enumerate().collect();
    if let Some(url) = &from {
        order.sort_by_key(|(_, source)| !same_servers(source, url));
    }
    let mut last = NetError::Offline(0);
    for (at, source) in order {
        match fetch_from(http, source, &files, progress, cancel) {
            Ok(()) => {
                fs::rename(&files.part, &files.done).map_err(NetError::Disk)?;
                let _ = fs::remove_file(&files.tag);
                let _ = fs::write(&files.from, source.as_bytes());
                return Ok((files.done, Some(at)));
            }
            Err(e @ (NetError::Canceled | NetError::Disk(_))) => return Err(e),
            Err(e) => last = e,
        }
    }
    Err(last)
}

/// Bytes already in the part.
pub fn partial(dir: &Path, name: &str) -> u64 {
    fs::metadata(Files::new(dir, name).part).map_or(0, |m| m.len())
}

/// Forgets a download whose file failed its check.
pub fn discard(dir: &Path, name: &str) {
    let files = Files::new(dir, name);
    for path in [&files.done, &files.part, &files.tag, &files.from] {
        let _ = fs::remove_file(path);
    }
}

/// Whose servers an address is on: Microsoft's, our mirror's or our updates', at port 443.
fn servers(url: &str) -> Option<&'static str> {
    let url = Url::parse(url).filter(|u| u.port == 443)?;
    let host = url.host.to_ascii_lowercase();
    if host == "microsoft.com" || host.ends_with(".microsoft.com") {
        Some("microsoft")
    } else if host == "mirror.lapi.sh" {
        Some("mirror")
    } else if crate::repair::HOSTS.contains(&host.as_str()) {
        // The same file on every way in.
        Some("updates")
    } else {
        None
    }
}

/// Whether a part's address is on the same servers as the source now asked.
fn same_servers(source: &str, part: &str) -> bool {
    servers(source).is_some_and(|s| servers(part) == Some(s))
}

fn fetch_from<H: Http>(
    http: &mut H,
    source: &str,
    files: &Files,
    progress: OnProgress,
    cancel: &dyn Fn() -> bool,
) -> Result<(), NetError> {
    let have = fs::metadata(&files.part).map_or(0, |m| m.len());
    // A resume asks the address the part came from, with its tag: the server sends
    // the rest (206) only if the file is still the same, otherwise all of it (200).
    // The tag is a file anyone at the computer may write: it is taken only for this
    // source's own servers, on the usual port.
    let resumed = match files.read_tag() {
        Some((url, etag)) if have > 0 && have < MAX_BYTES && same_servers(source, &url) => {
            match http.get(&url, Some((have, &etag))) {
                Ok((head, body)) => match head.status {
                    206 if head.range.map(|r| r.0) == Some(have) => Some((head, body, have)),
                    200 => Some((head, body, 0)),
                    _ => None,
                },
                Err(NetError::Canceled) => return Err(NetError::Canceled),
                Err(_) => None,
            }
        }
        _ => None,
    };
    let (head, mut body, start) = match resumed {
        Some(r) => r,
        None => {
            let (head, body) = http.get(source, None)?;
            if head.status != 200 {
                return Err(NetError::Refused(head.status));
            }
            (head, body, 0)
        }
    };
    let total = if start > 0 {
        head.range.and_then(|r| r.1)
    } else {
        head.length
    };
    if total.is_some_and(|t| t > MAX_BYTES || t == 0) {
        return Err(NetError::TooLarge);
    }
    files.write_tag(&head).map_err(NetError::Disk)?;
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&files.part)
        .map_err(NetError::Disk)?;
    file.set_len(start).map_err(NetError::Disk)?;
    file.seek(SeekFrom::Start(start)).map_err(NetError::Disk)?;
    let mut got = start;
    progress(got, total);
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        if cancel() {
            return Err(NetError::Canceled);
        }
        let n = match body.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => {
                let number = e.raw_os_error().and_then(|n| u32::try_from(n).ok());
                return Err(NetError::Offline(number.unwrap_or(0)));
            }
        };
        got += n as u64;
        if got > MAX_BYTES || total.is_some_and(|t| got > t) {
            drop(file);
            let _ = fs::remove_file(&files.part);
            let _ = fs::remove_file(&files.tag);
            return Err(NetError::TooLarge);
        }
        file.write_all(&buf[..n]).map_err(NetError::Disk)?;
        progress(got, total);
    }
    file.sync_all().map_err(NetError::Disk)?;
    match total {
        Some(t) if got < t => Err(NetError::Offline(0)),
        None if got == 0 => Err(NetError::Refused(head.status)),
        _ => Ok(()),
    }
}

/// Download speed over the last few seconds, and the time left at that speed.
#[derive(Debug, Default)]
pub struct Rate {
    samples: VecDeque<(Duration, u64)>,
}

impl Rate {
    const WINDOW: Duration = Duration::from_secs(4);

    /// Bytes so far at `at` (time since the download began).
    pub fn add(&mut self, at: Duration, got: u64) {
        // A restart from zero (the file changed) starts the count again.
        if self.samples.back().is_some_and(|&(_, g)| got < g) {
            self.samples.clear();
        }
        self.samples.push_back((at, got));
        while self
            .samples
            .front()
            .is_some_and(|&(t, _)| at.saturating_sub(t) > Self::WINDOW)
            && self.samples.len() > 2
        {
            self.samples.pop_front();
        }
    }

    /// Bytes a second, once a second of samples is there.
    pub fn per_sec(&self) -> Option<u64> {
        let (&(t0, g0), &(t1, g1)) = (self.samples.front()?, self.samples.back()?);
        let span = t1.saturating_sub(t0).as_secs_f64();
        (span >= 1.0).then(|| ((g1 - g0) as f64 / span) as u64)
    }

    /// Seconds left for the rest of `total`.
    pub fn eta(&self, got: u64, total: Option<u64>) -> Option<u32> {
        let speed = self.per_sec().filter(|&s| s > 0)?;
        let left = total?.saturating_sub(got);
        u32::try_from(left.div_ceil(speed)).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use std::io::Cursor;

    /// A server with one file at an address, reached through a redirecting one.
    struct Fake {
        file: Vec<u8>,
        etag: String,
        /// Bytes sent before the connection breaks, per request.
        cut: Vec<Option<usize>>,
        asked: Vec<(String, Option<(u64, String)>)>,
        down: HashMap<String, bool>,
        honour_range: bool,
    }

    const LINK: &str = "https://go.microsoft.com/fwlink/?linkid=2124701";
    const FILE: &str = "https://msedge.sf.dl.delivery.mp.microsoft.com/files/a/x.exe";

    impl Fake {
        fn new(len: usize) -> Self {
            Self {
                file: (0..len).map(|i| (i % 251) as u8).collect(),
                etag: "\"v1\"".into(),
                cut: Vec::new(),
                asked: Vec::new(),
                down: HashMap::new(),
                honour_range: true,
            }
        }
    }

    impl Http for Fake {
        type Body = Cursor<Vec<u8>>;

        fn get(
            &mut self,
            url: &str,
            resume: Option<(u64, &str)>,
        ) -> Result<(Head, Self::Body), NetError> {
            self.asked
                .push((url.to_owned(), resume.map(|(f, t)| (f, t.to_owned()))));
            if self.down.get(url).copied().unwrap_or(false) {
                return Err(NetError::Offline(12029));
            }
            if url != LINK && url != FILE {
                return Ok((
                    Head {
                        status: 404,
                        final_url: url.into(),
                        ..Head::default()
                    },
                    Cursor::new(Vec::new()),
                ));
            }
            let len = self.file.len() as u64;
            let (status, from) = match resume {
                Some((from, tag)) if tag == self.etag && self.honour_range => (206, from),
                _ => (200, 0),
            };
            let mut body = self.file[from as usize..].to_vec();
            if let Some(Some(cut)) = self.cut.first().copied() {
                body.truncate(cut);
            }
            if !self.cut.is_empty() {
                self.cut.remove(0);
            }
            let head = Head {
                status,
                final_url: FILE.into(),
                etag: Some(self.etag.clone()),
                length: Some(len - from),
                range: (status == 206).then_some((from, Some(len))),
            };
            Ok((head, Cursor::new(body)))
        }
    }

    fn dir(name: &str) -> PathBuf {
        let d =
            std::env::temp_dir().join(format!("launcher-setup-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    type Seen = Vec<(u64, Option<u64>)>;

    fn run(fake: &mut Fake, dir: &Path) -> (Result<PathBuf, NetError>, Seen) {
        let mut seen = Vec::new();
        let r = fetch(
            fake,
            &[LINK],
            dir,
            "w.exe",
            &mut |g, t| seen.push((g, t)),
            &|| false,
        );
        (r, seen)
    }

    #[test]
    fn downloads_whole_and_reports_progress() {
        let d = dir("whole");
        let mut fake = Fake::new(200_000);
        let (r, seen) = run(&mut fake, &d);
        let path = r.unwrap();
        assert_eq!(fs::read(path).unwrap(), fake.file);
        assert_eq!(seen.first(), Some(&(0, Some(200_000))));
        assert_eq!(seen.last(), Some(&(200_000, Some(200_000))));
        assert!(!d.join("w.exe.part").exists() && !d.join("w.exe.tag").exists());
    }

    #[test]
    fn a_break_resumes_where_it_stopped() {
        let d = dir("resume");
        let mut fake = Fake::new(300_000);
        fake.cut = vec![Some(120_000)];
        let (r, _) = run(&mut fake, &d);
        assert!(matches!(r, Err(NetError::Offline(_))));
        assert_eq!(partial(&d, "w.exe"), 120_000);
        let (r, seen) = run(&mut fake, &d);
        assert_eq!(fs::read(r.unwrap()).unwrap(), fake.file);
        // The second request went straight to the file, from byte 120 000, with the tag.
        assert_eq!(
            fake.asked[1],
            (FILE.to_owned(), Some((120_000, "\"v1\"".to_owned())))
        );
        assert_eq!(seen.first(), Some(&(120_000, Some(300_000))));
    }

    #[test]
    fn a_part_is_resumed_from_its_own_servers_first() {
        let d = dir("resume-first");
        let mut fake = Fake::new(300_000);
        fake.cut = vec![Some(120_000)];
        let (r, _) = run(&mut fake, &d);
        assert!(matches!(r, Err(NetError::Offline(_))));
        // The next try lists the mirror first: the part is Microsoft's, so Microsoft's
        // servers are asked first, for the rest.
        let r = fetch(
            &mut fake,
            &[MIRROR_X64, LINK],
            &d,
            "w.exe",
            &mut |_, _| {},
            &|| false,
        );
        assert_eq!(fs::read(r.unwrap()).unwrap(), fake.file);
        assert_eq!(
            fake.asked[1],
            (FILE.to_owned(), Some((120_000, "\"v1\"".to_owned())))
        );
        assert!(!fake.asked.iter().any(|(u, _)| u == MIRROR_X64));
    }

    #[test]
    fn a_changed_file_starts_again() {
        let d = dir("changed");
        let mut fake = Fake::new(100_000);
        fake.cut = vec![Some(40_000)];
        let _ = run(&mut fake, &d);
        fake.etag = "\"v2\"".into();
        fake.file = vec![7u8; 90_000];
        let (r, _) = run(&mut fake, &d);
        assert_eq!(fs::read(r.unwrap()).unwrap(), vec![7u8; 90_000]);
    }

    #[test]
    fn the_source_the_file_came_from_is_told() {
        let d = dir("source");
        let mut fake = Fake::new(20_000);
        let first = "https://go.microsoft.com/fwlink/?linkid=1";
        fake.down.insert(first.into(), true);
        let mut none = |_: u64, _: Option<u64>| {};
        let (_, at) =
            fetch_noting(&mut fake, &[first, LINK], &d, "w.exe", &mut none, &|| false).unwrap();
        assert_eq!(at, Some(1));
        // The finished file is kept for the next try, with the source it came from.
        let (_, at) =
            fetch_noting(&mut fake, &[first, LINK], &d, "w.exe", &mut none, &|| false).unwrap();
        assert_eq!(at, Some(1));
        // A source no longer asked is none.
        let (_, at) = fetch_noting(&mut fake, &[first], &d, "w.exe", &mut none, &|| false).unwrap();
        assert_eq!(at, None);
        discard(&d, "w.exe");
        let (_, at) = fetch_noting(&mut fake, &[LINK], &d, "w.exe", &mut none, &|| false).unwrap();
        assert_eq!(at, Some(0));
    }

    #[test]
    fn a_dead_resume_address_falls_back_to_the_source() {
        let d = dir("dead");
        let mut fake = Fake::new(50_000);
        fake.cut = vec![Some(10_000)];
        let _ = run(&mut fake, &d);
        fake.down.insert(FILE.into(), true);
        let r = run(&mut fake, &d).0;
        // The source redirects to the same (now dead) file: here it answers itself.
        assert!(r.is_ok() || matches!(r, Err(NetError::Offline(_))));
        assert_eq!(fake.asked.last().unwrap().0, LINK);
    }

    #[test]
    fn a_server_ignoring_the_range_gives_the_whole_file_again() {
        let d = dir("norange");
        let mut fake = Fake::new(60_000);
        fake.cut = vec![Some(30_000)];
        let _ = run(&mut fake, &d);
        fake.honour_range = false;
        let (r, _) = run(&mut fake, &d);
        assert_eq!(fs::read(r.unwrap()).unwrap(), fake.file);
    }

    #[test]
    fn a_part_resumes_only_from_its_sources_own_servers() {
        assert!(same_servers(LINK, FILE));
        assert!(same_servers(
            MIRROR_X64,
            "https://mirror.lapi.sh/webview2/x64?x=1"
        ));
        for planted in [
            "https://evil.example:8443/steal?x=1",
            "https://evil.example/x",
            "https://microsoft.com.evil.example/x",
            "https://msedge.sf.dl.delivery.mp.microsoft.com:8443/x",
            "https://mirror.lapi.sh/webview2/x64",
        ] {
            assert!(!same_servers(LINK, planted), "{planted}");
        }
        assert!(!same_servers(MIRROR_X64, FILE));
        // A planted part and tag: the address is not asked, the source is, from the start.
        let d = dir("planted");
        let mut fake = Fake::new(1000);
        fs::write(d.join("w.exe.part"), [7u8; 10]).unwrap();
        fs::write(
            d.join("w.exe.tag"),
            "https://evil.example:8443/steal?x=1\n\"t\"",
        )
        .unwrap();
        let (r, _) = run(&mut fake, &d);
        assert_eq!(fs::read(r.unwrap()).unwrap(), fake.file);
        assert!(!fake.asked.iter().any(|(u, _)| u.contains("evil")));
    }

    #[test]
    fn junk_answers_are_refused() {
        let d = dir("junk");
        let mut fake = Fake::new(10);
        let r = fetch(
            &mut fake,
            &["https://example.org/x"],
            &d,
            "w.exe",
            &mut |_, _| {},
            &|| false,
        );
        assert!(matches!(r, Err(NetError::Refused(404))));
        struct Liar;
        impl Http for Liar {
            type Body = io::Repeat;
            fn get(
                &mut self,
                _: &str,
                _: Option<(u64, &str)>,
            ) -> Result<(Head, io::Repeat), NetError> {
                Ok((
                    Head {
                        status: 200,
                        final_url: FILE.into(),
                        length: Some(MAX_BYTES + 1),
                        ..Head::default()
                    },
                    io::repeat(0),
                ))
            }
        }
        let r = fetch(&mut Liar, &[LINK], &d, "w.exe", &mut |_, _| {}, &|| false);
        assert!(matches!(r, Err(NetError::TooLarge)));
        // No length, endless body: stopped at the cap, nothing left behind.
        struct Endless;
        impl Http for Endless {
            type Body = io::Repeat;
            fn get(
                &mut self,
                _: &str,
                _: Option<(u64, &str)>,
            ) -> Result<(Head, io::Repeat), NetError> {
                Ok((
                    Head {
                        status: 200,
                        final_url: FILE.into(),
                        ..Head::default()
                    },
                    io::repeat(1),
                ))
            }
        }
        let r = fetch(&mut Endless, &[LINK], &d, "w.exe", &mut |_, _| {}, &|| {
            false
        });
        assert!(matches!(r, Err(NetError::TooLarge)));
        assert_eq!(partial(&d, "w.exe"), 0);
    }

    #[test]
    fn the_mirror_is_asked_only_when_microsoft_does_not_answer() {
        assert_eq!(sources(false), vec![X64, MIRROR_X64]);
        assert_eq!(sources(true), vec![ARM64, MIRROR_ARM64]);
        let d = dir("mirror");
        let mut fake = Fake::new(1000);
        fake.down.insert(LINK.into(), true);
        // The fake answers the mirror's address like the file's.
        let r = fetch(
            &mut fake,
            &[LINK, FILE],
            &d,
            "w.exe",
            &mut |_, _| {},
            &|| false,
        );
        assert_eq!(fs::read(r.unwrap()).unwrap(), fake.file);
        assert_eq!(fake.asked.len(), 2);
        // Microsoft answering: the mirror is never asked.
        let d = dir("mirror2");
        let mut fake = Fake::new(1000);
        let _ = fetch(
            &mut fake,
            &[LINK, FILE],
            &d,
            "w.exe",
            &mut |_, _| {},
            &|| false,
        );
        assert_eq!(fake.asked.len(), 1);
    }

    /// What the folder is tidied to (`work::own_folder`) holds all of a finished download,
    /// so the next try still knows Microsoft's file as Microsoft's.
    #[test]
    fn the_folders_own_files_are_the_downloads() {
        let d = dir("names");
        let mut fake = Fake::new(1000);
        fetch(&mut fake, &[LINK], &d, "w.exe", &mut |_, _| {}, &|| false).unwrap();
        let names = own_names("w.exe");
        let mut left = 0;
        for entry in fs::read_dir(&d).unwrap() {
            let name = entry.unwrap().file_name();
            assert!(names.iter().any(|n| **n == *name), "{name:?}");
            left += 1;
        }
        assert_eq!(left, 2);
        let again = fetch_noting(
            &mut fake,
            &[FILE, LINK],
            &d,
            "w.exe",
            &mut |_, _| {},
            &|| false,
        );
        assert_eq!(again.unwrap().1, Some(1));
    }

    #[test]
    fn a_cancel_stops_and_keeps_the_part() {
        let d = dir("cancel");
        let mut fake = Fake::new(500_000);
        let calls = std::cell::Cell::new(0);
        let r = fetch(&mut fake, &[LINK], &d, "w.exe", &mut |_, _| {}, &|| {
            calls.set(calls.get() + 1);
            calls.get() > 3
        });
        assert!(matches!(r, Err(NetError::Canceled)));
        assert!(partial(&d, "w.exe") > 0);
    }

    #[test]
    fn a_planted_tag_is_not_followed_anywhere() {
        let d = dir("tag");
        fs::write(d.join("w.exe.part"), b"abc").unwrap();
        fs::write(d.join("w.exe.tag"), "http://evil.example/x\n\"v1\"").unwrap();
        let mut fake = Fake::new(1000);
        let (r, _) = run(&mut fake, &d);
        assert!(r.is_ok());
        assert_eq!(fake.asked[0].0, LINK);
    }

    #[test]
    fn urls_are_read_strictly() {
        let u = Url::parse(LINK).unwrap();
        assert_eq!(
            (u.host.as_str(), u.port, u.path.as_str()),
            ("go.microsoft.com", 443, "/fwlink/?linkid=2124701")
        );
        let u = Url::parse("https://a.example:8443?x=1#frag").unwrap();
        assert_eq!((u.port, u.path.as_str()), (8443, "/?x=1"));
        for bad in [
            "http://go.microsoft.com/",
            "https://user@host/",
            "https://[::1]/",
            "https:///x",
            "https://host:0/",
            "https://host:99999/",
            "https://ho st/",
            "https://-host/",
            "https://host/\u{0}",
            "https://hóst/",
            "ftp://host/",
        ] {
            assert_eq!(Url::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn content_ranges() {
        assert_eq!(
            parse_content_range("bytes 100-199/1000"),
            Some((100, Some(1000)))
        );
        assert_eq!(parse_content_range("bytes 0-0/*"), Some((0, None)));
        for bad in [
            "bytes 5-1/10",
            "bytes 0-9/5",
            "items 0-1/2",
            "bytes x-1/2",
            "",
        ] {
            assert_eq!(parse_content_range(bad), None, "{bad}");
        }
    }

    #[test]
    fn speed_and_time_left() {
        let mut r = Rate::default();
        assert_eq!(r.per_sec(), None);
        r.add(Duration::from_millis(0), 0);
        r.add(Duration::from_millis(500), 2_000_000);
        assert_eq!(r.per_sec(), None);
        r.add(Duration::from_secs(2), 8_000_000);
        assert_eq!(r.per_sec(), Some(4_000_000));
        assert_eq!(r.eta(8_000_000, Some(20_000_000)), Some(3));
        assert_eq!(r.eta(8_000_000, None), None);
        // Old samples leave the window.
        r.add(Duration::from_secs(10), 9_000_000);
        r.add(Duration::from_secs(11), 10_000_000);
        assert_eq!(r.per_sec(), Some(1_000_000));
    }
}
