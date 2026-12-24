//! Voice Changer: offline voice effects applied to audio/video recordings.
//!
//! Ported from `toolbox/tools/voice.py`. The live-microphone (PipeWire) path
//! is intentionally not part of the pure-logic crate.

use crate::ffmpeg::{self, probe_duration, run_ffmpeg};
use crate::Result;
use serde::{Deserialize, Serialize};

/// Effect parameters for the offline voice changer.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct VoiceSettings {
    pub pitch: f64,
    pub echo: f64,
    pub robot: f64,
    pub robot_freq: f64,
}

impl Default for VoiceSettings {
    fn default() -> Self {
        Self {
            pitch: 0.0,
            echo: 0.0,
            robot: 0.0,
            robot_freq: 50.0,
        }
    }
}

/// Alias kept for callers that refer to a named preset's value set.
pub type VoicePreset = VoiceSettings;

fn preset(pitch: f64, echo: f64, robot: f64, robot_freq: f64) -> VoiceSettings {
    VoiceSettings {
        pitch,
        echo,
        robot,
        robot_freq,
    }
}

/// The six original presets, in their original order.
pub fn voice_presets() -> Vec<(String, VoiceSettings)> {
    vec![
        ("Robot".to_string(), preset(-2.0, 0.2, 0.85, 55.0)),
        ("Deep".to_string(), preset(-4.0, 0.12, 0.0, 50.0)),
        ("High".to_string(), preset(4.0, 0.0, 0.0, 50.0)),
        ("Chipmunk".to_string(), preset(8.0, 0.0, 0.0, 50.0)),
        ("Echo chamber".to_string(), preset(-1.0, 0.7, 0.0, 50.0)),
        ("Monster".to_string(), preset(-7.0, 0.3, 0.35, 38.0)),
    ]
}

/// Alias for [`voice_presets`].
pub fn presets() -> Vec<(String, VoicePreset)> {
    voice_presets()
}

/// Build the ffmpeg `-af` chain for the given settings (empty when neutral).
pub fn voice_filter(settings: &VoiceSettings) -> String {
    let mut filters: Vec<String> = Vec::new();
    if settings.pitch.abs() > 0.01 {
        let factor = 2.0f64.powf(settings.pitch / 12.0);
        filters.push(format!("rubberband=pitch={factor:.5}"));
    }
    if settings.robot > 0.02 {
        let depth = (settings.robot * 0.95).clamp(0.05, 1.0);
        let freq = settings.robot_freq.clamp(10.0, 400.0);
        filters.push(format!("tremolo=f={freq:.1}:d={depth:.3}"));
    }
    if settings.echo > 0.02 {
        let decay = 0.15 + settings.echo * 0.65;
        filters.push(format!(
            "aecho=0.8:0.9:180|360:{decay:.3}|{:.3}",
            decay * 0.55
        ));
    }
    filters.join(",")
}

fn output_codec(ext: &str) -> Option<&'static [&'static str]> {
    match ext {
        "wav" => Some(&["-c:a", "pcm_s16le"]),
        "mp3" => Some(&["-c:a", "libmp3lame", "-b:a", "192k"]),
        "ogg" => Some(&["-c:a", "libvorbis", "-q:a", "5"]),
        "flac" => Some(&["-c:a", "flac"]),
        "m4a" => Some(&["-c:a", "aac", "-b:a", "192k"]),
        _ => None,
    }
}

/// Apply the voice effect to *src* and write *dst*.
pub fn convert_voice(
    src: &str,
    dst: &str,
    settings: &VoiceSettings,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    let ext = std::path::Path::new(dst)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let codec = output_codec(&ext)
        .ok_or_else(|| format!("Unsupported output format: .{ext}"))?;
    if !std::path::Path::new(src).is_file() {
        return Err(format!("Input file not found: {src}").into());
    }
    if let Some(parent) = std::path::Path::new(dst).parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let flt = voice_filter(settings);
    let duration = probe_duration(src)?;
    let mut args: Vec<String> = vec!["-i".into(), src.into(), "-vn".into()];
    if !flt.is_empty() {
        args.push("-af".into());
        args.push(flt);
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

/// Convenience helper: true when ffmpeg is available.
pub fn available() -> bool {
    ffmpeg::have_ffmpeg()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_neutral() {
        let s = VoiceSettings::default();
        assert_eq!(s.pitch, 0.0);
        assert_eq!(s.echo, 0.0);
        assert_eq!(s.robot, 0.0);
        assert_eq!(s.robot_freq, 50.0);
        assert!(voice_filter(&s).is_empty());
    }

    #[test]
    fn presets_cover_original_six() {
        let names: Vec<String> = voice_presets().into_iter().map(|(n, _)| n).collect();
        assert_eq!(
            names,
            vec!["Robot", "Deep", "High", "Chipmunk", "Echo chamber", "Monster"]
        );
        assert_eq!(presets().len(), 6);
    }

    #[test]
    fn filter_chain_matches_original() {
        let robot = voice_presets()[0].1.clone();
        let f = voice_filter(&robot);
        assert!(f.contains("rubberband=pitch="), "{f}");
        assert!(f.contains("tremolo=f=55.0:d=0.807"), "{f}");
        assert!(f.contains("aecho=0.8:0.9:180|360:0.280|0.154"), "{f}");

        let high = preset(4.0, 0.0, 0.0, 50.0);
        let f = voice_filter(&high);
        assert!(f.starts_with("rubberband=pitch="));
        assert!(!f.contains("tremolo"));
        assert!(!f.contains("aecho"));
    }

    #[test]
    fn unsupported_extension_is_rejected() {
        let err = convert_voice("nope.wav", "out.txt", &VoiceSettings::default(), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Unsupported output format"), "{err}");
    }

    fn make_tone(dir: &std::path::Path) -> Option<String> {
        if !ffmpeg::have_ffmpeg() {
            return None;
        }
        let wav = dir.join("tone.wav");
        let args = vec![
            "-f".to_string(),
            "lavfi".to_string(),
            "-i".to_string(),
            "sine=frequency=440:duration=1".to_string(),
            wav.to_string_lossy().to_string(),
        ];
        run_ffmpeg(&args, None, None).ok()?;
        Some(wav.to_string_lossy().to_string())
    }

    #[test]
    fn converts_tone_with_preset() {
        let tmp = tempfile::tempdir().unwrap();
        let src = match make_tone(tmp.path()) {
            Some(p) => p,
            None => return,
        };
        let dst = tmp.path().join("out.mp3");
        let dst_s = dst.to_string_lossy().to_string();
        let settings = voice_presets()[0].1.clone();
        let mut seen = None;
        convert_voice(
            &src,
            &dst_s,
            &settings,
            Some(&mut |f, _m| seen = Some(f)),
        )
        .unwrap();
        assert!(dst.metadata().unwrap().len() > 0);
        assert_eq!(seen, Some(1.0));

        let wav_dst = tmp.path().join("out.wav");
        convert_voice(
            &src,
            &wav_dst.to_string_lossy(),
            &VoiceSettings::default(),
            None,
        )
        .unwrap();
        assert!(wav_dst.metadata().unwrap().len() > 0);
    }
}
