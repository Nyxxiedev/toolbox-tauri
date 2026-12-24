//! Image effects: blur, pixelate, CRT scanlines, chromatic aberration, VHS,
//! glitch, vignette, film grain and retro palettes.
//!
//! Alpha is preserved: every effect operates on RGB only and copies the input
//! alpha channel to the output unchanged.

use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use serde::{Deserialize, Serialize};

use crate::Result;

/// Effect settings mirroring the original Python `DEFAULT_SETTINGS` dict.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct EffectSettings {
    /// Gaussian blur radius in px (0–20).
    pub blur: f64,
    /// Pixelate block size in px (0 = off, 2–80).
    pub pixelate: u32,
    /// CRT scanline strength (0–1).
    pub scanlines: f64,
    /// Chromatic aberration shift in px at 1000 px wide (0–24).
    pub chromatic: f64,
    /// Composite VHS look (0–1).
    pub vhs: f64,
    /// Corner darkening (0–1).
    pub vignette: f64,
    /// Film grain (0–1).
    pub grain: f64,
    /// Slice displacement glitch (0–1).
    pub glitch: f64,
    /// Makes the glitch repeatable; change for a new pattern.
    pub glitch_seed: u64,
    /// none | gameboy | pico8 | cga | sepia | mono | terminal
    pub palette: String,
}

impl Default for EffectSettings {
    fn default() -> Self {
        Self {
            blur: 0.0,
            pixelate: 0,
            scanlines: 0.0,
            chromatic: 0.0,
            vhs: 0.0,
            vignette: 0.0,
            grain: 0.0,
            glitch: 0.0,
            glitch_seed: 7,
            palette: "none".to_string(),
        }
    }
}

const GAMEBOY: [[u8; 3]; 4] = [
    [15, 56, 15],
    [48, 98, 48],
    [139, 172, 15],
    [155, 188, 15],
];

const PICO8: [[u8; 3]; 16] = [
    [0, 0, 0],
    [29, 43, 83],
    [126, 37, 83],
    [0, 135, 81],
    [171, 82, 54],
    [95, 87, 79],
    [194, 195, 199],
    [255, 241, 232],
    [255, 0, 77],
    [255, 163, 0],
    [255, 236, 39],
    [0, 228, 54],
    [41, 173, 255],
    [131, 118, 156],
    [255, 119, 168],
    [255, 204, 170],
];

const CGA: [[u8; 3]; 16] = [
    [0, 0, 0],
    [0, 0, 170],
    [0, 170, 0],
    [0, 170, 170],
    [170, 0, 0],
    [170, 0, 170],
    [170, 85, 0],
    [170, 170, 170],
    [85, 85, 85],
    [85, 85, 255],
    [85, 255, 85],
    [85, 255, 255],
    [255, 85, 85],
    [255, 85, 255],
    [255, 255, 85],
    [255, 255, 255],
];

const MONO: [[u8; 3]; 5] = [
    [0, 0, 0],
    [64, 64, 64],
    [128, 128, 128],
    [192, 192, 192],
    [255, 255, 255],
];

const TERMINAL: [[u8; 3]; 6] = [
    [0, 12, 4],
    [0, 40, 12],
    [0, 90, 25],
    [0, 160, 45],
    [40, 230, 90],
    [190, 255, 200],
];

fn palette_lut(name: &str) -> Option<&'static [[u8; 3]]> {
    match name {
        "gameboy" => Some(&GAMEBOY),
        "pico8" => Some(&PICO8),
        "cga" => Some(&CGA),
        "mono" => Some(&MONO),
        "terminal" => Some(&TERMINAL),
        _ => None,
    }
}

/// Built-in presets with exact original names and values.
pub fn builtin_presets() -> Vec<(String, EffectSettings)> {
    let d = EffectSettings::default;
    vec![
        (
            "CRT + slight blur".to_string(),
            EffectSettings {
                blur: 1.2,
                scanlines: 0.55,
                chromatic: 4.0,
                vignette: 0.4,
                grain: 0.12,
                ..d()
            },
        ),
        (
            "Old VHS tape".to_string(),
            EffectSettings {
                vhs: 0.8,
                grain: 0.2,
                vignette: 0.25,
                ..d()
            },
        ),
        (
            "Game Boy".to_string(),
            EffectSettings {
                palette: "gameboy".to_string(),
                pixelate: 3,
                vignette: 0.2,
                ..d()
            },
        ),
        (
            "PICO-8 pixel art".to_string(),
            EffectSettings {
                palette: "pico8".to_string(),
                pixelate: 5,
                ..d()
            },
        ),
        (
            "Glitch".to_string(),
            EffectSettings {
                glitch: 0.65,
                chromatic: 5.0,
                scanlines: 0.2,
                ..d()
            },
        ),
        (
            "Soft film".to_string(),
            EffectSettings {
                blur: 0.8,
                grain: 0.35,
                vignette: 0.35,
                palette: "sepia".to_string(),
                ..d()
            },
        ),
        (
            "Dreamy glow".to_string(),
            EffectSettings {
                blur: 0.6,
                scanlines: 0.0,
                vignette: 0.3,
                grain: 0.08,
                chromatic: 2.0,
                ..d()
            },
        ),
    ]
}

/// `(key, label)` pairs for every palette choice.
pub fn palette_names() -> Vec<(String, String)> {
    [
        ("none", "No palette"),
        ("gameboy", "Game Boy (4 colours)"),
        ("pico8", "PICO-8 (16 colours)"),
        ("cga", "CGA (16 colours)"),
        ("sepia", "Sepia"),
        ("mono", "Monochrome"),
        ("terminal", "Green terminal"),
    ]
    .iter()
    .map(|(k, l)| (k.to_string(), l.to_string()))
    .collect()
}

/// Translate "pixels at 1000 px wide" settings to a concrete image width.
pub fn settings_for_width(settings: &EffectSettings, width: u32) -> EffectSettings {
    let scale = (width as f64 / 1000.0).max(0.35);
    let mut out = settings.clone();
    out.blur *= scale;
    if out.pixelate > 1 {
        out.pixelate = ((out.pixelate as f64 * scale).round() as u32).max(2);
    }
    out
}

/// True when the settings would leave the image unchanged.
pub fn is_identity(settings: &EffectSettings) -> bool {
    (settings.pixelate as f64) <= 1.0
        && settings.blur <= 0.01
        && settings.vhs <= 0.005
        && settings.chromatic <= 0.05
        && settings.glitch <= 0.005
        && settings.scanlines <= 0.005
        && settings.vignette <= 0.005
        && settings.grain <= 0.005
        && settings.palette == "none"
}

// ---------------------------------------------------------------------------
// helpers
// ---------------------------------------------------------------------------

#[inline]
fn clamp_u8(v: f32) -> u8 {
    if v <= 0.0 {
        0
    } else if v >= 255.0 {
        255
    } else {
        v as u8
    }
}

/// Standard normal sample using Box-Muller, deterministic from the RNG.
#[inline]
fn normal<R: Rng + ?Sized>(rng: &mut R) -> f64 {
    let mut u1 = rng.gen::<f64>();
    while u1 <= 1e-12 {
        u1 = rng.gen::<f64>();
    }
    let u2 = rng.gen::<f64>();
    (-2.0 * u1.ln()).sqrt() * (2.0 * std::f64::consts::PI * u2).cos()
}

/// Gaussian kernel (unnormalised weights with edge clamping), matching a
/// Pillow-like GaussianBlur of the given radius (sigma).
fn gaussian_weights(sigma: f64) -> Vec<f32> {
    let sigma = sigma.max(0.05);
    let radius = (3.0 * sigma).ceil() as i32;
    let mut w = Vec::with_capacity((radius * 2 + 1) as usize);
    let mut sum = 0.0;
    for i in -radius..=radius {
        let x = i as f64 / sigma;
        let v = (-0.5 * x * x).exp() as f32;
        w.push(v);
        sum += v as f64;
    }
    for v in &mut w {
        *v /= sum as f32;
    }
    w
}

/// Separable Gaussian blur on RGB, alpha preserved. Operates on f32 buffer
/// layout `[r, g, b, a]` per pixel.
fn gaussian_rgba(buf: &mut [f32], w: usize, h: usize, sigma: f64) {
    if sigma <= 0.0 || w == 0 || h == 0 {
        return;
    }
    let weights = gaussian_weights(sigma);
    let radius = (weights.len() / 2) as i32;
    let mut tmp = vec![0.0f32; buf.len()];

    // Horizontal pass.
    for y in 0..h {
        let row = y * w;
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            for (ki, &weight) in weights.iter().enumerate() {
                let sx = (x as i32 + ki as i32 - radius).clamp(0, w as i32 - 1) as usize;
                let p = &buf[(row + sx) * 4..(row + sx) * 4 + 3];
                acc[0] += p[0] * weight;
                acc[1] += p[1] * weight;
                acc[2] += p[2] * weight;
            }
            let o = (row + x) * 4;
            tmp[o] = acc[0];
            tmp[o + 1] = acc[1];
            tmp[o + 2] = acc[2];
            tmp[o + 3] = buf[o + 3];
        }
    }

    // Vertical pass.
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 3];
            for (ki, &weight) in weights.iter().enumerate() {
                let sy = (y as i32 + ki as i32 - radius).clamp(0, h as i32 - 1) as usize;
                let p = &tmp[(sy * w + x) * 4..(sy * w + x) * 4 + 3];
                acc[0] += p[0] * weight;
                acc[1] += p[1] * weight;
                acc[2] += p[2] * weight;
            }
            let o = (y * w + x) * 4;
            buf[o] = acc[0];
            buf[o + 1] = acc[1];
            buf[o + 2] = acc[2];
        }
    }
}

fn to_f32(img: &image::RgbaImage) -> Vec<f32> {
    img.as_raw().iter().map(|&v| v as f32).collect()
}

fn from_f32_sized(buf: &[f32], alpha: &[u8], w: u32, h: u32) -> image::RgbaImage {
    let mut raw = vec![0u8; buf.len()];
    for (i, chunk) in buf.chunks_exact(4).enumerate() {
        let o = i * 4;
        raw[o] = clamp_u8(chunk[0]);
        raw[o + 1] = clamp_u8(chunk[1]);
        raw[o + 2] = clamp_u8(chunk[2]);
        raw[o + 3] = alpha[i];
    }
    image::RgbaImage::from_raw(w.max(1), h.max(1), raw).expect("buffer length matches")
}

fn alpha_of(img: &image::RgbaImage) -> Vec<u8> {
    img.as_raw().chunks_exact(4).map(|p| p[3]).collect()
}

// ---------------------------------------------------------------------------
// individual effects (operate on RGBA buffers, RGB only, alpha untouched)
// ---------------------------------------------------------------------------

fn apply_pixelate(img: &image::RgbaImage, block: u32) -> image::RgbaImage {
    if block <= 1 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let sw = (w / block).max(1);
    let sh = (h / block).max(1);
    let rgb: image::RgbImage = image::imageops::resize(
        &image::DynamicImage::ImageRgba8(img.clone()).to_rgb8(),
        sw,
        sh,
        image::imageops::FilterType::Triangle,
    );
    let big = image::imageops::resize(&rgb, w, h, image::imageops::FilterType::Nearest);
    let mut out = img.clone();
    for (dst, src) in out.pixels_mut().zip(big.pixels()) {
        dst[0] = src[0];
        dst[1] = src[1];
        dst[2] = src[2];
    }
    out
}

fn apply_blur(img: &image::RgbaImage, radius: f64) -> image::RgbaImage {
    if radius <= 0.0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let alpha = alpha_of(img);
    let mut buf = to_f32(img);
    gaussian_rgba(&mut buf, w as usize, h as usize, radius);
    from_f32_sized(&buf, &alpha, w, h)
}

fn apply_chromatic(img: &image::RgbaImage, shift: f64) -> image::RgbaImage {
    if shift <= 0.0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w < 2 || h == 0 {
        return img.clone();
    }
    let mut px = (shift * w as f64 / 1000.0).round() as i64;
    if px < 1 {
        return img.clone();
    }
    px = px.min(w as i64 - 1);
    let px = px as u32;
    let mut out = img.clone();
    for y in 0..h {
        for x in 0..w {
            let r_src = (x + px).min(w - 1);
            let b_src = x.saturating_sub(px);
            let r = img.get_pixel(r_src, y)[0];
            let b = img.get_pixel(b_src, y)[2];
            let p = out.get_pixel_mut(x, y);
            p[0] = r;
            p[2] = b;
        }
    }
    out
}

fn apply_vhs(img: &image::RgbaImage, strength: f64, seed: u64) -> image::RgbaImage {
    if strength <= 0.0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let s = strength.clamp(0.0, 1.0) as f32;
    let alpha = alpha_of(img);
    let mut rng = StdRng::seed_from_u64(seed.wrapping_add(4242));

    // Soften the picture: tape has limited bandwidth.
    let mut base_buf = to_f32(img);
    gaussian_rgba(&mut base_buf, w as usize, h as usize, 0.4 + s as f64 * 1.1);

    // Luma wobble: rows slide sideways a little.
    let amp = w as f64 * 0.0025 * s as f64 * (1.0 + rng.gen::<f64>());
    let offsets: Vec<i32> = (0..h)
        .map(|_| {
            (normal(&mut rng) * amp)
                .round()
                .clamp(-(w as f64) + 1.0, w as f64 - 1.0) as i32
        })
        .collect();
    let mut arr = base_buf.clone();
    if offsets.iter().any(|&o| o != 0) {
        for y in 0..h {
            let off = offsets[y as usize];
            let row = y as usize * w as usize;
            for x in 0..w {
                let sx = (x as i32 + off).clamp(0, w as i32 - 1) as usize;
                let dst = (row + x as usize) * 4;
                let src = (row + sx) * 4;
                arr[dst] = base_buf[src];
                arr[dst + 1] = base_buf[src + 1];
                arr[dst + 2] = base_buf[src + 2];
            }
        }
    }

    // Colour bleed: blur chroma channels and offset them.
    let mut chroma = base_buf;
    gaussian_rgba(&mut chroma, w as usize, h as usize, 1.5 + s as f64 * 2.5);
    let px = ((s * w as f32 * 0.009).round() as u32).max(1).min(w - 1);
    let bleed = 0.35 + 0.4 * s;
    for y in 0..h {
        let row = y as usize * w as usize;
        for x in 0..w {
            let r_src = (x + px).min(w - 1) as usize;
            let b_src = x.saturating_sub(px) as usize;
            let o = (row + x as usize) * 4;
            let r_shift = chroma[(row + r_src) * 4];
            let b_shift = chroma[(row + b_src) * 4 + 2];
            arr[o] = arr[o] * (1.0 - bleed) + r_shift * bleed;
            arr[o + 2] = arr[o + 2] * (1.0 - bleed) + b_shift * bleed;
        }
    }

    // Lift blacks, flatten contrast, cast a slight warm/blue tape tint.
    let contrast = 1.0 - 0.10 * s;
    let lift = 128.0 + 9.0 * s;
    let r_add = 4.0 * s;
    let b_add = 6.0 * s;
    for o in (0..arr.len()).step_by(4) {
        arr[o] = (arr[o] - 128.0) * contrast + lift + r_add;
        arr[o + 1] = (arr[o + 1] - 128.0) * contrast + lift;
        arr[o + 2] = (arr[o + 2] - 128.0) * contrast + lift + b_add;
    }

    // Tape noise.
    let noise_sigma = 26.0 * s as f64;
    for o in (0..arr.len()).step_by(4) {
        let n = (normal(&mut rng) * noise_sigma) as f32;
        arr[o] += n;
        arr[o + 1] += n;
        arr[o + 2] += n;
    }

    // Faint horizontal dropout streaks.
    let streaks = (2.0 + s * 6.0) as usize;
    for _ in 0..streaks {
        let y = rng.gen_range(0..h) as usize;
        let hgt = rng.gen_range(1..3usize).min(h as usize - y);
        let x0 = rng.gen_range(0..(w - w / 8).max(1)) as usize;
        let min_len = w / 12;
        let max_len = (w / 8 + 1).max(w / 3);
        let len = rng.gen_range(min_len.max(1)..=max_len.max(min_len + 1)) as usize;
        let x1 = (x0 + len).min(w as usize);
        for yy in y..y + hgt {
            for x in x0..x1 {
                let o = (yy * w as usize + x) * 4;
                for c in 0..3 {
                    arr[o + c] = (arr[o + c] + 55.0 * s).clamp(0.0, 255.0);
                }
            }
        }
    }

    from_f32_sized(&arr, &alpha, w, h)
}

fn apply_glitch(img: &image::RgbaImage, strength: f64, seed: u64) -> image::RgbaImage {
    if strength <= 0.0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let s = strength.clamp(0.0, 1.0);
    let mut rng = StdRng::seed_from_u64(seed.wrapping_add(99));
    let mut out = img.clone();

    let slice_count = (3.0 + s * 11.0) as usize;
    let max_band = ((h as f64 * (0.03 + 0.08 * s)) as usize).max(2);
    let wu = w as usize;

    for _ in 0..slice_count {
        let y0 = rng.gen_range(0..h as usize);
        let band_h = rng.gen_range(1..=max_band);
        let y1 = (y0 + band_h).min(h as usize);
        let shift = (normal(&mut rng) * w as f64 * 0.10 * s).round() as i64;
        if shift.abs() < 1 {
            continue;
        }
        let band = y1 - y0;
        let mut copy = vec![0u8; band * wu * 4];
        copy.copy_from_slice(&out.as_raw()[y0 * wu * 4..y1 * wu * 4]);
        for yy in 0..band {
            for x in 0..wu {
                // np.roll with positive shift moves content right.
                let sx = ((x as i64 - shift).rem_euclid(wu as i64)) as usize;
                let dst = ((y0 + yy) * wu + x) * 4;
                let src = (yy * wu + sx) * 4;
                for c in 0..3 {
                    out.as_mut()[dst + c] = copy[src + c];
                }
            }
        }
        if rng.gen::<f64>() < 0.55 {
            let cshift = (shift.abs() / 2).max(1);
            let mut copy = vec![0u8; band * wu * 4];
            copy.copy_from_slice(&out.as_raw()[y0 * wu * 4..y1 * wu * 4]);
            for yy in 0..band {
                for x in 0..wu {
                    let sr = ((x as i64 - cshift).rem_euclid(wu as i64)) as usize;
                    let sb = ((x as i64 + cshift).rem_euclid(wu as i64)) as usize;
                    let dst = ((y0 + yy) * wu + x) * 4;
                    out.as_mut()[dst] = copy[(yy * wu + sr) * 4];
                    out.as_mut()[dst + 2] = copy[(yy * wu + sb) * 4 + 2];
                }
            }
        }
    }

    // A couple of thin bright corrupt lines.
    let lines = (1.0 + s * 3.0) as usize;
    for _ in 0..lines {
        let y = rng.gen_range(0..h as usize);
        let row = y * wu;
        for x in 0..wu {
            let o = (row + x) * 4;
            for c in 0..3 {
                let v = out.as_raw()[o + c] as u16 + 45;
                out.as_mut()[o + c] = v.min(255) as u8;
            }
        }
    }
    out
}

fn apply_scanlines(img: &image::RgbaImage, intensity: f64) -> image::RgbaImage {
    if intensity <= 0.0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let s = intensity.clamp(0.0, 1.0);
    let period = (h as f64 / 180.0).max(2.0);
    let mut buf = to_f32(img);
    let alpha = alpha_of(img);
    let boost = 1.0 + 0.10 * s;
    for y in 0..h {
        let wave = 0.5 + 0.5 * (2.0 * std::f64::consts::PI * y as f64 / period).cos();
        let factor = (1.0 - s * 0.72 * wave.powf(1.6)) * boost;
        let f = factor as f32;
        let row = y as usize * w as usize;
        for x in 0..w {
            let o = (row + x as usize) * 4;
            buf[o] *= f;
            buf[o + 1] *= f;
            buf[o + 2] *= f;
        }
    }
    from_f32_sized(&buf, &alpha, w, h)
}

fn apply_vignette(img: &image::RgbaImage, strength: f64) -> image::RgbaImage {
    if strength <= 0.0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let s = strength.clamp(0.0, 1.0);
    let mut buf = to_f32(img);
    let alpha = alpha_of(img);
    let inv_sqrt2 = 1.0 / std::f64::consts::SQRT_2;
    let cx = (w as f64 - 1.0) / 2.0;
    let cy = (h as f64 - 1.0) / 2.0;
    let hx = w as f64 / 2.0;
    let hy = h as f64 / 2.0;
    for y in 0..h {
        let dy = (y as f64 - cy) / hy;
        for x in 0..w {
            let dx = (x as f64 - cx) / hx;
            let r = (dx * dx + dy * dy).sqrt() * inv_sqrt2;
            let falloff = ((r - 0.22) / 0.78).clamp(0.0, 1.0).powf(1.5);
            let factor = (1.0 - s * 0.92 * falloff) as f32;
            let o = ((y * w + x) as usize) * 4;
            buf[o] *= factor;
            buf[o + 1] *= factor;
            buf[o + 2] *= factor;
        }
    }
    from_f32_sized(&buf, &alpha, w, h)
}

fn apply_grain(img: &image::RgbaImage, strength: f64, seed: u64) -> image::RgbaImage {
    if strength <= 0.0 {
        return img.clone();
    }
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return img.clone();
    }
    let s = strength.clamp(0.0, 1.0);
    let sigma = 6.0 + s * 46.0;
    let csigma = sigma * 0.35;
    let cmix = 0.3 + 0.5 * s;
    let mut rng = StdRng::seed_from_u64(seed.wrapping_add(777));
    let mut buf = to_f32(img);
    let alpha = alpha_of(img);
    for o in (0..buf.len()).step_by(4) {
        let luma = normal(&mut rng) * sigma;
        for c in 0..3 {
            let chroma = normal(&mut rng) * csigma;
            buf[o + c] += (luma + chroma * cmix) as f32;
        }
    }
    from_f32_sized(&buf, &alpha, w, h)
}

fn apply_palette(img: &image::RgbaImage, name: &str) -> image::RgbaImage {
    if name.is_empty() || name == "none" {
        return img.clone();
    }
    let mut out = img.clone();
    if name == "sepia" {
        for p in out.pixels_mut() {
            let r = p[0] as f64;
            let g = p[1] as f64;
            let b = p[2] as f64;
            let l1 = (r * 0.393 + g * 0.769 + b * 0.189).clamp(0.0, 255.0);
            let l2 = (r * 0.349 + g * 0.686 + b * 0.168).clamp(0.0, 255.0);
            let l3 = (r * 0.272 + g * 0.534 + b * 0.131).clamp(0.0, 255.0);
            p[0] = l1 as u8;
            p[1] = l2 as u8;
            p[2] = l3 as u8;
        }
        return out;
    }
    let palette = match palette_lut(name) {
        Some(p) => p,
        None => return img.clone(),
    };
    for p in out.pixels_mut() {
        let r = p[0] as i32;
        let g = p[1] as i32;
        let b = p[2] as i32;
        let mut best = palette[0];
        let mut best_d = i32::MAX;
        for color in palette {
            let dr = r - color[0] as i32;
            let dg = g - color[1] as i32;
            let db = b - color[2] as i32;
            let d = dr * dr + dg * dg + db * db;
            if d < best_d {
                best_d = d;
                best = *color;
            }
        }
        p[0] = best[0];
        p[1] = best[1];
        p[2] = best[2];
    }
    out
}

/// Apply the effect chain described by `settings`.
pub fn apply_effects(img: &image::RgbaImage, settings: &EffectSettings) -> image::RgbaImage {
    let cfg = settings;
    let seed = cfg.glitch_seed;
    let mut work = img.clone();

    if cfg.pixelate > 1 {
        work = apply_pixelate(&work, cfg.pixelate);
    }
    if cfg.blur > 0.01 {
        work = apply_blur(&work, cfg.blur);
    }
    if cfg.vhs > 0.005 {
        work = apply_vhs(&work, cfg.vhs, seed);
    }
    if cfg.chromatic > 0.05 {
        work = apply_chromatic(&work, cfg.chromatic);
    }
    if cfg.glitch > 0.005 {
        work = apply_glitch(&work, cfg.glitch, seed);
    }
    if cfg.scanlines > 0.005 {
        work = apply_scanlines(&work, cfg.scanlines);
    }
    if cfg.palette != "none" {
        work = apply_palette(&work, &cfg.palette);
    }
    if cfg.vignette > 0.005 {
        work = apply_vignette(&work, cfg.vignette);
    }
    if cfg.grain > 0.005 {
        work = apply_grain(&work, cfg.grain, seed);
    }
    work
}

/// Load an image (format chosen by extension), apply effects, and save to `dst`.
pub fn apply_effects_file(src: &str, dst: &str, settings: &EffectSettings) -> Result<()> {
    let src_path = std::path::Path::new(src);
    if !src_path.exists() {
        return Err(format!("Source image not found: {src}").into());
    }
    let img = image::open(src_path).map_err(|e| {
        format!("Could not open image '{src}' (unsupported or unreadable format): {e}")
    })?;
    let rgba = img.to_rgba8();
    let out = apply_effects(&rgba, settings);
    let dst_path = std::path::Path::new(dst);
    let ext = dst_path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase());
    let fmt = match ext.as_deref() {
        Some("png") => Some(image::ImageFormat::Png),
        Some("jpg") | Some("jpeg") => Some(image::ImageFormat::Jpeg),
        Some("webp") => Some(image::ImageFormat::WebP),
        Some("bmp") => Some(image::ImageFormat::Bmp),
        Some("tif") | Some("tiff") => Some(image::ImageFormat::Tiff),
        Some("gif") => Some(image::ImageFormat::Gif),
        Some("tga") => Some(image::ImageFormat::Tga),
        Some("ico") => Some(image::ImageFormat::Ico),
        Some(other) => return Err(format!("Unsupported output image format: .{other}").into()),
        None => return Err("Output path needs an image file extension".into()),
    };
    let fmt = fmt.unwrap();
    let save_res = if fmt == image::ImageFormat::Jpeg {
        let rgb = image::DynamicImage::ImageRgba8(out).to_rgb8();
        rgb.save_with_format(dst_path, fmt)
    } else {
        out.save_with_format(dst_path, fmt)
    };
    save_res.map_err(|e| format!("Could not save image to '{dst}': {e}").into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_image(w: u32, h: u32) -> image::RgbaImage {
        let mut img = image::RgbaImage::new(w, h);
        for y in 0..h {
            for x in 0..w {
                let r = ((x * 255) / w.max(1)) as u8;
                let g = ((y * 255) / h.max(1)) as u8;
                let b = (((x + y) * 127) / (w + h).max(1)) as u8;
                let a = if (x + y) % 7 == 0 { 128 } else { 255 };
                img.put_pixel(x, y, image::Rgba([r, g, b, a]));
            }
        }
        img
    }

    #[test]
    fn defaults_and_identity() {
        let d = EffectSettings::default();
        assert!(is_identity(&d));
        assert_eq!(d.glitch_seed, 7);
        assert_eq!(d.palette, "none");
        assert_eq!(builtin_presets().len(), 7);
        assert_eq!(palette_names().len(), 7);

        // JSON keys match the original settings names.
        let v = serde_json::to_value(&d).unwrap();
        for key in [
            "blur",
            "pixelate",
            "scanlines",
            "chromatic",
            "vhs",
            "vignette",
            "grain",
            "glitch",
            "glitch_seed",
            "palette",
        ] {
            assert!(v.get(key).is_some(), "missing key {key}");
        }

        let img = test_image(32, 24);
        let out = apply_effects(&img, &d);
        assert_eq!(img, out);
    }

    #[test]
    fn alpha_is_preserved() {
        let img = test_image(40, 30);
        let mut all = EffectSettings::default();
        all.blur = 2.0;
        all.palette = "pico8".into();
        all.vignette = 0.5;
        let out = apply_effects(&img, &all);
        for (a, b) in img.pixels().zip(out.pixels()) {
            assert_eq!(a[3], b[3]);
        }
    }

    #[test]
    fn each_effect_changes_pixels() {
        let img = test_image(48, 36);
        let cases: Vec<(&str, EffectSettings)> = vec![
            (
                "blur",
                EffectSettings {
                    blur: 3.0,
                    ..Default::default()
                },
            ),
            (
                "pixelate",
                EffectSettings {
                    pixelate: 6,
                    ..Default::default()
                },
            ),
            (
                "scanlines",
                EffectSettings {
                    scanlines: 0.7,
                    ..Default::default()
                },
            ),
            (
                "chromatic",
                EffectSettings {
                    chromatic: 24.0,
                    ..Default::default()
                },
            ),
            (
                "vhs",
                EffectSettings {
                    vhs: 0.8,
                    ..Default::default()
                },
            ),
            (
                "glitch",
                EffectSettings {
                    glitch: 0.65,
                    ..Default::default()
                },
            ),
            (
                "vignette",
                EffectSettings {
                    vignette: 0.7,
                    ..Default::default()
                },
            ),
            (
                "grain",
                EffectSettings {
                    grain: 0.5,
                    ..Default::default()
                },
            ),
            (
                "palette",
                EffectSettings {
                    palette: "gameboy".into(),
                    ..Default::default()
                },
            ),
            (
                "sepia",
                EffectSettings {
                    palette: "sepia".into(),
                    ..Default::default()
                },
            ),
        ];
        for (name, s) in cases {
            let out = apply_effects(&img, &s);
            assert_ne!(img, out, "effect {name} did not change pixels");
        }
    }

    #[test]
    fn glitch_is_deterministic() {
        let img = test_image(64, 48);
        let s = EffectSettings {
            glitch: 0.7,
            vhs: 0.4,
            grain: 0.3,
            glitch_seed: 42,
            ..Default::default()
        };
        let a = apply_effects(&img, &s);
        let b = apply_effects(&img, &s);
        assert_eq!(a, b);

        let s2 = EffectSettings {
            glitch_seed: 43,
            ..s.clone()
        };
        let c = apply_effects(&img, &s2);
        assert_ne!(a, c);
    }

    #[test]
    fn palette_colours_are_in_palette() {
        let img = test_image(32, 32);
        for (name, pal) in [
            ("gameboy", &GAMEBOY[..]),
            ("pico8", &PICO8[..]),
            ("cga", &CGA[..]),
            ("mono", &MONO[..]),
            ("terminal", &TERMINAL[..]),
        ] {
            let s = EffectSettings {
                palette: name.into(),
                ..Default::default()
            };
            let out = apply_effects(&img, &s);
            for p in out.pixels() {
                let c = [p[0], p[1], p[2]];
                assert!(pal.contains(&c), "{name}: {c:?} not in palette");
            }
        }
    }

    #[test]
    fn settings_for_width_scaling() {
        let s = EffectSettings {
            blur: 2.0,
            pixelate: 10,
            chromatic: 6.0,
            ..Default::default()
        };
        let out = settings_for_width(&s, 2000);
        assert!((out.blur - 4.0).abs() < 1e-9);
        assert_eq!(out.pixelate, 20);
        assert_eq!(out.chromatic, 6.0);

        let small = settings_for_width(&s, 100);
        // scale floor is 0.35
        assert!((small.blur - 0.7).abs() < 1e-9);
        assert_eq!(small.pixelate, 4);

        // pixelate <= 1 stays untouched
        let none = EffectSettings {
            pixelate: 1,
            ..Default::default()
        };
        assert_eq!(settings_for_width(&none, 2000).pixelate, 1);
    }
}
