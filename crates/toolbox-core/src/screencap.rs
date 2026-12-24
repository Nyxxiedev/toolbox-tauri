//! Cross-platform screenshot capture with multi-fallback CLI backends.
//!
//! Tries installed screenshot utilities in turn, writing to a unique temp PNG
//! and returning its bytes. When nothing works, the error lists every attempt
//! and why it failed so the user knows what to install / allow.

use crate::ffmpeg::find_tool;
use crate::Result;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const PNG_MAGIC: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
const ATTEMPT_TIMEOUT: Duration = Duration::from_secs(20);

/// Unique temporary file path for a capture.
fn temp_png_path() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!(
        "toolbox-shot-{}-{}-{}.png",
        std::process::id(),
        nanos,
        seq
    ))
}

/// One candidate capture command.
struct Attempt {
    name: &'static str,
    program: String,
    args: Vec<String>,
}

#[cfg(target_os = "linux")]
fn build_attempts(out: &Path) -> Vec<Attempt> {
    let p = out.to_string_lossy().into_owned();
    let mk = |name: &'static str, program: &str, args: &[&str]| Attempt {
        name,
        program: program.to_string(),
        args: args.iter().map(|s| s.to_string()).collect(),
    };
    vec![
        mk("gnome-screenshot", "gnome-screenshot", &["-f", &p]),
        mk("grim", "grim", &[&p]),
        mk("spectacle", "spectacle", &["-b", "-n", "-o", &p]),
        mk("spectacle", "spectacle", &["-b", "-n", "-f", "-o", &p]),
        mk("scrot", "scrot", &["-o", &p]),
        mk("maim", "maim", &[&p]),
        mk("import", "import", &["-window", "root", &p]),
    ]
}

#[cfg(target_os = "macos")]
fn build_attempts(out: &Path) -> Vec<Attempt> {
    let p = out.to_string_lossy().into_owned();
    vec![Attempt {
        name: "screencapture",
        program: "screencapture".to_string(),
        args: vec!["-x".to_string(), p],
    }]
}

#[cfg(target_os = "windows")]
fn build_attempts(out: &Path) -> Vec<Attempt> {
    let escaped = out.to_string_lossy().replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; \
         $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; \
         $bmp=New-Object System.Drawing.Bitmap $b.Width,$b.Height; \
         $g=[System.Drawing.Graphics]::FromImage($bmp); \
         $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); \
         $bmp.Save('{escaped}',[System.Drawing.Imaging.ImageFormat]::Png); \
         $g.Dispose(); $bmp.Dispose()"
    );
    vec![Attempt {
        name: "powershell",
        program: "powershell".to_string(),
        args: vec![
            "-NoProfile".to_string(),
            "-NonInteractive".to_string(),
            "-Command".to_string(),
            script,
        ],
    }]
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn build_attempts(_out: &Path) -> Vec<Attempt> {
    Vec::new()
}

/// Run a command with a wall-clock timeout, capturing the tail of stderr.
fn run_with_timeout(program: &Path, args: &[String], timeout: Duration) -> std::result::Result<(), String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("could not start: {e}"))?;

    let mut stderr = child.stderr.take();
    let err_handle = std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(s) = stderr.as_mut() {
            let _ = s.read_to_string(&mut text);
        }
        text
    });

    let deadline = Instant::now() + timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = err_handle.join();
                    return Err(format!("timed out after {}s", timeout.as_secs()));
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = err_handle.join();
                return Err(format!("could not wait for process: {e}"));
            }
        }
    };
    let stderr_text = err_handle.join().unwrap_or_default();
    if status.success() {
        Ok(())
    } else {
        let last = stderr_text
            .lines()
            .rev()
            .map(str::trim)
            .find(|l| !l.is_empty());
        Err(match last {
            Some(line) => line.to_string(),
            None => format!("exited with status {:?}", status.code()),
        })
    }
}

/// Accept raw PNG bytes, or transcode another image format to PNG.
fn ensure_png(bytes: Vec<u8>) -> std::result::Result<Vec<u8>, String> {
    if bytes.starts_with(&PNG_MAGIC) {
        return Ok(bytes);
    }
    if bytes.is_empty() {
        return Err("produced an empty file".to_string());
    }
    let img = image::load_from_memory(&bytes)
        .map_err(|e| format!("output was not a readable image: {e}"))?;
    let rgba = img.to_rgba8();
    let mut out = Vec::new();
    let encoder = image::codecs::png::PngEncoder::new(&mut out);
    image::ImageEncoder::write_image(
        encoder,
        rgba.as_raw(),
        rgba.width(),
        rgba.height(),
        image::ExtendedColorType::Rgba8,
    )
    .map_err(|e| format!("could not encode PNG: {e}"))?;
    Ok(out)
}

fn load_capture(out: &Path) -> std::result::Result<Vec<u8>, String> {
    let meta = std::fs::metadata(out).map_err(|_| "did not produce a file".to_string())?;
    if !meta.is_file() || meta.len() == 0 {
        return Err("produced an empty file".to_string());
    }
    let bytes = std::fs::read(out).map_err(|e| format!("could not read capture: {e}"))?;
    ensure_png(bytes)
}

/// Capture the primary screen as PNG bytes.
pub fn capture_screen_png() -> Result<Vec<u8>> {
    let out = temp_png_path();
    let attempts = build_attempts(&out);
    let mut errors: Vec<String> = Vec::new();

    for attempt in &attempts {
        let _ = std::fs::remove_file(&out);
        let exe = match find_tool(&attempt.program) {
            Some(p) => p,
            None => {
                errors.push(format!("{}: not installed", attempt.name));
                continue;
            }
        };
        match run_with_timeout(&exe, &attempt.args, ATTEMPT_TIMEOUT) {
            Ok(()) => match load_capture(&out) {
                Ok(bytes) => {
                    let _ = std::fs::remove_file(&out);
                    return Ok(bytes);
                }
                Err(detail) => errors.push(format!("{}: {detail}", attempt.name)),
            },
            Err(detail) => errors.push(format!("{}: {detail}", attempt.name)),
        }
    }
    let _ = std::fs::remove_file(&out);

    let detail = if errors.is_empty() {
        "no screenshot tool available".to_string()
    } else {
        errors.join("; ")
    };
    Err(format!(
        "Could not capture the screen. On Linux make sure a screenshot helper is installed \
         (gnome-screenshot, grim, spectacle, scrot, maim or ImageMagick's import) and that \
         screen capture is allowed for this session. Attempts: {detail}"
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_paths_are_unique_png_files() {
        let a = temp_png_path();
        let b = temp_png_path();
        assert_ne!(a, b);
        assert_eq!(a.extension().and_then(|e| e.to_str()), Some("png"));
        assert!(a.starts_with(std::env::temp_dir()));
    }

    #[test]
    fn ensure_png_accepts_png_and_rejects_garbage() {
        let mut png = PNG_MAGIC.to_vec();
        png.extend_from_slice(b"rest-of-file");
        assert_eq!(ensure_png(png.clone()).unwrap(), png);
        assert!(ensure_png(Vec::new()).is_err());
        assert!(ensure_png(b"definitely not an image".to_vec()).is_err());
    }

    #[test]
    fn ensure_png_transcodes_other_formats() {
        // Build a tiny RGB image and encode it as BMP, then verify conversion.
        let img = image::RgbImage::from_pixel(2, 2, image::Rgb([200, 30, 40]));
        let mut bmp = Vec::new();
        let mut cursor = std::io::Cursor::new(&mut bmp);
        image::DynamicImage::ImageRgb8(img)
            .write_to(&mut cursor, image::ImageFormat::Bmp)
            .unwrap();
        let converted = ensure_png(bmp).unwrap();
        assert!(converted.starts_with(&PNG_MAGIC));
    }

    #[test]
    fn capture_returns_png_or_descriptive_error() {
        match capture_screen_png() {
            Ok(bytes) => {
                assert!(bytes.len() > 8);
                assert_eq!(&bytes[..8], &PNG_MAGIC);
            }
            Err(e) => {
                let msg = e.to_string();
                assert!(msg.contains("Could not capture the screen"), "unexpected: {msg}");
                assert!(msg.contains("Attempts:") || msg.contains("no screenshot tool"), "unexpected: {msg}");
            }
        }
    }
}
