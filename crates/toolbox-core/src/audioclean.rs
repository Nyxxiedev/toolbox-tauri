//! Audio clean-up: noise reduction and loudness normalising via ffmpeg.
//!
//! Ported from `toolbox/tools/audioclean.py`.

use crate::ffmpeg::{probe_duration, run_ffmpeg};
use crate::Result;
use serde::{Deserialize, Serialize};

/// Settings for [`clean_audio`] / [`build_cleanup_filter`].
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct CleanSettings {
    pub normalise: bool,
    pub target_lufs: f64,
    pub denoise: bool,
    pub strength: String,
}

impl Default for CleanSettings {
    fn default() -> Self {
        Self {
            normalise: true,
            target_lufs: -14.0,
            denoise: true,
            strength: "medium".to_string(),
        }
    }
}

/// Denoise strength key -> (label, nr, nf).
pub fn denoise_strengths() -> Vec<(String, String, u32, i32)> {
    vec![
        ("light".to_string(), "Light".to_string(), 6, -35),
        ("medium".to_string(), "Medium".to_string(), 12, -40),
        ("strong".to_string(), "Strong".to_string(), 20, -45),
    ]
}

fn denoise_params(strength: &str) -> (u32, i32) {
    match strength {
        "light" => (6, -35),
        "strong" => (20, -45),
        _ => (12, -40),
    }
}

/// Loudness targets offered in the UI: `(LUFS value, label)`.
pub fn normalise_targets() -> Vec<(f64, String)> {
    vec![
        (-14.0, "Streaming / general (-14 LUFS)".to_string()),
        (-16.0, "Podcast / voice (-16 LUFS)".to_string()),
        (-23.0, "Broadcast (EBU R128, -23 LUFS)".to_string()),
    ]
}

fn format_g(value: f64) -> String {
    if value.is_finite() && value.fract() == 0.0 {
        format!("{}", value as i64)
    } else {
        format!("{value}")
    }
}

/// Return the ffmpeg `-af` chain for the selected steps (empty if none).
pub fn build_cleanup_filter(settings: &CleanSettings) -> String {
    let mut parts: Vec<String> = Vec::new();
    if settings.denoise {
        let (nr, nf) = denoise_params(&settings.strength);
        parts.push(format!("afftdn=nr={nr}:nf={nf}"));
    }
    if settings.normalise {
        parts.push(format!(
            "loudnorm=I={}:TP=-1.5:LRA=11",
            format_g(settings.target_lufs)
        ));
    }
    parts.join(",")
}

fn output_codec(ext: &str) -> Option<&'static [&'static str]> {
    match ext {
        "wav" => Some(&["-c:a", "pcm_s16le"]),
        "mp3" => Some(&["-c:a", "libmp3lame", "-b:a", "192k"]),
        "flac" => Some(&["-c:a", "flac"]),
        "ogg" => Some(&["-c:a", "libvorbis", "-q:a", "5"]),
        _ => None,
    }
}

/// Clean up *src* and write *dst*.
pub fn clean_audio(
    src: &str,
    dst: &str,
    settings: &CleanSettings,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    let ext = std::path::Path::new(dst)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let codec = output_codec(&ext)
        .ok_or_else(|| format!("Unsupported output format: .{ext}"))?;
    let flt = build_cleanup_filter(settings);
    if flt.is_empty() {
        return Err("Enable at least one clean-up step".into());
    }
    if !std::path::Path::new(src).is_file() {
        return Err(format!("Input file not found: {src}").into());
    }
    if let Some(parent) = std::path::Path::new(dst).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let duration = probe_duration(src)?;
    let mut args: Vec<String> = vec![
        "-i".into(),
        src.into(),
        "-vn".into(),
        "-af".into(),
        flt,
    ];
    if settings.normalise {
        // loudnorm works internally at 192 kHz; bring it back to a normal rate.
        args.push("-ar".into());
        args.push("48000".into());
    }
    args.extend(codec.iter().map(|s| s.to_string()));
    args.push(dst.to_string());
    let mut report = |f: f64, m: &str| {
        if let Some(cb) = progress.as_mut() {
            cb(f, m);
        }
    };
    run_ffmpeg(&args, Some(duration), Some(&mut report))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ffmpeg;

    #[test]
    fn defaults_match_original() {
        let s = CleanSettings::default();
        assert!(s.normalise);
        assert!(s.denoise);
        assert_eq!(s.target_lufs, -14.0);
        assert_eq!(s.strength, "medium");
    }

    #[test]
    fn filter_builder_covers_all_steps() {
        let s = CleanSettings::default();
        assert_eq!(
            build_cleanup_filter(&s),
            "afftdn=nr=12:nf=-40,loudnorm=I=-14:TP=-1.5:LRA=11"
        );
        let light = CleanSettings {
            denoise: true,
            strength: "light".into(),
            normalise: false,
            ..Default::default()
        };
        assert_eq!(build_cleanup_filter(&light), "afftdn=nr=6:nf=-35");
        let only_norm = CleanSettings {
            denoise: false,
            target_lufs: -23.0,
            normalise: true,
            ..Default::default()
        };
        assert_eq!(
            build_cleanup_filter(&only_norm),
            "loudnorm=I=-23:TP=-1.5:LRA=11"
        );
        let none = CleanSettings {
            denoise: false,
            normalise: false,
            ..Default::default()
        };
        assert_eq!(build_cleanup_filter(&none), "");
    }

    #[test]
    fn targets_and_strengths_listed() {
        let t = normalise_targets();
        assert_eq!(t.len(), 3);
        assert_eq!(t[0].0, -14.0);
        assert_eq!(denoise_strengths().len(), 3);
    }

    #[test]
    fn rejects_nothing_enabled_or_bad_ext() {
        let none = CleanSettings {
            normalise: false,
            denoise: false,
            ..Default::default()
        };
        let err = clean_audio("x.wav", "y.wav", &none, None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("at least one"), "{err}");
        let err = clean_audio("x.wav", "y.txt", &CleanSettings::default(), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Unsupported output format"), "{err}");
    }

    #[test]
    fn cleans_tone() {
        if !ffmpeg::have_ffmpeg() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let src = tmp.path().join("tone.wav");
        let args = vec![
            "-f".to_string(),
            "lavfi".to_string(),
            "-i".to_string(),
            "sine=frequency=440:duration=1".to_string(),
            src.to_string_lossy().to_string(),
        ];
        ffmpeg::run_ffmpeg(&args, None, None).unwrap();
        let dst = tmp.path().join("clean.mp3");
        let settings = CleanSettings::default();
        let mut seen = None;
        clean_audio(
            &src.to_string_lossy(),
            &dst.to_string_lossy(),
            &settings,
            Some(&mut |f, _| seen = Some(f)),
        )
        .unwrap();
        assert!(dst.metadata().unwrap().len() > 0);

        let dst_wav = tmp.path().join("clean.wav");
        clean_audio(
            &src.to_string_lossy(),
            &dst_wav.to_string_lossy(),
            &CleanSettings {
                denoise: false,
                normalise: true,
                target_lufs: -16.0,
                strength: "medium".into(),
            },
            None,
        )
        .unwrap();
        assert!(dst_wav.metadata().unwrap().len() > 0);
    }
}
