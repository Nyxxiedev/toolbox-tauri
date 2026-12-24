//! YouTube → MP4 / MP3 via `yt-dlp` (and `ffmpeg` for merging/extraction).
//!
//! Everything shells out to the external `yt-dlp` binary; nothing here needs a
//! running GUI. Errors include the tail of `yt-dlp`'s output so users can see
//! what went wrong (private video, missing ffmpeg, bad URL, …).

use crate::ffmpeg::{find_tool, have_ffmpeg};
use crate::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

/// Information fetched from a video page via `yt-dlp -J`.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
pub struct VideoInfo {
    pub id: String,
    pub title: String,
    pub uploader: String,
    pub duration: f64,
    pub thumbnail: String,
    pub view_count: u64,
    pub webpage_url: String,
}

/// Locate the `yt-dlp` executable (env override, sidecar dirs, then `PATH`).
pub fn find_ytdlp() -> Option<PathBuf> {
    find_tool("yt-dlp")
}

fn ytdlp_exe() -> Result<PathBuf> {
    find_ytdlp().ok_or_else(|| {
        "yt-dlp was not found. Install yt-dlp and make sure it is on your PATH (or set TOOLBOX_YT_DLP)."
            .into()
    })
}

fn validate_url(url: &str) -> Result<&str> {
    let trimmed = url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(trimmed)
    } else {
        Err(format!(
            "Invalid URL: expected a link starting with http:// or https://, got {:?}",
            url
        )
        .into())
    }
}

fn tail_of(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].join("\n")
}

/// Fetch metadata for a video URL.
pub fn info(url: &str) -> Result<VideoInfo> {
    let url = validate_url(url)?;
    let exe = ytdlp_exe()?;
    let out = Command::new(&exe)
        .args(["-J", "--no-playlist", "--no-warnings", "--", url])
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("Could not start yt-dlp ({}): {e}", exe.display()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        let stdout = String::from_utf8_lossy(&out.stdout);
        let detail = tail_of(&stderr, 6);
        let detail = if detail.is_empty() {
            tail_of(&stdout, 6)
        } else {
            detail
        };
        return Err(format!(
            "yt-dlp could not read video info{}",
            if detail.is_empty() {
                format!(" (exit status {:?})", out.status.code())
            } else {
                format!(":\n{detail}")
            }
        )
        .into());
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    parse_video_info(&stdout)
}

fn parse_video_info(json: &str) -> Result<VideoInfo> {
    #[derive(Deserialize, Default)]
    struct Raw {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        uploader: Option<String>,
        #[serde(default)]
        channel: Option<String>,
        #[serde(default)]
        duration: Option<f64>,
        #[serde(default)]
        thumbnail: Option<String>,
        #[serde(default)]
        view_count: Option<u64>,
        #[serde(default)]
        webpage_url: Option<String>,
        #[serde(default)]
        original_url: Option<String>,
    }
    let raw: Raw = serde_json::from_str(json)
        .map_err(|e| format!("yt-dlp returned unreadable video info: {e}"))?;
    if raw.id.as_deref().unwrap_or("").is_empty() && raw.title.is_none() {
        return Err("yt-dlp returned no video information for this URL".into());
    }
    Ok(VideoInfo {
        id: raw.id.unwrap_or_default(),
        title: raw.title.unwrap_or_default(),
        uploader: raw
            .uploader
            .filter(|s| !s.is_empty())
            .or(raw.channel)
            .unwrap_or_default(),
        duration: raw.duration.unwrap_or(0.0),
        thumbnail: raw.thumbnail.unwrap_or_default(),
        view_count: raw.view_count.unwrap_or(0),
        webpage_url: raw
            .webpage_url
            .filter(|s| !s.is_empty())
            .or(raw.original_url)
            .unwrap_or_default(),
    })
}

/// yt-dlp `-f` selector for an MP4 video at a quality tier.
fn video_format_selector(quality: &str) -> String {
    match quality {
        "1080" | "720" | "480" | "360" => {
            let h = quality;
            format!(
                "bv*[height<={h}][ext=mp4]+ba[ext=m4a]/b[height<={h}][ext=mp4]/best[height<={h}]"
            )
        }
        // "best" and anything unrecognised
        _ => "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/best".to_string(),
    }
}

/// yt-dlp `--audio-quality` value for an MP3 bitrate tier.
fn audio_quality_arg(quality: &str) -> String {
    match quality {
        "best" | "" => "0".to_string(),
        "320" | "192" | "128" | "256" | "96" | "64" => format!("{quality}K"),
        other => match other.parse::<u32>() {
            Ok(n) if n > 0 => format!("{}K", n.min(320)),
            _ => "0".to_string(),
        },
    }
}

/// Build the yt-dlp argument list for a download (without the output path/URL).
fn build_args(mode: &str, quality: &str, template: &str, url: &str) -> Result<Vec<String>> {
    let mut args: Vec<String> = Vec::new();
    args.extend(
        [
            "--no-playlist",
            "--newline",
            "--no-warnings",
            "--progress",
            "--no-simulate",
            "--print",
            "after_move:filepath",
            "-o",
            template,
        ]
        .iter()
        .map(|s| s.to_string()),
    );
    match mode {
        "mp4" => {
            if !have_ffmpeg() {
                return Err(
                    "ffmpeg was not found. MP4 downloads need ffmpeg to merge video and audio; install ffmpeg and make sure it is on your PATH (or set TOOLBOX_FFMPEG)."
                        .into(),
                );
            }
            args.push("-f".to_string());
            args.push(video_format_selector(quality));
            args.push("--merge-output-format".to_string());
            args.push("mp4".to_string());
        }
        "mp3" => {
            if !have_ffmpeg() {
                return Err(
                    "ffmpeg was not found. MP3 extraction needs ffmpeg; install ffmpeg and make sure it is on your PATH (or set TOOLBOX_FFMPEG)."
                        .into(),
                );
            }
            args.extend(
                ["-x", "--audio-format", "mp3", "--audio-quality"]
                    .iter()
                    .map(|s| s.to_string()),
            );
            args.push(audio_quality_arg(quality));
        }
        other => {
            return Err(format!(
                "Unsupported download mode {:?}: expected \"mp4\" or \"mp3\"",
                other
            )
            .into());
        }
    }
    args.push("--".to_string());
    args.push(url.to_string());
    Ok(args)
}

fn download_percent_re() -> &'static Regex {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"\[download\]\s+(\d{1,3}(?:\.\d+)?)%").expect("valid regex"))
}

fn is_postprocess_line(line: &str) -> bool {
    line.starts_with("[Merger]")
        || line.starts_with("[ExtractAudio]")
        || line.starts_with("[ffmpeg]")
        || line.starts_with("[VideoConvertor]")
        || line.starts_with("[VideoRemuxer]")
        || line.starts_with("[FixupM3u8]")
        || line.starts_with("[EmbedThumbnail]")
        || line.starts_with("[Metadata]")
}

fn postprocess_message(line: &str) -> &'static str {
    if line.starts_with("[ExtractAudio]") || line.starts_with("[ffmpeg]") {
        "Extracting audio..."
    } else if line.starts_with("[Merger]") {
        "Merging audio and video..."
    } else {
        "Finalising file..."
    }
}

/// Newest file in *dir* modified at or after *since*, if any.
fn newest_file_since(dir: &Path, since: SystemTime) -> Option<PathBuf> {
    let mut best: Option<(SystemTime, PathBuf)> = None;
    for entry in std::fs::read_dir(dir).ok()? {
        let entry = match entry {
            Ok(e) => e,
            Err(_) => continue,
        };
        let path = entry.path();
        let meta = match entry.metadata() {
            Ok(m) if m.is_file() => m,
            _ => continue,
        };
        let modified = match meta.modified() {
            Ok(t) => t,
            Err(_) => continue,
        };
        // Allow a small slack for coarse filesystem timestamps.
        if modified + Duration::from_secs(2) < since {
            continue;
        }
        if best.as_ref().map_or(true, |(t, _)| modified >= *t) {
            best = Some((modified, path));
        }
    }
    best.map(|(_, p)| p)
}

/// Download a video as MP4 or MP3 into *out_dir*.
///
/// * `mode` is `"mp4"` or `"mp3"`.
/// * `quality` for MP4 is `"best"`, `"1080"`, `"720"`, `"480"`, `"360"`;
///   for MP3 it is `"best"`, `"320"`, `"192"`, `"256"`, `"128"`, …
/// * Returns the path of the finished file.
pub fn download(
    url: &str,
    mode: &str,
    quality: &str,
    out_dir: &str,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<String> {
    let url = validate_url(url)?;
    let mode = mode.trim().to_ascii_lowercase();
    if out_dir.trim().is_empty() {
        return Err("No output folder was given".into());
    }
    std::fs::create_dir_all(out_dir)
        .map_err(|e| format!("Could not create output folder {out_dir:?}: {e}"))?;
    let template = Path::new(out_dir)
        .join("%(title)s [%(id)s].%(ext)s")
        .to_string_lossy()
        .into_owned();
    let args = build_args(&mode, quality, &template, url)?;
    let exe = ytdlp_exe()?;

    let started = SystemTime::now();
    let mut child = Command::new(&exe)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Could not start yt-dlp ({}): {e}", exe.display()))?;

    let (tx, rx) = mpsc::channel::<String>();
    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let tx_out = tx.clone();
    let out_handle = std::thread::spawn(move || {
        if let Some(pipe) = stdout {
            for line in BufReader::new(pipe).lines().map_while(|l| l.ok()) {
                let _ = tx_out.send(line);
            }
        }
    });
    let err_handle = std::thread::spawn(move || {
        if let Some(pipe) = stderr {
            for line in BufReader::new(pipe).lines().map_while(|l| l.ok()) {
                let _ = tx.send(line);
            }
        }
    });

    let mut tail: VecDeque<String> = VecDeque::with_capacity(24);
    let mut filepath: Option<PathBuf> = None;
    let mut last_post_pct: i32 = -1;
    let mut last_pct: i32 = -1;

    for line in rx {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            if tail.len() == 24 {
                tail.pop_front();
            }
            tail.push_back(trimmed.to_string());
        }
        if let Some(caps) = download_percent_re().captures(trimmed) {
            if let Some(pct) = caps.get(1).and_then(|m| m.as_str().parse::<f64>().ok()) {
                let frac = (pct.clamp(0.0, 100.0) / 100.0) * 0.9;
                let bucket = (frac * 100.0) as i32;
                if bucket != last_pct {
                    last_pct = bucket;
                    if let Some(cb) = progress.as_mut() {
                        cb(frac, &format!("Downloading... {:.0}%", pct));
                    }
                }
            }
            continue;
        }
        if trimmed.starts_with("[download] Destination:") {
            if let Some(cb) = progress.as_mut() {
                cb(0.0, "Starting download...");
            }
            continue;
        }
        if is_postprocess_line(trimmed) {
            let bucket = 92 + (tail.len() as i32 % 5);
            if bucket != last_post_pct {
                last_post_pct = bucket;
                if let Some(cb) = progress.as_mut() {
                    cb(0.9 + (bucket - 90) as f64 / 100.0, postprocess_message(trimmed));
                }
            }
            continue;
        }
        // `--print after_move:filepath` emits the final path on its own line.
        if !trimmed.starts_with('[') && !trimmed.starts_with("ERROR") {
            let cand = Path::new(trimmed);
            if cand.is_file() {
                filepath = Some(cand.to_path_buf());
            }
        }
    }

    let status = child.wait()?;
    let _ = out_handle.join();
    let _ = err_handle.join();

    if !status.success() {
        let detail = tail.iter().rev().take(8).rev().cloned().collect::<Vec<_>>().join("\n");
        return Err(format!(
            "yt-dlp failed{}",
            if detail.is_empty() {
                format!(" (exit status {:?})", status.code())
            } else {
                format!(":\n{detail}")
            }
        )
        .into());
    }

    let found = filepath
        .filter(|p| p.is_file())
        .or_else(|| newest_file_since(Path::new(out_dir), started));
    match found {
        Some(p) => {
            if let Some(cb) = progress.as_mut() {
                cb(1.0, "Done");
            }
            Ok(p.to_string_lossy().into_owned())
        }
        None => {
            let detail = tail.iter().rev().take(6).rev().cloned().collect::<Vec<_>>().join("\n");
            Err(format!(
                "yt-dlp finished but the output file could not be located in {out_dir:?}{}",
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(":\n{detail}")
                }
            )
            .into())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_non_http_urls_without_spawning() {
        for bad in ["", "not a url", "ftp://example.com/v", "file:///etc/passwd", "javascript:alert(1)"] {
            let err = info(bad).unwrap_err().to_string();
            assert!(err.contains("Invalid URL"), "unexpected error: {err}");
            let err = download(bad, "mp4", "best", "/tmp", None).unwrap_err().to_string();
            assert!(err.contains("Invalid URL"), "unexpected error: {err}");
        }
    }

    #[test]
    fn rejects_unknown_mode() {
        let err = download("https://example.com/v", "avi", "best", "/tmp/toolbox-test", None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Unsupported download mode"), "unexpected error: {err}");
    }

    #[test]
    fn format_selectors_match_quality() {
        assert_eq!(
            video_format_selector("best"),
            "bv*[ext=mp4]+ba[ext=m4a]/b[ext=mp4]/best"
        );
        assert!(video_format_selector("720").contains("height<=720"));
        assert!(video_format_selector("1080").contains("+ba[ext=m4a]/b[height<=1080]"));
        assert_eq!(video_format_selector("weird"), video_format_selector("best"));
    }

    #[test]
    fn audio_quality_mapping() {
        assert_eq!(audio_quality_arg("best"), "0");
        assert_eq!(audio_quality_arg("320"), "320K");
        assert_eq!(audio_quality_arg("192"), "192K");
        assert_eq!(audio_quality_arg("128"), "128K");
        assert_eq!(audio_quality_arg(""), "0");
        assert_eq!(audio_quality_arg("192k"), "0");
    }

    #[test]
    fn parses_video_info_json() {
        let json = r#"{
            "id": "dQw4w9WgXcQ",
            "title": "Test Video",
            "uploader": null,
            "channel": "Some Channel",
            "duration": 212.5,
            "thumbnail": "https://i.ytimg.com/vi/x/hq.jpg",
            "view_count": 123456,
            "webpage_url": "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
        }"#;
        let v = parse_video_info(json).unwrap();
        assert_eq!(v.id, "dQw4w9WgXcQ");
        assert_eq!(v.title, "Test Video");
        assert_eq!(v.uploader, "Some Channel");
        assert!((v.duration - 212.5).abs() < 1e-9);
        assert_eq!(v.view_count, 123456);
        assert_eq!(v.webpage_url, "https://www.youtube.com/watch?v=dQw4w9WgXcQ");
    }

    #[test]
    fn parses_download_percent_lines() {
        let re = download_percent_re();
        let c = re.captures("[download]  42.3% of 12.34MiB at 1.20MiB/s ETA 00:10").unwrap();
        assert_eq!(&c[1], "42.3");
        assert!(re.captures("[download] 100% of 1.00MiB").is_some());
        assert!(re.captures("[Merger] Merging formats into \"x.mp4\"").is_none());
    }

    #[test]
    fn parse_video_info_rejects_garbage() {
        assert!(parse_video_info("not json").is_err());
    }
}
