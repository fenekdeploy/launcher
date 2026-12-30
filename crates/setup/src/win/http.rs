//! HTTPS through Windows' own WinHTTP: its TLS, its proxy settings, no new
//! library. Used for Microsoft WebView2 (`crate::webview`) and for the uninstaller's
//! one answer (`crate::reason`).

use std::ffi::c_void;
use std::io::{self, Read};
use std::ptr::null_mut;

use windows::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_FLAG_SECURE,
    WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS, WINHTTP_OPTION_REDIRECT_POLICY,
    WINHTTP_OPTION_URL, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_CONTENT_RANGE,
    WINHTTP_QUERY_ETAG, WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE,
    WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
    WinHttpQueryHeaders, WinHttpQueryOption, WinHttpReadData, WinHttpReceiveResponse,
    WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
};
use windows::core::{HSTRING, PCWSTR, w};

use crate::webview::{Head, Http, NetError, Url, parse_content_range};

/// `WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP`: redirects stay on HTTPS.
const REDIRECT_HTTPS_ONLY: u32 = 1;
const MAX_REDIRECTS: u32 = 5;

/// A WinHTTP handle, closed when dropped.
struct Handle(*mut c_void);

impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: a handle WinHTTP gave us, closed once.
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

// SAFETY: WinHTTP handles may be used from any thread; each is used by one at a time.
unsafe impl Send for Handle {}

pub struct WinHttp {
    session: Handle,
}

impl WinHttp {
    pub fn new() -> Option<Self> {
        let agent = HSTRING::from(format!("FenekLauncherSetup/{}", env!("CARGO_PKG_VERSION")));
        // SAFETY: plain calls; the session is closed by its Handle.
        unsafe {
            let session = WinHttpOpen(
                &agent,
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            );
            if session.is_null() {
                return None;
            }
            // Resolve, connect, send, receive: a stalled connection ends in 30 s and
            // the download resumes on "Try again".
            let _ = WinHttpSetTimeouts(session, 15_000, 15_000, 30_000, 30_000);
            Some(Self {
                session: Handle(session),
            })
        }
    }

    /// A session for short anonymous records: a way in that does not answer in a
    /// few seconds is left for the next.
    pub fn for_records() -> Option<Self> {
        let http = Self::new()?;
        // SAFETY: our own open session.
        unsafe {
            let _ = WinHttpSetTimeouts(http.session.0, 4_000, 4_000, 5_000, 5_000);
        }
        Some(http)
    }
}

/// An answer's body; the request closes before its connection.
pub struct Body {
    request: Handle,
    _connect: Handle,
}

impl Read for Body {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let mut n = 0u32;
        let len = u32::try_from(buf.len()).unwrap_or(u32::MAX);
        // SAFETY: reads at most `len` bytes into `buf`.
        unsafe { WinHttpReadData(self.request.0, buf.as_mut_ptr().cast(), len, &mut n) }
            .map_err(|e| io::Error::from_raw_os_error(number_of(&e) as i32))?;
        Ok(n as usize)
    }
}

/// Windows' own number of an error (12007: the name was not found).
fn number_of(e: &windows::core::Error) -> u32 {
    e.code().0 as u32 & 0xffff
}

fn offline(e: windows::core::Error) -> NetError {
    NetError::Offline(number_of(&e))
}

/// A header as text, at most 8 KB.
fn header(request: *mut c_void, info: u32) -> Option<String> {
    let mut len = 0u32;
    // SAFETY: the first call only asks the size; the second fills a buffer of it.
    unsafe {
        let _ = WinHttpQueryHeaders(request, info, PCWSTR::null(), None, &mut len, null_mut());
        if len == 0 || len > 8192 {
            return None;
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        WinHttpQueryHeaders(
            request,
            info,
            PCWSTR::null(),
            Some(buf.as_mut_ptr().cast()),
            &mut len,
            null_mut(),
        )
        .ok()?;
        String::from_utf16(&buf[..(len as usize / 2).min(buf.len())]).ok()
    }
}

/// A header that holds a number, read as text: `WINHTTP_QUERY_FLAG_NUMBER64` is not
/// known to every Windows 10, and a length that cannot be read would take a cut
/// download for a whole one.
fn number(request: *mut c_void, info: u32) -> Option<u64> {
    parse_number(&header(request, info)?)
}

/// A header's number: digits only, at most 19 of them.
fn parse_number(text: &str) -> Option<u64> {
    let text = text.trim();
    (!text.is_empty() && text.len() <= 19 && text.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn status(request: *mut c_void) -> u16 {
    let mut value = 0u32;
    let mut len = 4u32;
    // SAFETY: a 4-byte number into a 4-byte value.
    let ok = unsafe {
        WinHttpQueryHeaders(
            request,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&mut value as *mut u32).cast()),
            &mut len,
            null_mut(),
        )
    };
    if ok.is_ok() {
        u16::try_from(value).unwrap_or(0)
    } else {
        0
    }
}

/// The address the answer came from, after redirects.
fn final_url(request: *mut c_void) -> Option<String> {
    let mut len = 0u32;
    // SAFETY: the first call only asks the size; the second fills a buffer of it.
    unsafe {
        let _ = WinHttpQueryOption(request, WINHTTP_OPTION_URL, None, &mut len);
        if len == 0 || len > 8192 {
            return None;
        }
        let mut buf = vec![0u16; len as usize / 2 + 1];
        WinHttpQueryOption(
            request,
            WINHTTP_OPTION_URL,
            Some(buf.as_mut_ptr().cast()),
            &mut len,
        )
        .ok()?;
        let text = String::from_utf16(&buf[..(len as usize / 2).min(buf.len())]).ok()?;
        Some(text.trim_end_matches('\0').to_owned())
    }
}

fn set_u32(handle: *mut c_void, option: u32, value: u32) {
    // SAFETY: a 4-byte option on our own handle.
    unsafe {
        let _ = WinHttpSetOption(
            Some(handle.cast_const()),
            option,
            Some(&value.to_ne_bytes()),
        );
    }
}

/// Redirects never: a POST goes only where it was sent.
const REDIRECT_NEVER: u32 = 0;
/// The most of an answer read after a POST.
const MAX_ANSWER: usize = 4096;

impl WinHttp {
    /// POSTs a JSON body over HTTPS to `host` (port 443); the status and up to 4 KB of
    /// the answer, or `None` when nothing came back.
    pub fn post_json(&self, host: &str, path: &str, body: &str) -> Option<(u16, String)> {
        self.post_json_with(host, path, body, None)
    }

    /// The same with one more header line (`Name: value`), of our own words only.
    pub fn post_json_with(
        &self,
        host: &str,
        path: &str,
        body: &str,
        extra: Option<&str>,
    ) -> Option<(u16, String)> {
        let host = HSTRING::from(host);
        let path = HSTRING::from(path);
        let mut lines = String::from("Content-Type: application/json");
        if let Some(extra) = extra.filter(|e| !e.contains(['\r', '\n'])) {
            lines.push_str("\r\n");
            lines.push_str(extra);
        }
        let headers: Vec<u16> = lines.encode_utf16().collect();
        // SAFETY: handles are owned by Handle and closed in order; buffers outlive calls.
        unsafe {
            let connect = Handle(WinHttpConnect(self.session.0, &host, 443, 0));
            if connect.0.is_null() {
                return None;
            }
            let request = Handle(WinHttpOpenRequest(
                connect.0,
                w!("POST"),
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ));
            if request.0.is_null() {
                return None;
            }
            set_u32(request.0, WINHTTP_OPTION_REDIRECT_POLICY, REDIRECT_NEVER);
            WinHttpAddRequestHeaders(request.0, &headers, WINHTTP_ADDREQ_FLAG_ADD).ok()?;
            let len = u32::try_from(body.len()).ok()?;
            WinHttpSendRequest(request.0, None, Some(body.as_ptr().cast()), len, len, 0).ok()?;
            WinHttpReceiveResponse(request.0, null_mut()).ok()?;
            let status = status(request.0);
            let mut answer = Body {
                request,
                _connect: connect,
            };
            let mut bytes = Vec::new();
            let _ = (&mut answer)
                .take(MAX_ANSWER as u64)
                .read_to_end(&mut bytes);
            Some((status, String::from_utf8_lossy(&bytes).into_owned()))
        }
    }
}

impl Http for WinHttp {
    type Body = Body;

    fn get(&mut self, url: &str, resume: Option<(u64, &str)>) -> Result<(Head, Body), NetError> {
        let url = Url::parse(url).ok_or(NetError::Refused(0))?;
        let host = HSTRING::from(url.host.as_str());
        let path = HSTRING::from(url.path.as_str());
        // SAFETY: handles are owned by Handle and closed in order; buffers outlive calls.
        unsafe {
            let connect = Handle(WinHttpConnect(self.session.0, &host, url.port, 0));
            if connect.0.is_null() {
                return Err(offline(windows::core::Error::from_thread()));
            }
            let request = Handle(WinHttpOpenRequest(
                connect.0,
                w!("GET"),
                &path,
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            ));
            if request.0.is_null() {
                return Err(offline(windows::core::Error::from_thread()));
            }
            set_u32(
                request.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                REDIRECT_HTTPS_ONLY,
            );
            set_u32(
                request.0,
                WINHTTP_OPTION_MAX_HTTP_AUTOMATIC_REDIRECTS,
                MAX_REDIRECTS,
            );
            if let Some((from, tag)) = resume {
                // The tag was checked for line breaks when it was saved.
                let headers: Vec<u16> = format!("Range: bytes={from}-\r\nIf-Range: {tag}")
                    .encode_utf16()
                    .collect();
                WinHttpAddRequestHeaders(request.0, &headers, WINHTTP_ADDREQ_FLAG_ADD)
                    .map_err(offline)?;
            }
            WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(offline)?;
            WinHttpReceiveResponse(request.0, null_mut()).map_err(offline)?;
            let status = status(request.0);
            // The redirects must have ended on an address we would ask ourselves.
            let final_url = final_url(request.0)
                .filter(|u| Url::parse(u).is_some())
                .ok_or(NetError::Refused(status))?;
            let head = Head {
                status,
                final_url,
                etag: header(request.0, WINHTTP_QUERY_ETAG),
                length: number(request.0, WINHTTP_QUERY_CONTENT_LENGTH),
                range: header(request.0, WINHTTP_QUERY_CONTENT_RANGE)
                    .and_then(|r| parse_content_range(&r)),
            };
            Ok((
                head,
                Body {
                    request,
                    _connect: connect,
                },
            ))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::webview;

    /// Microsoft's real link, a megabyte of it, then the next one as a resume: the
    /// redirect, the tag and the range work as the download needs (about 2 MB).
    #[test]
    fn microsoft_answers_and_resumes() {
        const MB: usize = 1024 * 1024;
        let mut http = WinHttp::new().expect("WinHTTP");
        let (head, mut body) = http.get(webview::X64, None).expect("Microsoft answers");
        assert_eq!(head.status, 200);
        assert!(head.final_url.starts_with("https://"), "{}", head.final_url);
        let total = head.length.expect("a length");
        assert!(
            total > 50 * MB as u64 && total < webview::MAX_BYTES,
            "{total}"
        );
        let etag = head.etag.clone().expect("an ETag");
        let mut first = vec![0u8; MB];
        body.read_exact(&mut first).expect("a megabyte");
        // A Windows program starts with «MZ».
        assert_eq!(&first[..2], b"MZ");
        drop(body);
        let (head, mut body) = http
            .get(&head.final_url, Some((MB as u64, &etag)))
            .expect("the resume answers");
        assert_eq!(head.status, 206);
        assert_eq!(head.range, Some((MB as u64, Some(total))));
        let mut next = vec![0u8; 4096];
        body.read_exact(&mut next).expect("the rest begins");
        // Refused: plain HTTP is never asked.
        assert!(matches!(
            http.get("http://go.microsoft.com/", None),
            Err(NetError::Refused(0))
        ));
    }
}
