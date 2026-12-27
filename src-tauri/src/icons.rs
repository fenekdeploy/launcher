//! Installations' pictures: one of the launcher's pixel pictures on a
//! ground colour, or the player's own square picture kept as `icon.png` beside
//! `instance.json`. Only plain RGBA pixels of a small PNG are kept or shown, so
//! nothing else a file carries reaches the page.

use std::fs;
use std::io::Read as _;
use std::path::Path;

use base64::Engine as _;
use sha2::{Digest, Sha256};

use crate::error::{LauncherError, LauncherResult};
use crate::storage::paths::{DataRoot, InstanceId};

/// The installation's own picture, beside `instance.json`.
pub const PICTURE_FILE: &str = "icon.png";
/// The largest picture kept or read; a 256×256 RGBA PNG fits with room.
const PICTURE_BYTES: u64 = 300 * 1024;
/// The sides a kept picture may have: a world's 64×64 icon, the page's 128×128.
const SIDE_MIN: u32 = 16;
const SIDE_MAX: u32 = 256;
/// The longest key of a pixel picture (`grass_block`, `crimson_nylium`).
const KEY_CHARS: usize = 40;
/// The longest catalog icon address passed on to the page.
const PACK_ICON_CHARS: usize = 2048;

/// Room for one decoded frame of `reader`'s image, or none when it would take
/// more than `max` bytes. The sides in a PNG's header are the file's own word
/// (a file of a few hundred bytes may claim millions of pixels), and a failed
/// allocation ends the whole launcher, so nothing is allocated from them past
/// the bound.
pub fn frame_buffer<R: std::io::BufRead + std::io::Seek>(
    reader: &png::Reader<R>,
    max: usize,
) -> Option<Vec<u8>> {
    let size = reader.output_buffer_size()?;
    (size <= max).then(|| vec![0; size])
}

/// A PNG decoded and written again as plain 8-bit RGBA, with its size. None
/// when it is not a PNG, is indexed, or a side is 0 or longer than `max_side`.
pub fn clean_png(bytes: &[u8], max_side: u32) -> Option<(Vec<u8>, u32, u32)> {
    let limit = (max_side * max_side * 4) as usize;
    let mut decoder =
        png::Decoder::new_with_limits(std::io::Cursor::new(bytes), png::Limits { bytes: limit });
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = frame_buffer(&reader, limit)?;
    let info = reader.next_frame(&mut pixels).ok()?;
    let (width, height) = (info.width, info.height);
    if width == 0 || height == 0 || width > max_side || height > max_side {
        return None;
    }
    let channels = match info.color_type {
        png::ColorType::Grayscale => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        png::ColorType::Indexed => return None,
    };
    let mut rgba = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height as usize {
        let row = pixels.get(y * info.line_size..)?;
        for x in 0..width as usize {
            let p = row.get(x * channels..x * channels + channels)?;
            rgba.extend_from_slice(&match channels {
                1 => [p[0], p[0], p[0], 255],
                2 => [p[0], p[0], p[0], p[1]],
                3 => [p[0], p[1], p[2], 255],
                _ => [p[0], p[1], p[2], p[3]],
            });
        }
    }
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(&rgba).ok()?;
    writer.finish().ok()?;
    Some((out, width, height))
}

/// A PNG as a `data:` URL for the page.
pub fn data_url(png: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(png)
    )
}

/// Reads at most `PICTURE_BYTES` of a regular file, never through a link.
pub fn read_small(path: &Path, limit: u64) -> Option<Vec<u8>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > limit {
        return None;
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .ok()?
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() as u64 <= limit).then_some(bytes)
}

/// A pixel picture's key as the page sends it: lower-case letters, digits and
/// `_`, starting with a letter.
pub fn validate_key(raw: &str) -> LauncherResult<String> {
    let ok = !raw.is_empty()
        && raw.len() <= KEY_CHARS
        && raw.starts_with(|c: char| c.is_ascii_lowercase())
        && raw
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    if ok {
        Ok(raw.to_owned())
    } else {
        Err(LauncherError::invalid_input(
            "The launcher doesn’t have this icon.",
        ))
    }
}

/// A ground colour as `#rrggbb`, written in lower case.
pub fn validate_ground(raw: &str) -> LauncherResult<String> {
    let hex = raw.strip_prefix('#').unwrap_or("");
    if hex.len() == 6 && hex.chars().all(|c| c.is_ascii_hexdigit()) {
        Ok(format!("#{}", hex.to_ascii_lowercase()))
    } else {
        Err(LauncherError::invalid_input(
            "Write the background colour as #rrggbb.",
        ))
    }
}

/// The page's square picture as base64: checked and written again as plain
/// RGBA, with its hash. Refused unless it is a square PNG of 16 to 256 pixels.
pub fn clean_picture(base64: &str) -> LauncherResult<(Vec<u8>, String)> {
    let refuse = || LauncherError::invalid_input("The launcher can’t show this picture.");
    // Base64 is 4/3 of the bytes; anything longer cannot be a picture kept.
    if base64.len() as u64 > PICTURE_BYTES / 3 * 4 + 4 {
        return Err(refuse());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64.trim())
        .map_err(|_| refuse())?;
    let (png, width, height) = clean_png(&bytes, SIDE_MAX).ok_or_else(refuse)?;
    if width != height || width < SIDE_MIN || png.len() as u64 > PICTURE_BYTES {
        return Err(refuse());
    }
    let hash = hex::encode(Sha256::digest(&png));
    Ok((png, hash))
}

/// Keeps the installation's own picture.
pub fn save_picture(root: &DataRoot, id: InstanceId, png: &[u8]) -> LauncherResult<()> {
    let path = root.instance_dir(id).join(PICTURE_FILE);
    crate::storage::atomic::write(&path, png)
        .map_err(|_| LauncherError::internal("Couldn’t save the installation’s picture."))
}

/// Removes the installation's own picture, if it has one.
pub fn remove_picture(root: &DataRoot, id: InstanceId) {
    let _ = fs::remove_file(root.instance_dir(id).join(PICTURE_FILE));
}

/// The installation's own picture as a `data:` URL, read back through the
/// same check as when it was kept.
pub fn picture(root: &DataRoot, id: InstanceId) -> Option<String> {
    let bytes = read_small(&root.instance_dir(id).join(PICTURE_FILE), PICTURE_BYTES)?;
    let (png, width, height) = clean_png(&bytes, SIDE_MAX)?;
    (width == height).then(|| data_url(&png))
}

/// The installation's picture for a phone's game screen while the game starts
/// (`gameCover.ts`): the interface draws it as the lists show it, pixel pictures and
/// modpack icons too, which the core cannot draw itself.
pub const COVER_FILE: &str = "phone-cover.png";
/// The cover's file at most, and the side its square must have.
const COVER_BYTES: u64 = 64 * 1024;
pub const COVER_SIDE: u32 = 96;

/// Keeps the cover the interface drew, as base64 PNG: a square of [`COVER_SIDE`]
/// within [`COVER_BYTES`], cleaned as an own picture is.
pub fn save_cover(root: &DataRoot, id: InstanceId, base64: &str) -> LauncherResult<()> {
    let refuse = || LauncherError::invalid_input("The launcher can’t show this picture.");
    if base64.len() as u64 > COVER_BYTES / 3 * 4 + 4 {
        return Err(refuse());
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(base64.trim())
        .map_err(|_| refuse())?;
    let (png, width, height) = clean_png(&bytes, COVER_SIDE).ok_or_else(refuse)?;
    if width != COVER_SIDE || height != COVER_SIDE || png.len() as u64 > COVER_BYTES {
        return Err(refuse());
    }
    crate::storage::atomic::write(&root.instance_dir(id).join(COVER_FILE), &png)
        .map_err(|_| LauncherError::internal("Couldn’t save the installation’s picture."))
}

/// The kept cover's file for the game screen, when it is still one: read back through
/// the same check.
pub fn cover(root: &DataRoot, id: InstanceId) -> Option<std::path::PathBuf> {
    let path = root.instance_dir(id).join(COVER_FILE);
    let bytes = read_small(&path, COVER_BYTES)?;
    let (_, width, height) = clean_png(&bytes, COVER_SIDE)?;
    (width == COVER_SIDE && height == COVER_SIDE).then_some(path)
}

/// The modpack the installation was made from, as the catalog knows it:
/// its icon, an `https` address the page shows only when it is the
/// catalog's own, and its project's id, to open it in the catalog.
pub fn pack(root: &DataRoot, id: InstanceId) -> (Option<String>, Option<String>) {
    let Some(pack) = crate::mods::content::load_lock(root, id).pack else {
        return (None, None);
    };
    let icon = pack
        .icon
        .filter(|icon| icon.len() <= PACK_ICON_CHARS && icon.starts_with("https://"));
    let project = uuid::Uuid::parse_str(&pack.project_id)
        .ok()
        .map(|project| project.to_string());
    (icon, project)
}

/// A PNG of a few dozen bytes whose header claims `width` × `height` RGBA
/// pixels, for tests of what is allocated from a header's word.
#[cfg(test)]
pub(crate) fn png_claiming(width: u32, height: u32) -> Vec<u8> {
    fn crc(bytes: &[u8]) -> u32 {
        let mut c = !0u32;
        for b in bytes {
            c ^= u32::from(*b);
            for _ in 0..8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let sum = crc(&out[start..]);
        out.extend_from_slice(&sum.to_be_bytes());
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut header = Vec::new();
    header.extend_from_slice(&width.to_be_bytes());
    header.extend_from_slice(&height.to_be_bytes());
    header.extend_from_slice(&[8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &header);
    chunk(
        &mut out,
        b"IDAT",
        &[0x78, 0x9c, 0x03, 0x00, 0x00, 0x00, 0x00, 0x01],
    );
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_of(width: u32, height: u32, color: png::ColorType) -> Vec<u8> {
        let channels = match color {
            png::ColorType::Rgb => 3,
            _ => 4,
        };
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, width, height);
        encoder.set_color(color);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&vec![7; (width * height * channels) as usize])
            .unwrap();
        writer.finish().unwrap();
        out
    }

    #[test]
    fn a_header_claiming_a_huge_picture_allocates_nothing() {
        for (w, h) in [(1_000_000, 2_000_000_000), (16, 2_000_000_000), (64, 64)] {
            assert!(clean_png(&png_claiming(w, h), 32).is_none(), "{w}x{h}");
        }
        // The bound itself: a frame of the allowed size still gets its room.
        let png = png_of(4, 4, png::ColorType::Rgba);
        let reader = png::Decoder::new(std::io::Cursor::new(&png[..]))
            .read_info()
            .unwrap();
        assert!(frame_buffer(&reader, 64).is_some());
        assert!(frame_buffer(&reader, 63).is_none());
    }

    fn b64(bytes: &[u8]) -> String {
        base64::engine::general_purpose::STANDARD.encode(bytes)
    }

    #[test]
    fn keys_are_plain_names() {
        assert_eq!(validate_key("grass_block").unwrap(), "grass_block");
        for bad in [
            "",
            "Grass",
            "1tnt",
            "tnt-block",
            "../x",
            "a b",
            "<script>",
            &"a".repeat(41),
        ] {
            assert!(validate_key(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn grounds_are_six_hex_digits() {
        assert_eq!(validate_ground("#A1B2C3").unwrap(), "#a1b2c3");
        for bad in [
            "",
            "a1b2c3",
            "#abc",
            "#a1b2c3d4",
            "#ggg000",
            "red",
            "#a1b2c3;background:url(x)",
            "var(--x)",
        ] {
            assert!(validate_ground(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_square_small_pngs_are_kept_as_plain_rgba() {
        let (png, hash) = clean_picture(&b64(&png_of(128, 128, png::ColorType::Rgb))).unwrap();
        assert_eq!(hash, hex::encode(Sha256::digest(&png)));
        let (_, w, h) = clean_png(&png, SIDE_MAX).unwrap();
        assert_eq!((w, h), (128, 128));
        assert!(clean_picture(&b64(&png_of(64, 64, png::ColorType::Rgba))).is_ok());
        for bad in [
            b64(&png_of(128, 64, png::ColorType::Rgba)),
            b64(&png_of(8, 8, png::ColorType::Rgba)),
            b64(&png_of(257, 257, png::ColorType::Rgba)),
            b64(b"<svg onload=alert(1)>"),
            b64(b"GIF89a"),
            "not base64 at all!".to_owned(),
            "A".repeat(PICTURE_BYTES as usize),
            String::new(),
        ] {
            assert!(clean_picture(&bad).is_err());
        }
    }

    #[test]
    fn a_kept_picture_reads_back_and_goes() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        fs::create_dir_all(root.instance_dir(id)).unwrap();
        assert_eq!(picture(&root, id), None);
        let (png, _) = clean_picture(&b64(&png_of(64, 64, png::ColorType::Rgba))).unwrap();
        save_picture(&root, id, &png).unwrap();
        assert_eq!(picture(&root, id), Some(data_url(&png)));
        // A file put there by hand that is no PNG is not shown.
        fs::write(root.instance_dir(id).join(PICTURE_FILE), b"<html>").unwrap();
        assert_eq!(picture(&root, id), None);
        remove_picture(&root, id);
        assert!(!root.instance_dir(id).join(PICTURE_FILE).exists());
        assert_eq!(pack(&root, id), (None, None));
    }

    #[test]
    fn a_cover_is_kept_only_as_a_square_of_its_side() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        fs::create_dir_all(root.instance_dir(id)).unwrap();
        assert_eq!(cover(&root, id), None);
        save_cover(&root, id, &b64(&png_of(96, 96, png::ColorType::Rgba))).unwrap();
        assert_eq!(
            cover(&root, id),
            Some(root.instance_dir(id).join(COVER_FILE))
        );
        for bad in [
            b64(&png_of(128, 128, png::ColorType::Rgba)),
            b64(&png_of(64, 64, png::ColorType::Rgba)),
            b64(&png_of(96, 48, png::ColorType::Rgba)),
            b64(b"<svg onload=alert(1)>"),
            "not base64 at all!".to_owned(),
            "A".repeat(COVER_BYTES as usize * 2),
            String::new(),
        ] {
            assert!(save_cover(&root, id, &bad).is_err());
        }
        // A file put there by hand that is no cover is not handed to the game screen.
        fs::write(root.instance_dir(id).join(COVER_FILE), b"<html>").unwrap();
        assert_eq!(cover(&root, id), None);
        fs::write(
            root.instance_dir(id).join(COVER_FILE),
            png_of(200, 200, png::ColorType::Rgba),
        )
        .unwrap();
        assert_eq!(cover(&root, id), None);
    }

    #[test]
    fn a_modpack_installation_names_its_icon_and_project_only_when_sound() {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let id = InstanceId::generate();
        fs::create_dir_all(root.instance_dir(id)).unwrap();
        let lock_with = |project: &str, icon: &str| {
            let lock = serde_json::json!({
                "schemaVersion": crate::storage::document::SCHEMA_VERSION,
                "items": [],
                "pack": {
                    "projectId": project, "versionId": "v", "title": "Pack",
                    "versionNumber": "1.0", "icon": icon, "installedAt": 0
                }
            });
            fs::write(
                root.instance_dir(id).join("content.lock.json"),
                serde_json::to_vec(&lock).unwrap(),
            )
            .unwrap();
        };
        let project = "00000000-0000-4000-8000-000000000002";
        lock_with(project, "https://files.example/icon.png");
        assert_eq!(
            pack(&root, id),
            (
                Some("https://files.example/icon.png".to_owned()),
                Some(project.to_owned())
            )
        );
        lock_with("../../etc/passwd", "javascript:alert(1)");
        assert_eq!(pack(&root, id), (None, None));
    }
}
