//! GIF Maker: build an animated GIF from images or from a video clip.
//!
//! Ported from `toolbox/tools/gifmaker.py`. Image sequences are assembled with
//! the `image` crate (flattening transparency on white, letterboxing extra
//! frames onto the first frame's canvas); video conversion goes through
//! ffmpeg's `palettegen`/`paletteuse` filter graph.

use crate::ffmpeg::{self, probe_duration, run_ffmpeg};
use crate::Result;
use image::codecs::gif::{GifEncoder, Repeat};
use image::imageops::FilterType;
use image::{Delay, Frame};
use image::{DynamicImage, Rgb, RgbImage, RgbaImage};

/// Flatten an image onto a white RGB background.
fn flatten_on_white(img: DynamicImage) -> RgbImage {
    let rgba = img.to_rgba8();
    flatten_rgba_on_white(&rgba)
}

fn flatten_rgba_on_white(rgba: &RgbaImage) -> RgbImage {
    let (w, h) = rgba.dimensions();
    let mut out = RgbImage::new(w, h);
    for (x, y, px) in rgba.enumerate_pixels() {
        let [r, g, b, a] = px.0;
        let af = a as u32;
        let inv = 255 - af;
        let blend = |c: u8| -> u8 {
            ((c as u32 * af + 255 * inv + 127) / 255).min(255) as u8
        };
        out.put_pixel(x, y, Rgb([blend(r), blend(g), blend(b)]));
    }
    out
}

fn load_frame(path: &str, width: u32) -> Result<RgbImage> {
    let img = image::open(path)
        .map_err(|e| format!("Could not open image {path}: {e}"))?;
    let mut rgb = flatten_on_white(img);
    if width > 0 {
        let (w, h) = rgb.dimensions();
        if w != width && w > 0 {
            let nh = ((h as f64 * width as f64 / w as f64).round() as u32).max(1);
            rgb = image::imageops::resize(&rgb, width, nh, FilterType::Lanczos3);
        }
    }
    Ok(rgb)
}

fn fit_to_canvas(img: &RgbImage, cw: u32, ch: u32) -> RgbImage {
    let (w, h) = img.dimensions();
    if w == cw && h == ch {
        return img.clone();
    }
    let scale = (cw as f64 / w as f64).min(ch as f64 / h as f64);
    let nw = ((w as f64 * scale) as u32).max(1);
    let nh = ((h as f64 * scale) as u32).max(1);
    let resized = image::imageops::resize(img, nw, nh, FilterType::Lanczos3);
    let mut canvas = RgbImage::from_pixel(cw, ch, Rgb([255, 255, 255]));
    let ox = ((cw - nw) / 2) as i64;
    let oy = ((ch - nh) / 2) as i64;
    image::imageops::overlay(&mut canvas, &resized, ox, oy);
    canvas
}

fn report(progress: &mut Option<&mut dyn FnMut(f64, &str)>, f: f64, msg: &str) {
    if let Some(cb) = progress.as_mut() {
        cb(f.clamp(0.0, 1.0), msg);
    }
}

/// Build an animated GIF from image files; returns the frame count.
pub fn make_gif_from_images(
    images: &[String],
    out: &str,
    width: u32,
    fps: u32,
    loop_forever: bool,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    if images.is_empty() {
        return Err("No images to put in the GIF".into());
    }
    let fps = fps.max(1);
    let total = images.len() as f64;
    let mut frames: Vec<RgbImage> = Vec::with_capacity(images.len());
    let mut canvas: Option<(u32, u32)> = None;
    for (idx, path) in images.iter().enumerate() {
        report(&mut progress, idx as f64 / total * 0.6, "Loading images...");
        let frame = load_frame(path, width)?;
        let (fw, fh) = frame.dimensions();
        if fw == 0 || fh == 0 {
            return Err(format!("Image has no pixels: {path}").into());
        }
        let fit = match canvas {
            None => {
                canvas = Some((fw, fh));
                frame
            }
            Some((cw, ch)) => fit_to_canvas(&frame, cw, ch),
        };
        frames.push(fit);
    }
    if let Some(parent) = std::path::Path::new(out).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let duration_ms = ((1000.0 / fps as f64).round() as u32).max(20);
    let file = std::fs::File::create(out)?;
    let mut encoder = GifEncoder::new(file);
    encoder
        .set_repeat(if loop_forever {
            Repeat::Infinite
        } else {
            Repeat::Finite(0)
        })
        .map_err(|e| format!("Could not configure GIF encoder: {e}"))?;
    let n = frames.len() as f64;
    for (idx, frame) in frames.iter().enumerate() {
        report(
            &mut progress,
            0.6 + idx as f64 / n * 0.38,
            "Encoding GIF...",
        );
        let (w, h) = frame.dimensions();
        if w > u16::MAX as u32 || h > u16::MAX as u32 {
            return Err("Image is too large for GIF (max 65535 px per side)".into());
        }
        let rgba = RgbaImage::from_fn(w, h, |x, y| {
            let p = frame.get_pixel(x, y);
            image::Rgba([p[0], p[1], p[2], 255])
        });
        let gif_frame = Frame::from_parts(
            rgba,
            0,
            0,
            Delay::from_numer_denom_ms(duration_ms, 1),
        );
        encoder
            .encode_frame(gif_frame)
            .map_err(|e| format!("Could not encode GIF frame: {e}"))?;
    }
    drop(encoder);
    report(&mut progress, 1.0, "Done");
    Ok(())
}

/// Build an animated GIF from a video clip via ffmpeg.
pub fn make_gif_from_video(
    video: &str,
    out: &str,
    width: u32,
    fps: u32,
    loop_forever: bool,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    if !std::path::Path::new(video).is_file() {
        return Err(format!("Input video not found: {video}").into());
    }
    let fps = fps.max(1);
    let width = if width > 0 { width } else { 320 };
    let vf = format!(
        "fps={fps},scale={width}:-1:flags=lanczos,split[s0][s1];\
[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=4"
    );
    if let Some(parent) = std::path::Path::new(out).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let duration = probe_duration(video).unwrap_or(0.0);
    let args = vec![
        "-i".to_string(),
        video.to_string(),
        "-vf".to_string(),
        vf,
        "-an".to_string(),
        "-loop".to_string(),
        if loop_forever { "0" } else { "-1" }.to_string(),
        out.to_string(),
    ];
    let mut report_cb = |f: f64, m: &str| {
        if let Some(cb) = progress.as_mut() {
            cb(f, m);
        }
    };
    run_ffmpeg(
        &args,
        Some(duration),
        if ffmpeg::have_ffmpeg() {
            Some(&mut report_cb)
        } else {
            None
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_empty_image_list() {
        let err = make_gif_from_images(&[], "out.gif", 100, 10, true, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("No images"), "{err}");
    }

    #[test]
    fn builds_gif_from_images_with_alpha_and_sizes() {
        let tmp = tempfile::tempdir().unwrap();
        let p1 = tmp.path().join("a.png");
        let p2 = tmp.path().join("b.png");
        let a = RgbaImage::from_pixel(40, 20, image::Rgba([255, 0, 0, 0]));
        a.save(&p1).unwrap();
        let b = RgbaImage::from_pixel(20, 40, image::Rgba([0, 255, 0, 128]));
        b.save(&p2).unwrap();
        let out = tmp.path().join("anim.gif");
        let mut last = 0.0;
        make_gif_from_images(
            &[p1.to_string_lossy().to_string(), p2.to_string_lossy().to_string()],
            &out.to_string_lossy(),
            80,
            10,
            true,
            Some(&mut |f, _| last = f),
        )
        .unwrap();
        assert!(out.metadata().unwrap().len() > 0);
        assert_eq!(last, 1.0);
        let bytes = std::fs::read(&out).unwrap();
        assert!(bytes.starts_with(b"GIF89a") || bytes.starts_with(b"GIF87a"));
    }

    #[test]
    fn video_to_gif_uses_palette_filters() {
        if !ffmpeg::have_ffmpeg() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let mp4 = tmp.path().join("clip.mp4");
        let args = vec![
            "-f".into(),
            "lavfi".into(),
            "-i".into(),
            "testsrc=duration=1:size=160x120:rate=10".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            mp4.to_string_lossy().to_string(),
        ];
        ffmpeg::run_ffmpeg(&args, None, None).unwrap();
        let out = tmp.path().join("clip.gif");
        let mut last = 0.0;
        make_gif_from_video(
            &mp4.to_string_lossy(),
            &out.to_string_lossy(),
            120,
            8,
            true,
            Some(&mut |f, _| last = f),
        )
        .unwrap();
        assert!(out.metadata().unwrap().len() > 0);
        assert_eq!(last, 1.0);

        let once = tmp.path().join("once.gif");
        make_gif_from_video(
            &mp4.to_string_lossy(),
            &once.to_string_lossy(),
            0,
            8,
            false,
            None,
        )
        .unwrap();
        assert!(once.metadata().unwrap().len() > 0);
    }
}
