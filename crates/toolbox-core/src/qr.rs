//! QR code generation, mirroring the original Python `make_qr_image`.

use qrcode::types::Color;
use qrcode::{EcLevel, QrCode};
use serde::{Deserialize, Serialize};

use crate::Result;

/// Options for rendering a QR code image.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct QrOptions {
    /// Text or URL to encode.
    pub text: String,
    /// Error correction level: `"L"`, `"M"`, `"Q"` or `"H"` (default `"M"`).
    pub ecc: String,
    /// Output image size in pixels (default 512).
    pub size: u32,
    /// Quiet zone in modules (default 4).
    pub quiet_zone: u32,
    /// Foreground colour, `"#rrggbb"` (default `"#000000"`).
    pub fg: String,
    /// Background colour, `"#rrggbb"` (default `"#ffffff"`).
    pub bg: String,
}

impl Default for QrOptions {
    fn default() -> Self {
        Self {
            text: String::new(),
            ecc: "M".to_string(),
            size: 512,
            quiet_zone: 4,
            fg: "#000000".to_string(),
            bg: "#ffffff".to_string(),
        }
    }
}

/// Parse an `#rrggbb` (or `rrggbb`) colour string into RGB bytes.
pub fn parse_hex_color(s: &str) -> Result<[u8; 3]> {
    let t = s.trim().trim_start_matches('#');
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Invalid colour '{s}': expected #rrggbb").into());
    }
    let r = u8::from_str_radix(&t[0..2], 16)?;
    let g = u8::from_str_radix(&t[2..4], 16)?;
    let b = u8::from_str_radix(&t[4..6], 16)?;
    Ok([r, g, b])
}

fn ecc_level(ecc: &str) -> EcLevel {
    match ecc.to_ascii_uppercase().as_str() {
        "L" => EcLevel::L,
        "Q" => EcLevel::Q,
        "H" => EcLevel::H,
        _ => EcLevel::M,
    }
}

/// Render `opts.text` as a square QR code RGBA image of `opts.size` pixels.
pub fn make_qr_image(opts: &QrOptions) -> Result<image::RgbaImage> {
    if opts.text.is_empty() {
        return Err("No text to encode".into());
    }
    if opts.size == 0 {
        return Err("Output size must be at least 1 pixel".into());
    }
    let fg = parse_hex_color(&opts.fg)?;
    let bg = parse_hex_color(&opts.bg)?;
    let level = ecc_level(&opts.ecc);
    let code = QrCode::with_error_correction_level(opts.text.as_bytes(), level)
        .map_err(|e| format!("Could not encode QR code: {e}"))?;
    let modules = code.width() as u32;
    let quiet = opts.quiet_zone;
    let total = modules + quiet * 2;
    if total == 0 {
        return Err("Invalid QR code dimensions".into());
    }
    let size = opts.size;

    // Same scaling as the original: integer box size rounded to at least 1,
    // then nearest-neighbour to the requested size.
    let box_size = ((size as f64 / total as f64).round() as u32).max(1);
    let canvas = total.saturating_mul(box_size).max(1);
    let colors = code.to_colors();

    let mut img = image::RgbaImage::new(size, size);
    for y in 0..size {
        // Map output pixel to canvas pixel then to module.
        let cy = ((y as u64 * canvas as u64) / size as u64) as u32;
        let my = cy / box_size;
        for x in 0..size {
            let cx = ((x as u64 * canvas as u64) / size as u64) as u32;
            let mx = cx / box_size;
            let is_dark = if mx >= quiet && my >= quiet {
                let qx = mx - quiet;
                let qy = my - quiet;
                if qx < modules && qy < modules {
                    matches!(colors[(qy * modules + qx) as usize], Color::Dark)
                } else {
                    false
                }
            } else {
                false
            };
            let c = if is_dark { fg } else { bg };
            img.put_pixel(x, y, image::Rgba([c[0], c[1], c[2], 255]));
        }
    }
    Ok(img)
}

/// Render the QR code and encode it as PNG bytes.
pub fn make_qr_png(opts: &QrOptions) -> Result<Vec<u8>> {
    let img = make_qr_image(opts)?;
    let mut out = Vec::new();
    let dynimg = image::DynamicImage::ImageRgba8(img);
    dynimg.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn png_header_and_size() {
        let opts = QrOptions {
            text: "https://example.com".into(),
            ..Default::default()
        };
        let img = make_qr_image(&opts).unwrap();
        assert_eq!(img.dimensions(), (512, 512));

        let png = make_qr_png(&opts).unwrap();
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a]);
        let decoded = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(decoded.dimensions(), (512, 512));
    }

    #[test]
    fn colours_present_and_custom_size() {
        let opts = QrOptions {
            text: "hello".into(),
            ecc: "H".into(),
            size: 200,
            quiet_zone: 2,
            fg: "#112233".into(),
            bg: "#aabbcc".into(),
        };
        let img = make_qr_image(&opts).unwrap();
        assert_eq!(img.dimensions(), (200, 200));
        // Corners are in the quiet zone -> background colour.
        assert_eq!(*img.get_pixel(0, 0), image::Rgba([0xaa, 0xbb, 0xcc, 255]));
        let mut has_fg = false;
        let mut has_bg = false;
        for p in img.pixels() {
            if *p == image::Rgba([0x11, 0x22, 0x33, 255]) {
                has_fg = true;
            }
            if *p == image::Rgba([0xaa, 0xbb, 0xcc, 255]) {
                has_bg = true;
            }
        }
        assert!(has_fg && has_bg);
    }

    #[test]
    fn errors_are_clear() {
        let empty = QrOptions::default();
        assert!(make_qr_image(&empty).is_err());

        let bad_colour = QrOptions {
            text: "x".into(),
            fg: "not-a-colour".into(),
            ..Default::default()
        };
        let err = make_qr_image(&bad_colour).unwrap_err().to_string();
        assert!(err.to_lowercase().contains("colour"));
    }

    #[test]
    fn ecc_fallback_and_variants() {
        for ecc in ["L", "M", "Q", "H", "", "weird"] {
            let opts = QrOptions {
                text: "test".into(),
                ecc: ecc.into(),
                size: 128,
                ..Default::default()
            };
            assert!(make_qr_image(&opts).is_ok());
        }
    }
}
