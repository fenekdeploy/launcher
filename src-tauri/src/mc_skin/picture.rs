//! The PNG Minecraft takes for a skin: 64×64, or 64×32 for the layout
//! before 1.8. An HD skin is shrunk to it, an animation gives its first frame,
//! and the PNG is written anew, so nothing but the pixels goes to Mojang.

use std::io::Cursor;

use crate::skins::{DECODER_BYTES, Kind, frames_of, header_size};
use crate::skins_import::encode;

/// Why a picture cannot be a Minecraft skin.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotASkin;

/// A skin of the launcher's (any size it takes, one frame or a strip) as the
/// 64-wide PNG Minecraft takes. Each pixel is the mean of the block it
/// stands for, colours weighed by how opaque they are.
pub fn for_minecraft(png: &[u8]) -> Result<Vec<u8>, NotASkin> {
    let (width, height) = header_size(png).map_err(|_| NotASkin)?;
    let frames = frames_of(Kind::Skin, width, height).map_err(|_| NotASkin)?;
    let frame_height = height / frames;
    let scale = width / 64;
    let mut decoder = png::Decoder::new_with_limits(
        Cursor::new(png),
        png::Limits {
            bytes: DECODER_BYTES,
        },
    );
    decoder.set_transformations(
        png::Transformations::EXPAND | png::Transformations::ALPHA | png::Transformations::STRIP_16,
    );
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let mut reader = decoder.read_info().map_err(|_| NotASkin)?;
    // Only the first frame's rows are read; an interlaced PNG would need all of it.
    if reader.info().interlaced || (reader.info().width, reader.info().height) != (width, height) {
        return Err(NotASkin);
    }
    let channels = match reader.output_color_type() {
        (png::ColorType::Rgba, png::BitDepth::Eight) => 4,
        (png::ColorType::GrayscaleAlpha, png::BitDepth::Eight) => 2,
        _ => return Err(NotASkin),
    };
    let (out_w, out_h) = (64u32, frame_height / scale);
    // Sums per output pixel: red, green and blue weighed by alpha, then alpha.
    let mut sums = vec![[0u64; 4]; (out_w * out_h) as usize];
    for y in 0..frame_height {
        let row = reader.next_row().map_err(|_| NotASkin)?.ok_or(NotASkin)?;
        let row = row.data();
        if row.len() < width as usize * channels {
            return Err(NotASkin);
        }
        let out_row = (y / scale) * out_w;
        for x in 0..width {
            let at = x as usize * channels;
            let [r, g, b, a] = if channels == 4 {
                [row[at], row[at + 1], row[at + 2], row[at + 3]]
            } else {
                [row[at], row[at], row[at], row[at + 1]]
            };
            let sum = &mut sums[(out_row + x / scale) as usize];
            let alpha = u64::from(a);
            sum[0] += u64::from(r) * alpha;
            sum[1] += u64::from(g) * alpha;
            sum[2] += u64::from(b) * alpha;
            sum[3] += alpha;
        }
    }
    let cells = u64::from(scale * scale);
    let mut rgba = Vec::with_capacity(sums.len() * 4);
    for [r, g, b, a] in sums {
        if a == 0 {
            rgba.extend_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let colour = |c: u64| u8::try_from((c + a / 2) / a).unwrap_or(u8::MAX);
        let alpha = u8::try_from((a + cells / 2) / cells).unwrap_or(u8::MAX);
        rgba.extend_from_slice(&[colour(r), colour(g), colour(b), alpha]);
    }
    encode(out_w, out_h, &rgba).map_err(|_| NotASkin)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decode(png: &[u8]) -> (u32, u32, Vec<u8>) {
        let mut decoder = png::Decoder::new(Cursor::new(png));
        decoder.set_transformations(png::Transformations::EXPAND);
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        (info.width, info.height, buf)
    }

    fn picture(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut rgba = Vec::new();
        for y in 0..height {
            for x in 0..width {
                rgba.extend_from_slice(&pixel(x, y));
            }
        }
        encode(width, height, &rgba).unwrap()
    }

    #[test]
    fn a_standard_skin_keeps_its_pixels() {
        let skin = picture(64, 64, |x, y| [x as u8 * 4, y as u8 * 4, 7, 255]);
        let (w, h, rgba) = decode(&for_minecraft(&skin).unwrap());
        assert_eq!((w, h), (64, 64));
        assert_eq!(&rgba[..4], &[0, 0, 7, 255]);
        let last = rgba.len() - 4;
        assert_eq!(&rgba[last..], &[252, 252, 7, 255]);
    }

    #[test]
    fn an_hd_skin_is_shrunk_and_an_animation_gives_its_first_frame() {
        // 128×128, two frames: the first is red with a transparent half of each
        // 2×2 block, the second is blue.
        let strip = picture(128, 256, |x, y| {
            if y >= 128 {
                [0, 0, 255, 255]
            } else if x % 2 == 0 {
                [255, 0, 0, 255]
            } else {
                [0, 255, 0, 0]
            }
        });
        let (w, h, rgba) = decode(&for_minecraft(&strip).unwrap());
        assert_eq!((w, h), (64, 64));
        // The transparent green weighs nothing; the block is half opaque red.
        assert_eq!(&rgba[..4], &[255, 0, 0, 128]);
        assert!(rgba.chunks(4).all(|p| p == [255, 0, 0, 128]));
    }

    #[test]
    fn the_old_layout_stays_64_by_32() {
        let old = picture(128, 64, |_, _| [9, 9, 9, 255]);
        let (w, h, _) = decode(&for_minecraft(&old).unwrap());
        assert_eq!((w, h), (64, 32));
    }

    #[test]
    fn what_is_not_a_skin_is_refused() {
        for junk in [
            Vec::new(),
            b"\x89PNG\r\n\x1a\nnot really".to_vec(),
            picture(64, 48, |_, _| [0, 0, 0, 255]),
            picture(100, 100, |_, _| [0, 0, 0, 255]),
            picture(32, 32, |_, _| [0, 0, 0, 255]),
        ] {
            assert_eq!(for_minecraft(&junk), Err(NotASkin));
        }
        // Cut off in the middle of the image data.
        let whole = picture(64, 64, |x, y| [x as u8, y as u8, 1, 255]);
        assert_eq!(for_minecraft(&whole[..whole.len() / 2]), Err(NotASkin));
    }
}
