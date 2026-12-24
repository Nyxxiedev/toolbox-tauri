//! Background removal: knock out a plain / evenly coloured background.
//!
//! Port of the Python `auto_bg_color` and `remove_background` helpers.

/// Guess the background colour as the per-channel median of a border strip.
///
/// * `strip` is the strip width in pixels (original default: 4, clamped to
///   half the image dimensions and at least 1).
pub fn auto_bg_color(img: &image::RgbaImage) -> [u8; 3] {
    auto_bg_color_strip(img, 4)
}

/// Like [`auto_bg_color`] with a configurable border strip width.
pub fn auto_bg_color_strip(img: &image::RgbaImage, strip: u32) -> [u8; 3] {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return [0, 0, 0];
    }
    let s = strip.max(1).min(h / 2).min(w / 2).max(1);
    let mut channels: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    let estimate = (2 * s * w + 2 * s * h) as usize;
    for v in &mut channels {
        v.reserve(estimate);
    }
    let mut collect = |x: u32, y: u32| {
        let p = img.get_pixel(x, y);
        channels[0].push(p[0]);
        channels[1].push(p[1]);
        channels[2].push(p[2]);
    };
    for y in 0..s {
        for x in 0..w {
            collect(x, y);
        }
    }
    for y in (h - s)..h {
        for x in 0..w {
            collect(x, y);
        }
    }
    for y in s..(h - s) {
        for x in 0..s {
            collect(x, y);
        }
        for x in (w - s)..w {
            collect(x, y);
        }
    }
    [
        median_round(&mut channels[0]),
        median_round(&mut channels[1]),
        median_round(&mut channels[2]),
    ]
}

/// Median of a byte slice, rounded half-to-even like Python's `round`.
fn median_round(values: &mut [u8]) -> u8 {
    if values.is_empty() {
        return 0;
    }
    values.sort_unstable();
    let n = values.len();
    if n % 2 == 1 {
        values[n / 2]
    } else {
        let a = values[n / 2 - 1] as u32;
        let b = values[n / 2] as u32;
        let sum = a + b;
        let floor = sum / 2;
        let rem = sum % 2;
        if rem == 0 {
            // Average is an integer already.
            floor as u8
        } else {
            // Exactly .5: round to even.
            if floor % 2 == 0 {
                floor as u8
            } else {
                (floor + 1) as u8
            }
        }
    }
}

/// Gaussian weights (edge-clamped, Pillow-like radius = sigma).
fn gaussian_weights(sigma: f64) -> Vec<f32> {
    let sigma = sigma.max(0.05);
    let radius = (3.0 * sigma).ceil() as i32;
    let mut w = Vec::with_capacity((radius * 2 + 1) as usize);
    let mut sum = 0.0f32;
    for i in -radius..=radius {
        let x = i as f64 / sigma;
        let v = (-0.5 * x * x).exp() as f32;
        w.push(v);
        sum += v;
    }
    for v in &mut w {
        *v /= sum;
    }
    w
}

/// Separable Gaussian blur of a single-channel f32 plane.
fn gaussian_plane(plane: &mut [f32], w: usize, h: usize, sigma: f64) {
    if sigma <= 0.0 || w == 0 || h == 0 {
        return;
    }
    let weights = gaussian_weights(sigma);
    let radius = (weights.len() / 2) as i32;
    let mut tmp = vec![0.0f32; plane.len()];
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = 0.0f32;
            for (ki, &weight) in weights.iter().enumerate() {
                let sx = (x as i32 + ki as i32 - radius).clamp(0, w as i32 - 1) as usize;
                acc += plane[row + sx] * weight;
            }
            tmp[row + x] = acc;
        }
    }
    for y in 0..h {
        for x in 0..w {
            let mut acc = 0.0f32;
            for (ki, &weight) in weights.iter().enumerate() {
                let sy = (y as i32 + ki as i32 - radius).clamp(0, h as i32 - 1) as usize;
                acc += tmp[sy * w + x] * weight;
            }
            plane[y * w + x] = acc;
        }
    }
}

/// Return an RGBA copy of `img` with pixels close to `bg` made transparent.
///
/// * `tolerance` — 0..=100. 0 removes only the exact colour, 100 nearly
///   everything. The colour distance threshold is
///   `max(2.5, tolerance / 100 * 300)`, with a soft ramp from `lo = 0.72 *
///   threshold` to `hi = 1.12 * threshold + 2`.
/// * `feather` — edge softness in pixels, 0..=12 (original default 2.0).
///   Values below 0.3 disable feathering; otherwise the alpha mask is blurred
///   with a Gaussian of this radius and the fringe is choked slightly.
pub fn remove_background(
    img: &image::RgbaImage,
    bg: [u8; 3],
    tolerance: f64,
    feather: f64,
) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let wu = w as usize;
    let hu = h as usize;
    let bgf = [bg[0] as f32, bg[1] as f32, bg[2] as f32];
    let threshold = (tolerance / 100.0 * 300.0).max(2.5) as f32;
    let lo = threshold * 0.72;
    let hi = threshold * 1.12 + 2.0;
    let inv_range = 1.0 / (hi - lo);

    let mut alpha = vec![0.0f32; wu * hu];
    for y in 0..hu {
        for x in 0..wu {
            let p = img.get_pixel(x as u32, y as u32);
            let dr = p[0] as f32 - bgf[0];
            let dg = p[1] as f32 - bgf[1];
            let db = p[2] as f32 - bgf[2];
            let dist = (dr * dr + dg * dg + db * db).sqrt();
            let a = ((dist - lo) * inv_range).clamp(0.0, 1.0);
            alpha[y * wu + x] = a;
        }
    }

    if feather >= 0.3 {
        // Match the original's 8-bit intermediate then re-normalise.
        let mut plane: Vec<f32> = alpha
            .iter()
            .map(|&a| ((a * 255.0) as u8) as f32)
            .collect();
        gaussian_plane(&mut plane, wu, hu, feather);
        for (dst, &v) in alpha.iter_mut().zip(plane.iter()) {
            let a = (v.round() / 255.0).clamp(0.0, 1.0);
            *dst = ((a - 0.10) / 0.90).clamp(0.0, 1.0);
        }
    }

    let mut out = image::RgbaImage::new(w, h);
    for y in 0..hu {
        for x in 0..wu {
            let p = img.get_pixel(x as u32, y as u32);
            let a = (alpha[y * wu + x] * 255.0) as u8;
            out.put_pixel(x as u32, y as u32, image::Rgba([p[0], p[1], p[2], a]));
        }
    }
    out
}

/// Parse `#rrggbb` (or `rrggbb`) hex colour strings.
pub fn parse_hex_color(s: &str) -> Option<[u8; 3]> {
    let t = s.trim().trim_start_matches('#');
    if t.len() != 6 || !t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&t[0..2], 16).ok()?;
    let g = u8::from_str_radix(&t[2..4], 16).ok()?;
    let b = u8::from_str_radix(&t[4..6], 16).ok()?;
    Some([r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid_border_image(w: u32, h: u32, border: [u8; 4], center: [u8; 4]) -> image::RgbaImage {
        let mut img = image::RgbaImage::from_pixel(w, h, image::Rgba(border));
        for y in 4..h - 4 {
            for x in 4..w - 4 {
                img.put_pixel(x, y, image::Rgba(center));
            }
        }
        img
    }

    #[test]
    fn auto_bg_from_solid_border() {
        let img = solid_border_image(
            32,
            32,
            [200, 150, 100, 255],
            [20, 20, 20, 255],
        );
        assert_eq!(auto_bg_color(&img), [200, 150, 100]);
    }

    #[test]
    fn auto_bg_rounds_median_half_to_even() {
        // Two values 10 and 11 -> 10.5 -> round half to even -> 10.
        let mut img = image::RgbaImage::new(2, 2);
        for (i, p) in img.pixels_mut().enumerate() {
            let v = if i < 2 { 10 } else { 11 };
            *p = image::Rgba([v, v, v, 255]);
        }
        assert_eq!(auto_bg_color(&img), [10, 10, 10]);
    }

    #[test]
    fn tolerance_removes_matching_and_keeps_others() {
        let mut img = image::RgbaImage::from_pixel(20, 20, image::Rgba([250, 250, 250, 255]));
        for y in 5..15 {
            for x in 5..15 {
                img.put_pixel(x, y, image::Rgba([20, 40, 200, 255]));
            }
        }
        let out = remove_background(&img, [250, 250, 250], 30.0, 0.0);
        // Background corners fully transparent.
        assert_eq!(out.get_pixel(0, 0)[3], 0);
        // Subject centre fully opaque.
        assert_eq!(out.get_pixel(10, 10)[3], 255);
        // RGB preserved.
        let center = out.get_pixel(10, 10);
        assert_eq!((center[0], center[1], center[2]), (20, 40, 200));

        // Zero tolerance: the exact colour is removed, clearly different
        // colours stay opaque.
        let mut exact = image::RgbaImage::from_pixel(4, 4, image::Rgba([250, 250, 250, 255]));
        exact.put_pixel(0, 0, image::Rgba([240, 250, 250, 255]));
        let out0 = remove_background(&exact, [250, 250, 250], 0.0, 0.0);
        assert_eq!(out0.get_pixel(1, 0)[3], 0);
        assert_eq!(out0.get_pixel(0, 0)[3], 255);
    }

    #[test]
    fn feather_softens_edges() {
        let mut img = image::RgbaImage::from_pixel(20, 20, image::Rgba([255, 255, 255, 255]));
        for y in 0..20 {
            for x in 10..20 {
                img.put_pixel(x, y, image::Rgba([0, 0, 0, 255]));
            }
        }
        let out = remove_background(&img, [255, 255, 255], 30.0, 2.0);
        // Some intermediate alpha exists near the edge after feathering.
        let has_soft = out.pixels().any(|p| p[3] > 0 && p[3] < 255);
        assert!(has_soft);
        // Interior black stays opaque.
        assert_eq!(out.get_pixel(18, 10)[3], 255);
        assert_eq!(out.get_pixel(1, 10)[3], 0);
    }

    #[test]
    fn hex_helper() {
        assert_eq!(parse_hex_color("#ff8040"), Some([255, 128, 64]));
        assert_eq!(parse_hex_color("00ff00"), Some([0, 255, 0]));
        assert_eq!(parse_hex_color("bogus"), None);
    }
}
