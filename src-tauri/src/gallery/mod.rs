//! Screenshot gallery across installations.
//!
//! Minecraft saves screenshots as PNG files in `screenshots/` of each game
//! folder. The gallery lists them by installation, serves them to the webview
//! through the `gallery:` protocol (full size, or a cached thumbnail), and can
//! delete one, show it in the file manager or copy it to the clipboard. The
//! webview names a screenshot only by installation ID and file name; Rust
//! resolves and checks the path.

use std::fs;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::{ErrorCode, LauncherError, LauncherResult};
use crate::state::AppState;
use crate::storage::paths::{DataRoot, InstanceId};

pub mod game;

/// The protocol the webview loads screenshots from.
pub const PROTOCOL: &str = "gallery";
/// Thumbnail width in pixels: sharp at about 240 CSS pixels on a 2× display.
const THUMB_WIDTH: u32 = 480;
/// Most memory a screenshot may take decoded (an 8K RGBA image is 132 MiB).
const MAX_DECODED_BYTES: usize = 256 * 1024 * 1024;

/// One screenshot file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Screenshot {
    pub file: String,
    pub taken_at: DateTime<Utc>,
    pub bytes: u64,
    /// From the PNG header; `None` if it cannot be read.
    pub width: Option<u32>,
    pub height: Option<u32>,
}

/// The screenshots of one installation, newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceScreenshots {
    pub instance_id: InstanceId,
    pub screenshots: Vec<Screenshot>,
}

/// Every installation's screenshots, the installation with the newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Gallery {
    pub installations: Vec<InstanceScreenshots>,
    pub total_bytes: u64,
}

/// A file name Minecraft could have written: a plain `.png` name, nothing that
/// leaves the folder.
pub fn valid_file_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 255
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':'])
        && !name.chars().any(char::is_control)
        && name.to_ascii_lowercase().ends_with(".png")
}

fn invalid() -> LauncherError {
    LauncherError::invalid_input("This screenshot name is invalid.")
}

fn missing() -> LauncherError {
    LauncherError::new(ErrorCode::InvalidInput, "This screenshot no longer exists.")
}

/// The installation's screenshots folder, unless the game put a link (or a file) in its
/// place: the launcher never lists, reads or deletes through one.
fn screenshots_dir(root: &DataRoot, id: InstanceId) -> Option<PathBuf> {
    let game = root.game_dir(id);
    crate::sandbox::plain_way(&game, Path::new("screenshots/shot.png"))
        .then(|| game.join("screenshots"))
}

/// A screenshot that exists as a regular file, opened: what the launcher reads of it
/// comes from `file`, never from its path again.
pub struct Shot {
    /// For the system's viewer and file manager.
    pub path: PathBuf,
    pub file: fs::File,
    /// The screenshots folder as opened, for deleting the file in it.
    #[cfg(unix)]
    folder: std::os::fd::OwnedFd,
}

/// The screenshot opened without following a link at `screenshots` or at the file
/// the game may swap either at any time, so the check and the read share one
/// descriptor.
pub fn resolve(root: &DataRoot, id: InstanceId, file: &str) -> LauncherResult<Shot> {
    if !valid_file_name(file) {
        return Err(invalid());
    }
    let path = screenshots_dir(root, id).ok_or_else(missing)?.join(file);
    #[cfg(unix)]
    {
        use rustix::fs::{FileType, Mode, OFlags};
        let dir = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let game =
            rustix::fs::open(root.game_dir(id), dir, Mode::empty()).map_err(|_| missing())?;
        let folder =
            rustix::fs::openat(&game, "screenshots", dir, Mode::empty()).map_err(|_| missing())?;
        let leaf = rustix::fs::openat(
            &folder,
            file,
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC,
            Mode::empty(),
        )
        .map_err(|_| missing())?;
        match rustix::fs::fstat(&leaf) {
            Ok(stat) if FileType::from_raw_mode(stat.st_mode) == FileType::RegularFile => {
                Ok(Shot {
                    path,
                    file: fs::File::from(leaf),
                    folder,
                })
            }
            _ => Err(missing()),
        }
    }
    #[cfg(not(unix))]
    {
        let mut options = fs::OpenOptions::new();
        options.read(true);
        // The file itself, never what a link or junction there leads to.
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, OPEN_REPARSE_POINT);
        let opened = options.open(&path).map_err(|_| missing())?;
        // What was opened is the file in the game's own screenshots folder, wherever a
        // junction swapped in on the way since the check would have led.
        #[cfg(windows)]
        let in_place = std::fs::canonicalize(root.game_dir(id))
            .ok()
            .zip(game_sandbox::windows::final_path(&opened))
            .is_some_and(|(game, now)| {
                now.as_os_str()
                    .eq_ignore_ascii_case(game.join("screenshots").join(file).as_os_str())
            });
        #[cfg(not(windows))]
        let in_place = true;
        let plain = in_place
            && opened.metadata().is_ok_and(|m| m.is_file())
            && screenshots_dir(root, id).is_some();
        plain
            .then_some(Shot { path, file: opened })
            .ok_or_else(missing)
    }
}

/// `FILE_FLAG_OPEN_REPARSE_POINT`.
#[cfg(windows)]
const OPEN_REPARSE_POINT: u32 = 0x0020_0000;

/// Width and height from a PNG header, without decoding the image.
fn png_size(mut file: &fs::File) -> Option<(u32, u32)> {
    let mut header = [0u8; 24];
    file.read_exact(&mut header).ok()?;
    if &header[..8] != b"\x89PNG\r\n\x1a\n" || &header[12..16] != b"IHDR" {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    Some((width, height))
}

/// The screenshots of one game folder, newest first.
pub fn screenshots(root: &DataRoot, id: InstanceId) -> Vec<Screenshot> {
    let Some(Ok(entries)) = screenshots_dir(root, id).map(fs::read_dir) else {
        return Vec::new();
    };
    let mut found: Vec<Screenshot> = entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let file = entry.file_name().to_str()?.to_owned();
            let meta = entry.metadata().ok()?;
            // `DirEntry::metadata` does not follow links, so links are skipped.
            if !valid_file_name(&file) || !meta.is_file() {
                return None;
            }
            let size = resolve(root, id, &file)
                .ok()
                .and_then(|shot| png_size(&shot.file));
            Some(Screenshot {
                file,
                taken_at: meta.modified().ok()?.into(),
                bytes: meta.len(),
                width: size.map(|s| s.0),
                height: size.map(|s| s.1),
            })
        })
        .collect();
    found.sort_by(|a, b| b.taken_at.cmp(&a.taken_at).then(b.file.cmp(&a.file)));
    found
}

fn known(state: &AppState, id: InstanceId) -> LauncherResult<()> {
    state.require_instance(id).map(|_| ())
}

/// Every installation's screenshots. Thumbnails of screenshots that are gone
/// are removed from the cache.
pub fn list(state: &AppState) -> LauncherResult<Gallery> {
    let root = state.require_data_root()?;
    let mut installations: Vec<InstanceScreenshots> = state
        .instance_ids()
        .into_iter()
        .map(|id| InstanceScreenshots {
            instance_id: id,
            screenshots: screenshots(&root, id),
        })
        .filter(|i| !i.screenshots.is_empty())
        .collect();
    installations.sort_by(|a, b| {
        let newest = |i: &InstanceScreenshots| i.screenshots.first().map(|s| s.taken_at);
        newest(b).cmp(&newest(a))
    });
    let mut keep = std::collections::HashSet::new();
    for group in &installations {
        for shot in &group.screenshots {
            let Ok(found) = resolve(&root, group.instance_id, &shot.file) else {
                continue;
            };
            if let Ok(meta) = found.file.metadata() {
                keep.insert(thumbnail_name(group.instance_id, &shot.file, &meta));
            }
        }
    }
    prune_thumbnails(&root, &keep);
    let total_bytes = installations
        .iter()
        .flat_map(|i| &i.screenshots)
        .map(|s| s.bytes)
        .sum();
    Ok(Gallery {
        installations,
        total_bytes,
    })
}

/// Deletes a screenshot and its thumbnail.
pub fn delete(state: &AppState, id: InstanceId, file: &str) -> LauncherResult<()> {
    known(state, id)?;
    let root = state.require_data_root()?;
    let shot = resolve(&root, id, file)?;
    let meta = shot.file.metadata().map_err(|_| missing())?;
    let thumb = root.thumbnails_dir().join(thumbnail_name(id, file, &meta));
    // In the folder as opened: never one the game put in its place since.
    #[cfg(unix)]
    rustix::fs::unlinkat(&shot.folder, file, rustix::fs::AtFlags::empty())
        .map_err(|e| LauncherError::from_io(&e.into(), "Deleting a screenshot"))?;
    #[cfg(not(unix))]
    {
        drop(shot.file);
        fs::remove_file(&shot.path)
            .map_err(|e| LauncherError::from_io(&e, "Deleting a screenshot"))?;
    }
    let _ = fs::remove_file(thumb);
    state.console().info(format!("Screenshot {file} deleted"));
    Ok(())
}

/// A screenshot of a known installation, opened.
pub fn shot(state: &AppState, id: InstanceId, file: &str) -> LauncherResult<Shot> {
    known(state, id)?;
    resolve(&state.require_data_root()?, id, file)
}

/// Thumbnails are named by the screenshot and its size and time, so a changed
/// file gets a new one.
fn thumbnail_name(id: InstanceId, file: &str, meta: &fs::Metadata) -> String {
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let key = format!("{id}\n{file}\n{}\n{modified}", meta.len());
    format!("{}.png", hex::encode(Sha256::digest(key.as_bytes())))
}

fn prune_thumbnails(root: &DataRoot, keep: &std::collections::HashSet<String>) {
    let Ok(entries) = fs::read_dir(root.thumbnails_dir()) else {
        return;
    };
    for entry in entries.filter_map(Result::ok) {
        let name = entry.file_name();
        if !name.to_str().is_some_and(|n| keep.contains(n)) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// What the `gallery:` protocol serves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Full,
    Thumbnail,
}

/// Parses a protocol path: `/full/<instance ID>/<file>` or
/// `/thumb/<instance ID>/<file>`, the file name percent-encoded.
pub fn parse_request(path: &str) -> Option<(Size, InstanceId, String)> {
    let mut parts = path.trim_start_matches('/').split('/');
    let size = match parts.next()? {
        "full" => Size::Full,
        "thumb" => Size::Thumbnail,
        _ => return None,
    };
    let id: InstanceId = parts.next()?.parse().ok()?;
    let file = percent_encoding::percent_decode_str(parts.next()?)
        .decode_utf8()
        .ok()?
        .into_owned();
    if parts.next().is_some() || !valid_file_name(&file) {
        return None;
    }
    Some((size, id, file))
}

/// The PNG bytes for a protocol request, from a known installation only.
pub fn serve(state: &AppState, size: Size, id: InstanceId, file: &str) -> LauncherResult<Vec<u8>> {
    let shot = shot(state, id, file)?;
    match size {
        Size::Full => {
            let mut bytes = Vec::new();
            (&shot.file)
                .read_to_end(&mut bytes)
                .map_err(|e| LauncherError::from_io(&e, "Reading a screenshot"))?;
            Ok(bytes)
        }
        Size::Thumbnail => thumbnail(&state.require_data_root()?, id, file, shot.file),
    }
}

/// A cached thumbnail, made on first use.
fn thumbnail(
    root: &DataRoot,
    id: InstanceId,
    file: &str,
    opened: fs::File,
) -> LauncherResult<Vec<u8>> {
    let meta = opened.metadata().map_err(|_| missing())?;
    let dir = root.thumbnails_dir();
    let cached = dir.join(thumbnail_name(id, file, &meta));
    if let Ok(bytes) = fs::read(&cached) {
        return Ok(bytes);
    }
    let bytes = make_thumbnail(opened, THUMB_WIDTH)?;
    // The cache is only a speed-up: failing to write it is not an error.
    if fs::create_dir_all(&dir).is_ok() {
        let partial = cached.with_extension("part");
        if fs::write(&partial, &bytes).is_ok() && fs::rename(&partial, &cached).is_err() {
            let _ = fs::remove_file(&partial);
        }
    }
    Ok(bytes)
}

fn unreadable() -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "This screenshot isn’t a PNG image the launcher can read.",
    )
}

/// Decodes a PNG and scales it down to `width` (never up) as an RGB PNG.
pub fn make_thumbnail(file: fs::File, width: u32) -> LauncherResult<Vec<u8>> {
    let rebuilt = rebuild_png(BufReader::new(file), MAX_DECODED_BYTES, |w, h| {
        let target_width = w.min(width).max(1);
        let target_height =
            ((u64::from(h) * u64::from(target_width)) / u64::from(w.max(1))).max(1) as u32;
        Some((target_width, target_height))
    })?;
    Ok(rebuilt.png)
}

/// A PNG made again from the pixels of another: nothing but the image.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rebuilt {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Decodes a PNG within `limit` bytes of pixels and writes the pixels again
/// as an 8-bit RGB PNG, scaled down to the size `size` picks from the
/// source's sides (`None` refuses the picture before its pixels are read).
/// Only the pixels pass: no text, profile or other chunk of the source.
pub fn rebuild_png<Source: std::io::BufRead + std::io::Seek>(
    source: Source,
    limit: usize,
    size: impl FnOnce(u32, u32) -> Option<(u32, u32)>,
) -> LauncherResult<Rebuilt> {
    let mut decoder = png::Decoder::new_with_limits(source, png::Limits { bytes: limit });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| unreadable())?;
    let (source_width, source_height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    let (target_width, target_height) = size(source_width, source_height).ok_or_else(unreadable)?;
    if target_width == 0
        || target_height == 0
        || target_width > source_width
        || target_height > source_height
    {
        return Err(unreadable());
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or_else(unreadable)?];
    let info = reader.next_frame(&mut pixels).map_err(|_| unreadable())?;
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err(unreadable()),
    };
    let image = Image {
        pixels: &pixels,
        width: info.width as usize,
        height: info.height as usize,
        stride: info.line_size,
        channels,
    };
    let rgb = image.shrink(target_width as usize, target_height as usize);
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, target_width, target_height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|_| LauncherError::internal("Couldn’t make a thumbnail."))?;
    writer
        .write_image_data(&rgb)
        .and_then(|()| writer.finish())
        .map_err(|_| LauncherError::internal("Couldn’t make a thumbnail."))?;
    Ok(Rebuilt {
        png: out,
        width: target_width,
        height: target_height,
    })
}

fn too_large() -> LauncherError {
    LauncherError::new(
        ErrorCode::InvalidInput,
        "This screenshot is too big to copy.",
    )
}

/// A screenshot decoded to 8-bit RGBA, for the clipboard: width, height, pixels.
pub fn rgba(file: fs::File) -> LauncherResult<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new_with_limits(
        BufReader::new(file),
        png::Limits {
            bytes: MAX_DECODED_BYTES,
        },
    );
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|_| unreadable())?;
    // The decode limit counts a grayscale picture at one byte a pixel; widened to
    // RGBA it takes four, so the size is checked before anything is allocated.
    let header = reader.info();
    if u64::from(header.width) * u64::from(header.height) * 4 > MAX_DECODED_BYTES as u64 {
        return Err(too_large());
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or_else(unreadable)?];
    let info = reader.next_frame(&mut pixels).map_err(|_| unreadable())?;
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return Err(unreadable()),
    };
    let (width, height) = (info.width as usize, info.height as usize);
    if width == 0 || height == 0 {
        return Err(unreadable());
    }
    let mut out = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        let row = &pixels[y * info.line_size..];
        for x in 0..width {
            let p = &row[x * channels..(x + 1) * channels];
            out.extend_from_slice(&match channels {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                3 => [p[0], p[1], p[2], 255],
                _ => [p[0], p[1], p[2], p[3]],
            });
        }
    }
    Ok((width, height, out))
}

/// Puts a screenshot of a known installation on the system clipboard.
pub fn copy(state: &AppState, id: InstanceId, file: &str) -> LauncherResult<()> {
    copy_from(state, id, file, crate::stats::ShotFrom::Gallery)
}

/// [`copy`], counted as asked from `from`: the gallery or the game's chat line.
pub fn copy_from(
    state: &AppState,
    id: InstanceId,
    file: &str,
    from: crate::stats::ShotFrom,
) -> LauncherResult<()> {
    let (width, height, pixels) = rgba(shot(state, id, file)?.file)?;
    crate::clipboard::put_image(width, height, pixels)?;
    crate::stats::screenshot(state, crate::stats::ShotStep::Copied, from);
    Ok(())
}

/// Decoded 8-bit pixels.
struct Image<'a> {
    pixels: &'a [u8],
    width: usize,
    height: usize,
    stride: usize,
    channels: usize,
}

impl Image<'_> {
    /// Averages each block of source pixels into one RGB pixel.
    fn shrink(&self, width: usize, height: usize) -> Vec<u8> {
        let mut out = Vec::with_capacity(width * height * 3);
        for ty in 0..height {
            let y0 = ty * self.height / height;
            let y1 = ((ty + 1) * self.height / height).max(y0 + 1);
            for tx in 0..width {
                let x0 = tx * self.width / width;
                let x1 = ((tx + 1) * self.width / width).max(x0 + 1);
                let mut sum = [0u64; 3];
                let mut count = 0u64;
                for y in y0..y1 {
                    let row = &self.pixels[y * self.stride..];
                    for x in x0..x1 {
                        let p = &row[x * self.channels..];
                        let rgb = if self.channels < 3 {
                            [p[0]; 3]
                        } else {
                            [p[0], p[1], p[2]]
                        };
                        for (total, value) in sum.iter_mut().zip(rgb) {
                            *total += u64::from(value);
                        }
                        count += 1;
                    }
                }
                out.extend(sum.map(|total| (total / count) as u8));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests;
