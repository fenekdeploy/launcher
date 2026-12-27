//! The update package's way here: into a file beside the staged packages, so a lost
//! connection goes on where it stopped, in this run or the next. The bytes are only a
//! start of the package: its signature is checked over the whole file as before, and a
//! piece that did not lead to the signed file is removed.

use std::io::Write as _;
use std::path::{Path, PathBuf};

use reqwest::StatusCode;
use reqwest::header::{ACCEPT, ACCEPT_ENCODING, CONTENT_RANGE, RANGE};

use super::staged::plain_version;

const DIR: &str = "updates";
const PREFIX: &str = "coming-";
/// Far more than any package of ours.
const MOST: u64 = 1024 * 1024 * 1024;

/// The file `version` comes into; every other version's piece goes.
pub fn place(root: &Path, version: &str) -> std::io::Result<PathBuf> {
    if !plain_version(version) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "not a version",
        ));
    }
    let name = format!("{PREFIX}{version}.part");
    forget_but(root, Some(&name));
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir)?;
    Ok(dir.join(name))
}

/// Removes the pieces of every version.
pub fn forget(root: &Path) {
    forget_but(root, None);
}

fn forget_but(root: &Path, keep: Option<&str>) {
    let Ok(entries) = std::fs::read_dir(root.join(DIR)) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with(PREFIX) && keep != Some(&*name) {
            let _ = std::fs::remove_file(entry.path());
        }
    }
}

/// The bytes of `path` a download may go on from: none of anything but a plain file.
pub fn held(path: &Path) -> u64 {
    std::fs::symlink_metadata(path)
        .ok()
        .filter(std::fs::Metadata::is_file)
        .map_or(0, |m| m.len())
}

/// Where a `Content-Range: bytes 5-9/10` starts, and the whole size.
fn range_of(value: &str) -> Option<(u64, u64)> {
    let (range, total) = value.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0;
    Some((start.parse().ok()?, total.parse().ok()?))
}

/// Why a try at the package brought less than all of it.
#[derive(Debug)]
pub enum Broken {
    /// The way here; another try may go on.
    Way(String),
    Disk(std::io::Error),
}

impl From<std::io::Error> for Broken {
    fn from(error: std::io::Error) -> Self {
        Self::Disk(error)
    }
}

/// Brings the rest of `url` into `path`. `on_chunk` hears the bytes just come, all
/// there are now and the whole size.
pub async fn fetch(
    client: &reqwest::Client,
    url: url::Url,
    path: &Path,
    mut on_chunk: impl FnMut(usize, u64, Option<u64>),
) -> Result<(), Broken> {
    let way = |said: &str| Broken::Way(said.to_owned());
    let mut have = held(path);
    let mut response = ask(client, &url, have).await?;
    // The piece is no start of this file (it is as long, or longer): from the start.
    if have > 0 && response.status() == StatusCode::RANGE_NOT_SATISFIABLE {
        have = 0;
        response = ask(client, &url, 0).await?;
    }
    let status = response.status();
    if !status.is_success() {
        return Err(Broken::Way(format!(
            "the server answered {}",
            status.as_u16()
        )));
    }
    let total = if status == StatusCode::PARTIAL_CONTENT {
        let range = response
            .headers()
            .get(CONTENT_RANGE)
            .and_then(|v| v.to_str().ok())
            .and_then(range_of);
        match range {
            Some((start, total)) if start == have => Some(total),
            _ => return Err(way("the server sent another part of the file")),
        }
    } else {
        // A server that sends the whole file whatever was asked.
        have = 0;
        response.content_length()
    };
    if total.is_some_and(|t| t > MOST) {
        return Err(way("the package is too big"));
    }
    if held(path) == 0 {
        // Never through a link someone put there.
        let _ = std::fs::remove_file(path);
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    file.set_len(have)?;
    std::io::Seek::seek(&mut file, std::io::SeekFrom::Start(have))?;
    while let Some(chunk) = response.chunk().await.map_err(|e| said(&e))? {
        have += chunk.len() as u64;
        if have > total.unwrap_or(MOST) {
            return Err(way("the package is longer than promised"));
        }
        file.write_all(&chunk)?;
        on_chunk(chunk.len(), have, total);
    }
    match total {
        Some(total) if have < total => Err(way("the package came short")),
        _ => Ok(()),
    }
}

async fn ask(
    client: &reqwest::Client,
    url: &url::Url,
    from: u64,
) -> Result<reqwest::Response, Broken> {
    let mut request = client
        .get(url.clone())
        .header(ACCEPT, "application/octet-stream")
        // The bytes of the file itself: a range of a packed answer is no piece of it.
        .header(ACCEPT_ENCODING, "identity");
    if from > 0 {
        request = request.header(RANGE, format!("bytes={from}-"));
    }
    request.send().await.map_err(|e| said(&e))
}

/// An error in the log, without the address.
fn said(error: &reqwest::Error) -> Broken {
    let kind = if error.is_timeout() {
        "no answer in time"
    } else if error.is_connect() {
        "could not connect"
    } else {
        "the connection was lost"
    };
    Broken::Way(kind.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    /// Answers each connection with the next of `answers`, then hangs up; the ranges asked
    /// come back.
    async fn server(answers: Vec<Vec<u8>>) -> (url::Url, tokio::task::JoinHandle<Vec<String>>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/p", listener.local_addr().unwrap());
        let asked = tokio::spawn(async move {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().await.unwrap();
                let mut head = Vec::new();
                while !head.ends_with(b"\r\n\r\n") {
                    head.push(stream.read_u8().await.unwrap());
                }
                let head = String::from_utf8(head).unwrap().to_lowercase();
                asked.push(
                    head.lines()
                        .find_map(|l| l.strip_prefix("range: "))
                        .unwrap_or("")
                        .to_owned(),
                );
                stream.write_all(&answer).await.unwrap();
                let _ = stream.shutdown().await;
            }
            asked
        });
        (url.parse().unwrap(), asked)
    }

    fn whole(length: usize, body: &str) -> Vec<u8> {
        format!("HTTP/1.1 200 OK\r\ncontent-length: {length}\r\n\r\n{body}").into_bytes()
    }

    fn part(from: usize, total: usize, body: &str) -> Vec<u8> {
        format!(
            "HTTP/1.1 206 Partial Content\r\ncontent-length: {}\r\ncontent-range: bytes {from}-{}/{total}\r\n\r\n{body}",
            total - from,
            total - 1
        )
        .into_bytes()
    }

    #[tokio::test]
    async fn a_lost_connection_goes_on_where_it_stopped() {
        let dir = tempfile::tempdir().unwrap();
        let path = place(dir.path(), "1.2.3").unwrap();
        let (url, asked) = server(vec![whole(10, "01234"), part(5, 10, "56789")]).await;
        let client = reqwest::Client::new();
        assert!(
            fetch(&client, url.clone(), &path, |_, _, _| {})
                .await
                .is_err()
        );
        assert_eq!(held(&path), 5);
        let mut seen = Vec::new();
        fetch(&client, url, &path, |_, have, total| {
            seen.push((have, total))
        })
        .await
        .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"0123456789");
        assert_eq!(seen.last(), Some(&(10, Some(10))));
        assert_eq!(asked.await.unwrap(), ["", "bytes=5-"]);
    }

    #[tokio::test]
    async fn a_piece_that_does_not_fit_starts_over() {
        let dir = tempfile::tempdir().unwrap();
        let path = place(dir.path(), "1.2.3").unwrap();
        std::fs::write(&path, b"junk junk junk").unwrap();
        let refused = b"HTTP/1.1 416 Range Not Satisfiable\r\ncontent-length: 0\r\n\r\n".to_vec();
        let (url, asked) = server(vec![refused, whole(4, "good")]).await;
        let client = reqwest::Client::new();
        fetch(&client, url, &path, |_, _, _| {}).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"good");
        assert_eq!(asked.await.unwrap(), ["bytes=14-", ""]);
        // A server that knows no ranges sends the whole file.
        let (url, _) = server(vec![whole(3, "new")]).await;
        fetch(&client, url, &path, |_, _, _| {}).await.unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
        // Another part than the one asked for is not put in.
        let (url, _) = server(vec![part(1, 9, "xxxxxxxx")]).await;
        assert!(fetch(&client, url, &path, |_, _, _| {}).await.is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn only_the_version_that_comes_keeps_its_piece() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(place(dir.path(), "1.0.0").unwrap(), b"old").unwrap();
        let new = place(dir.path(), "1.0.1").unwrap();
        std::fs::write(&new, b"new").unwrap();
        assert_eq!(place(dir.path(), "1.0.1").unwrap(), new);
        assert_eq!(held(&new), 3);
        assert_eq!(std::fs::read_dir(dir.path().join(DIR)).unwrap().count(), 1);
        assert!(place(dir.path(), "../1").is_err());
        forget(dir.path());
        assert_eq!(held(&new), 0);
    }

    #[test]
    fn a_range_is_read_and_junk_is_not() {
        assert_eq!(range_of("bytes 5-9/10"), Some((5, 10)));
        for junk in ["", "bytes */10", "bytes 5-9/*", "5-9/10", "bytes -1-2/3"] {
            assert_eq!(range_of(junk), None, "{junk}");
        }
    }
}
