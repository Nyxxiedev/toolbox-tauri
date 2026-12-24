//! Palette extractor: pull the dominant colours out of an image.
//!
//! Uses a deterministic histogram + median-cut clustering instead of Pillow's
//! quantiser. Transparent pixels (alpha == 0) are ignored.

use serde::{Deserialize, Serialize};

/// A single dominant colour entry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Swatch {
    /// Lowercase `#rrggbb` string.
    pub hex: String,
    /// RGB channels.
    pub rgb: [u8; 3],
    /// Fraction of sampled pixels (0..=1).
    pub share: f64,
}

#[derive(Clone, Copy)]
struct Bin {
    key: [u8; 3],
    count: u64,
    sum: [u64; 3],
}

/// Dominant colours of `img`, sorted by share (most common first), at most
/// `count` entries (clamped to 1..=32 like the original).
pub fn extract_palette(img: &image::RgbaImage, count: u8) -> Vec<Swatch> {
    let count = (count as usize).clamp(1, 32);
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Vec::new();
    }

    // Histogram in a 5-bit per channel grid (32^3 = 32768 bins).
    let mut histogram: Vec<(u64, [u64; 3])> = vec![(0, [0; 3]); 32768];
    let mut total: u64 = 0;
    for p in img.pixels() {
        if p[3] == 0 {
            continue;
        }
        let r = p[0] as usize;
        let g = p[1] as usize;
        let b = p[2] as usize;
        let idx = ((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3);
        let entry = &mut histogram[idx];
        entry.0 += 1;
        entry.1[0] += r as u64;
        entry.1[1] += g as u64;
        entry.1[2] += b as u64;
        total += 1;
    }
    if total == 0 {
        return Vec::new();
    }

    let mut bins: Vec<Bin> = Vec::new();
    for (idx, &(c, sum)) in histogram.iter().enumerate() {
        if c > 0 {
            let key = [((idx >> 10) & 31) as u8, ((idx >> 5) & 31) as u8, (idx & 31) as u8];
            bins.push(Bin { key, count: c, sum });
        }
    }

    // If there are no more unique bins than requested, return them directly.
    if bins.len() <= count {
        let mut out: Vec<Swatch> = bins
            .iter()
            .map(|b| {
                let rgb = [
                    (b.sum[0] as f64 / b.count as f64).round() as u8,
                    (b.sum[1] as f64 / b.count as f64).round() as u8,
                    (b.sum[2] as f64 / b.count as f64).round() as u8,
                ];
                Swatch {
                    hex: hex_of(rgb),
                    rgb,
                    share: b.count as f64 / total as f64,
                }
            })
            .collect();
        sort_swatches(&mut out);
        return out;
    }

    // Median-cut over histogram bins.
    let mut boxes: Vec<Vec<usize>> = vec![(0..bins.len()).collect()];
    while boxes.len() < count {
        // Pick the box with the largest channel range that can still split.
        let mut best_box = None;
        let mut best_score = 0u32;
        for (bi, b) in boxes.iter().enumerate() {
            if b.len() < 2 {
                continue;
            }
            let mut mn = [u8::MAX; 3];
            let mut mx = [0u8; 3];
            for &i in b {
                for c in 0..3 {
                    mn[c] = mn[c].min(bins[i].key[c]);
                    mx[c] = mx[c].max(bins[i].key[c]);
                }
            }
            let range = (mx[0] - mn[0]).max(mx[1] - mn[1]).max(mx[2] - mn[2]) as u32;
            // Prefer larger range, tie-break by pixel count for stability.
            let score = range * 1000 + (b.len() as u32).min(999);
            if range > 0 && score > best_score {
                best_score = score;
                best_box = Some(bi);
            }
        }
        let bi = match best_box {
            Some(b) => b,
            None => break,
        };
        let indices = boxes.swap_remove(bi);
        // Split along the channel with the largest range.
        let mut mn = [u8::MAX; 3];
        let mut mx = [0u8; 3];
        for &i in &indices {
            for c in 0..3 {
                mn[c] = mn[c].min(bins[i].key[c]);
                mx[c] = mx[c].max(bins[i].key[c]);
            }
        }
        let mut channel = 0;
        let mut best_range = 0u8;
        for c in 0..3 {
            let r = mx[c] - mn[c];
            if r > best_range {
                best_range = r;
                channel = c;
            }
        }
        let mut sorted = indices;
        sorted.sort_by(|&a, &b| {
            let ka = bins[a];
            let kb = bins[b];
            ka.key[channel]
                .cmp(&kb.key[channel])
                .then(ka.key[(channel + 1) % 3].cmp(&kb.key[(channel + 1) % 3]))
                .then(ka.key[(channel + 2) % 3].cmp(&kb.key[(channel + 2) % 3]))
        });
        let box_total: u64 = sorted.iter().map(|&i| bins[i].count).sum();
        let mut acc = 0u64;
        let mut split = 0usize;
        for (pos, &i) in sorted.iter().enumerate() {
            acc += bins[i].count;
            if acc * 2 >= box_total {
                split = pos + 1;
                break;
            }
        }
        if split == 0 || split >= sorted.len() {
            split = sorted.len() / 2;
        }
        let left = sorted[..split].to_vec();
        let right = sorted[split..].to_vec();
        boxes.push(left);
        boxes.push(right);
    }

    let mut out: Vec<Swatch> = Vec::new();
    for b in boxes {
        let mut n = 0u64;
        let mut sum = [0u64; 3];
        for &i in &b {
            n += bins[i].count;
            for c in 0..3 {
                sum[c] += bins[i].sum[c];
            }
        }
        if n == 0 {
            continue;
        }
        let rgb = [
            (sum[0] as f64 / n as f64).round() as u8,
            (sum[1] as f64 / n as f64).round() as u8,
            (sum[2] as f64 / n as f64).round() as u8,
        ];
        out.push(Swatch {
            hex: hex_of(rgb),
            rgb,
            share: n as f64 / total as f64,
        });
    }
    sort_swatches(&mut out);
    out
}

fn hex_of(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn sort_swatches(out: &mut [Swatch]) {
    out.sort_by(|a, b| {
        b.share
            .partial_cmp(&a.share)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.rgb.cmp(&b.rgb))
    });
}

/// Comma separated hex list, handy for CSS or design tools.
pub fn palette_css(palette: &[Swatch]) -> String {
    palette
        .iter()
        .map(|c| c.hex.as_str())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn solid_image_gives_one_dominant_swatch() {
        let img = image::RgbaImage::from_pixel(16, 16, image::Rgba([12, 34, 56, 255]));
        let p = extract_palette(&img, 6);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].rgb, [12, 34, 56]);
        assert_eq!(p[0].hex, "#0c2238");
        assert!((p[0].share - 1.0).abs() < 1e-9);
    }

    #[test]
    fn dominant_colour_first_and_shares_sum_to_one() {
        let mut img = image::RgbaImage::new(10, 10);
        for y in 0..10 {
            for x in 0..10 {
                let c = if x < 7 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                img.put_pixel(x, y, image::Rgba(c));
            }
        }
        let p = extract_palette(&img, 2);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].rgb, [255, 0, 0]);
        assert!((p[0].share - 0.7).abs() < 1e-9);
        assert_eq!(p[1].rgb, [0, 0, 255]);
        assert!((p[1].share - 0.3).abs() < 1e-9);
        assert_eq!(palette_css(&p), "#ff0000, #0000ff");
    }

    #[test]
    fn transparent_pixels_are_skipped() {
        let mut img = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 0]));
        img.put_pixel(0, 0, image::Rgba([10, 20, 30, 255]));
        let p = extract_palette(&img, 4);
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].rgb, [10, 20, 30]);
        assert!((p[0].share - 1.0).abs() < 1e-9);
    }

    #[test]
    fn deterministic_and_respects_count() {
        let mut img = image::RgbaImage::new(64, 64);
        for y in 0..64 {
            for x in 0..64 {
                let r = ((x * 4) % 256) as u8;
                let g = ((y * 4) % 256) as u8;
                let b = (((x + y) * 2) % 256) as u8;
                img.put_pixel(x, y, image::Rgba([r, g, b, 255]));
            }
        }
        let a = extract_palette(&img, 5);
        let b = extract_palette(&img, 5);
        assert_eq!(a.len(), 5);
        assert_eq!(a.len(), b.len());
        for (x, y) in a.iter().zip(b.iter()) {
            assert_eq!(x.rgb, y.rgb);
            assert!((x.share - y.share).abs() < 1e-12);
        }
        let sum: f64 = a.iter().map(|s| s.share).sum();
        assert!((sum - 1.0).abs() < 1e-6);
        for w in a.windows(2) {
            assert!(w[0].share >= w[1].share);
        }
    }

    #[test]
    fn count_clamped() {
        let img = image::RgbaImage::from_pixel(2, 2, image::Rgba([1, 2, 3, 255]));
        assert_eq!(extract_palette(&img, 0).len(), 1);
        assert_eq!(extract_palette(&img, 255).len(), 1);
    }
}
