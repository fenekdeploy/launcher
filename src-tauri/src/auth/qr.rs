//! The QR code of a sign-in from another device, drawn as one SVG path.
//!
//! The interface draws `<path d=…>` from [`Qr::path`] in a square of [`Qr::size`]
//! modules plus the quiet zone; no markup crosses the bridge, only `M`, `h`, `v` and
//! `z` with numbers.

use qrcodegen::{QrCode, QrCodeEcc};
use serde::Serialize;

/// Modules of white border on each side, as the standard asks.
pub const QUIET_ZONE: i32 = 4;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Qr {
    /// Width and height in modules, quiet zone included.
    pub size: i32,
    /// Every dark module as a unit square, in module coordinates.
    pub path: String,
}

/// Encodes `text` (a URL of at most 256 bytes) with medium error correction. `None`
/// for text that does not fit.
pub fn encode(text: &str) -> Option<Qr> {
    if text.is_empty() || text.len() > 256 {
        return None;
    }
    let code = QrCode::encode_text(text, QrCodeEcc::Medium).ok()?;
    let modules = code.size();
    let mut path = String::new();
    for y in 0..modules {
        let mut x = 0;
        while x < modules {
            if !code.get_module(x, y) {
                x += 1;
                continue;
            }
            // One rectangle per horizontal run of dark modules.
            let start = x;
            while x < modules && code.get_module(x, y) {
                x += 1;
            }
            let run = x - start;
            path.push_str(&format!(
                "M{} {}h{run}v1h-{run}z",
                start + QUIET_ZONE,
                y + QUIET_ZONE
            ));
        }
    }
    Some(Qr {
        size: modules + 2 * QUIET_ZONE,
        path,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_becomes_a_path_of_squares_only() {
        let qr = encode("https://www.microsoft.com/link?otc=ABCD-EFGH").unwrap();
        // Version 4 (33 modules) for this length at medium correction.
        assert_eq!(qr.size, 33 + 8);
        assert!(qr.path.starts_with("M4 4h7v1h-7z"), "finder pattern first");
        assert!(
            qr.path
                .bytes()
                .all(|b| b.is_ascii_digit() || b" Mhvz-".contains(&b))
        );
    }

    #[test]
    fn empty_or_long_text_is_refused() {
        assert_eq!(encode(""), None);
        assert_eq!(encode(&"a".repeat(257)), None);
        assert!(encode(&"a".repeat(256)).is_some());
    }
}
