//! ffmpeg / ffprobe discovery and execution with progress reporting.
//!
//! `ffmpeg` is an optional external dependency: every function returns a clear
//! error when it is missing instead of panicking. Tools that need `yt-dlp`
//! use [`find_tool`] as well.

use crate::Result;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Extra directories searched for bundled sidecar binaries next to the app.
fn sidecar_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            dirs.push(dir.to_path_buf());
            // macOS .app bundle: Contents/MacOS/toolbox -> Contents/Resources
            dirs.push(dir.join("../Resources"));
            // Linux/Windows layouts that ship binaries in a bin/ sub folder
            dirs.push(dir.join("bin"));
        }
    }
    dirs
}

/// Locate an executable by name.
///
/// Search order: `TOOLBOX_<NAME>` environment override, the directory of the
/// running executable (sidecars), then `PATH`.
pub fn find_tool(name: &str) -> Option<PathBuf> {
    let env_key = format!("TOOLBOX_{}", name.to_uppercase().replace('-', "_"));
    if let Ok(p) = std::env::var(&env_key) {
        let p = PathBuf::from(p.trim());
        if p.is_file() {
            return Some(p);
        }
    }
    let exe_names: Vec<String> = if cfg!(windows) {
        vec![format!("{name}.exe"), name.to_string()]
    } else {
        vec![name.to_string()]
    };
    for dir in sidecar_dirs() {
        for exe in &exe_names {
            let cand = dir.join(exe);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let paths = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&paths) {
        for exe in &exe_names {
            let cand = dir.join(exe);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

/// True when a usable `ffmpeg` binary can be found.
pub fn have_ffmpeg() -> bool {
    find_tool("ffmpeg").is_some()
}

fn ffmpeg_exe() -> Result<PathBuf> {
    find_tool("ffmpeg").ok_or_else(|| {
        "ffmpeg was not found. Install ffmpeg and make sure it is on your PATH (or set TOOLBOX_FFMPEG)."
            .into()
    })
}

fn ffprobe_exe() -> Result<PathBuf> {
    find_tool("ffprobe").ok_or_else(|| {
        "ffprobe was not found. Install ffmpeg (it usually ships with ffprobe) and make sure it is on your PATH."
            .into()
    })
}

fn run_capture(exe: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Could not run {}: {e}", exe.display()))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(format!(
            "{} failed: {}",
            exe.display(),
            if err.is_empty() {
                format!("exit code {:?}", out.status.code())
            } else {
                err
            }
        )
        .into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Duration of the first audio/video stream in seconds (0 when unknown).
pub fn probe_duration(path: &str) -> Result<f64> {
    let exe = ffprobe_exe()?;
    let out = run_capture(
        &exe,
        &[
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=noprint_wrappers=1:nokey=1",
            path,
        ],
    )?;
    Ok(out.trim().parse::<f64>().unwrap_or(0.0))
}

/// A single stream reported by ffprobe.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct MediaStream {
    pub codec_type: String,
    pub codec_name: String,
    #[serde(default)]
    pub width: u32,
    #[serde(default)]
    pub height: u32,
}

/// Streams contained in a media file.
pub fn probe_streams(path: &str) -> Result<Vec<MediaStream>> {
    let exe = ffprobe_exe()?;
    let out = run_capture(
        &exe,
        &[
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,codec_name,width,height",
            "-of",
            "json",
            path,
        ],
    )?;
    #[derive(Deserialize)]
    struct Wrapper {
        #[serde(default)]
        streams: Vec<MediaStream>,
    }
    let parsed: Wrapper = serde_json::from_str(&out)?;
    Ok(parsed.streams)
}

/// Run ffmpeg with *args* (the binary and common quiet flags are added here).
///
/// When `duration` and `progress` are both provided, ffmpeg's `-progress`
/// output is parsed and the callback receives fractions from 0 to 1.
pub fn run_ffmpeg(
    args: &[String],
    duration: Option<f64>,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    let exe = ffmpeg_exe()?;
    let report = progress.is_some() && duration.unwrap_or(0.0) > 0.0;
    let mut cmd = Command::new(&exe);
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    if report {
        cmd.args(["-progress", "pipe:1", "-nostats"]);
    }
    cmd.args(args);
    cmd.stdin(Stdio::null());
    cmd.stdout(if report { Stdio::piped() } else { Stdio::null() });
    cmd.stderr(Stdio::piped());
    let mut child = cmd
        .spawn()
        .map_err(|e| format!("Could not start ffmpeg: {e}"))?;

    // Drain stderr on a helper thread so a full pipe can never deadlock ffmpeg.
    let mut stderr = child.stderr.take().expect("stderr is piped");
    let err_handle = std::thread::spawn(move || {
        let mut text = String::new();
        let _ = stderr.read_to_string(&mut text);
        text
    });

    if report {
        let total = duration.unwrap_or(0.0);
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            let mut last_pct = -1i32;
            for line in reader.lines().map_while(|l| l.ok()) {
                let value = line
                    .strip_prefix("out_time_us=")
                    .or_else(|| line.strip_prefix("out_time_ms="));
                if let Some(raw) = value {
                    if let Ok(us) = raw.trim().parse::<i64>() {
                        let frac = (us as f64 / 1_000_000.0 / total).clamp(0.0, 1.0);
                        let pct = (frac * 100.0) as i32;
                        if pct != last_pct {
                            last_pct = pct;
                            if let Some(cb) = progress.as_mut() {
                                cb(frac, "Working...");
                            }
                        }
                    }
                }
            }
        }
    }

    let status = child.wait()?;
    let err_text = err_handle.join().unwrap_or_default();
    if !status.success() {
        let tail: Vec<&str> = err_text
            .lines()
            .filter(|l| !l.trim().is_empty())
            .rev()
            .take(6)
            .collect();
        let detail = if tail.is_empty() {
            format!("ffmpeg exited with status {:?}", status.code())
        } else {
            tail.into_iter().rev().collect::<Vec<_>>().join("\n")
        };
        return Err(detail.into());
    }
    if let Some(cb) = progress {
        cb(1.0, "Done");
    }
    Ok(())
}

/// Encoding arguments for an audio output format at a quality tier.
pub fn nice_audio_codec(target: &str, quality: &str) -> Vec<String> {
    let bitrate = match quality {
        "high" => "320k",
        "small" => "128k",
        _ => "192k",
    };
    let q = match quality {
        "high" => "6",
        "small" => "2",
        _ => "4",
    };
    let pairs: Vec<&str> = match target {
        "mp3" => vec!["-c:a", "libmp3lame", "-b:a", bitrate],
        "wav" => vec!["-c:a", "pcm_s16le"],
        "flac" => vec!["-c:a", "flac", "-compression_level", "5"],
        "ogg" => vec!["-c:a", "libvorbis", "-q:a", q],
        "opus" => vec!["-c:a", "libopus", "-b:a", bitrate],
        "m4a" | "aac" => vec!["-c:a", "aac", "-b:a", bitrate],
        "wma" => vec!["-c:a", "wmav2", "-b:a", bitrate],
        "aiff" => vec!["-c:a", "pcm_s16be"],
        _ => vec!["-c:a", "aac", "-b:a", bitrate],
    };
    pairs.into_iter().map(String::from).collect()
}

/// Encoding arguments for a video output format at a quality tier.
pub fn nice_video_codec(target: &str, quality: &str) -> Vec<String> {
    let crf = match quality {
        "high" => "18",
        "small" => "28",
        _ => "23",
    };
    let abr = match quality {
        "high" => "256k",
        "small" => "128k",
        _ => "192k",
    };
    let pairs: Vec<&str> = match target {
        "mp4" => vec![
            "-c:v", "libx264", "-preset", "medium", "-crf", crf, "-c:a", "aac", "-b:a", abr,
            "-movflags", "+faststart",
        ],
        "webm" => vec![
            "-c:v", "libvpx-vp9", "-crf", crf, "-b:v", "0", "-row-mt", "1", "-c:a", "libopus",
            "-b:a", abr,
        ],
        "mkv" => vec!["-c:v", "libx264", "-preset", "medium", "-crf", crf, "-c:a", "aac", "-b:a", abr],
        "mov" => vec![
            "-c:v", "libx264", "-preset", "medium", "-crf", crf, "-pix_fmt", "yuv420p", "-c:a",
            "aac", "-b:a", abr,
        ],
        "avi" => vec!["-c:v", "mpeg4", "-q:v", "4", "-c:a", "libmp3lame", "-b:a", abr],
        _ => vec!["-c:v", "libx264", "-crf", crf, "-c:a", "aac", "-b:a", abr],
    };
    pairs.into_iter().map(String::from).collect()
}

/// Replace characters that are awkward in file names, keeping Unicode letters.
pub fn safe_stem(name: &str) -> String {
    let base = Path::new(name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(name);
    let mut out = String::with_capacity(base.len());
    for ch in base.chars() {
        let ok = ch.is_alphanumeric() || "-. ()[]&,+_".contains(ch);
        out.push(if ok { ch } else { '_' });
    }
    let trimmed = out.trim().to_string();
    if trimmed.is_empty() {
        "file".to_string()
    } else {
        trimmed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_stem_keeps_unicode_and_brackets() {
        assert_eq!(safe_stem("/tmp/My Video (1) [final].mp4"), "My Video (1) [final]");
        assert_eq!(safe_stem("a:b*c?.png"), "a_b_c_");
        assert_eq!(safe_stem(""), "file");
        assert_eq!(safe_stem(".hidden"), ".hidden");
        assert_eq!(safe_stem("héllo wörld.png"), "héllo wörld");
    }

    #[test]
    fn codec_args_are_sensible() {
        assert!(nice_audio_codec("mp3", "high").contains(&"320k".to_string()));
        assert!(nice_video_codec("mp4", "small").contains(&"28".to_string()));
        assert_eq!(nice_video_codec("avi", "balanced")[1], "mpeg4");
    }

    #[test]
    fn reports_missing_ffmpeg_gracefully() {
        // If ffmpeg is installed this simply succeeds; otherwise it must be a
        // readable error rather than a panic.
        if have_ffmpeg() {
            assert!(probe_duration("/nonexistent/file.mp4").is_err());
        } else {
            let err = ffmpeg_exe().unwrap_err().to_string();
            assert!(err.to_lowercase().contains("ffmpeg"));
        }
    }
}
