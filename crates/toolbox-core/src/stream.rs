//! Stream Setup: turn a saved setup into a launch plan (OBS + Python helper
//! script + extra apps) and execute it detached.
//!
//! Ported from the data-driven parts of `toolbox/tools/stream.py`. Window
//! snapshot / Helium-tab capture and repositioning are intentionally left to
//! the frontend/platform layer; they are not part of the pure-logic crate.

use crate::ffmpeg::find_tool;
use crate::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// One extra application launched by a setup.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct AppEntry {
    pub name: String,
    pub command: String,
    pub args: String,
}

/// A saved stream setup (launch configuration).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamSetup {
    pub name: String,
    pub obs_profile: String,
    pub obs_collection: String,
    pub obs_scene: String,
    pub start_streaming: bool,
    pub start_recording: bool,
    pub obs_extra_args: String,
    pub python_script: String,
    pub python_args: String,
    pub apps: Vec<AppEntry>,
    /// Whether to launch OBS at all (mirrors the original `obs` flag).
    pub enabled: bool,
}

impl Default for StreamSetup {
    fn default() -> Self {
        Self {
            name: String::new(),
            obs_profile: String::new(),
            obs_collection: String::new(),
            obs_scene: String::new(),
            start_streaming: false,
            start_recording: false,
            obs_extra_args: String::new(),
            python_script: String::new(),
            python_args: String::new(),
            apps: Vec::new(),
            enabled: true,
        }
    }
}

/// A fresh setup with the given display name (equivalent to the original
/// `default_setup`).
pub fn default_setup(name: &str) -> StreamSetup {
    StreamSetup {
        name: name.to_string(),
        ..Default::default()
    }
}

/// Trim fields and drop incomplete app entries (mirrors `normalise_setup`).
pub fn normalise_setup(mut setup: StreamSetup) -> StreamSetup {
    setup.name = setup.name.trim().to_string();
    if setup.name.is_empty() {
        setup.name = "Untitled setup".to_string();
    }
    setup.obs_profile = setup.obs_profile.trim().to_string();
    setup.obs_collection = setup.obs_collection.trim().to_string();
    setup.obs_scene = setup.obs_scene.trim().to_string();
    setup.obs_extra_args = setup.obs_extra_args.trim().to_string();
    setup.python_script = setup.python_script.trim().to_string();
    setup.python_args = setup.python_args.trim().to_string();
    let apps = std::mem::take(&mut setup.apps);
    setup.apps = apps
        .into_iter()
        .filter_map(|mut app| {
            app.command = app.command.trim().to_string();
            app.name = app.name.trim().to_string();
            app.args = app.args.trim().to_string();
            if app.command.is_empty() {
                None
            } else {
                Some(app)
            }
        })
        .collect();
    setup
}

/// Split a command line into words like POSIX `shlex.split`, but never
/// fails: an unterminated quote simply ends the final word.
pub fn split_words(input: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    let mut in_word = false;
    let mut quote: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            } else if ch == '\\' && q == '"' {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            } else {
                current.push(ch);
            }
            in_word = true;
        } else if ch == '\'' || ch == '"' {
            quote = Some(ch);
            in_word = true;
        } else if ch == '\\' {
            if let Some(next) = chars.next() {
                current.push(next);
                in_word = true;
            }
        } else if ch.is_whitespace() {
            if in_word {
                words.push(std::mem::take(&mut current));
                in_word = false;
            }
        } else {
            current.push(ch);
            in_word = true;
        }
    }
    if in_word || !current.is_empty() {
        words.push(current);
    }
    words
}

fn expand_tilde(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest).to_string_lossy().to_string();
        }
    } else if path == "~" {
        if let Some(home) = dirs::home_dir() {
            return home.to_string_lossy().to_string();
        }
    }
    path.to_string()
}

/// Platform-specific OBS config directory (`obs-studio/`).
pub fn obs_config_dir() -> Option<PathBuf> {
    if cfg!(target_os = "windows") {
        if let Ok(appdata) = std::env::var("APPDATA") {
            if !appdata.trim().is_empty() {
                return Some(PathBuf::from(appdata).join("obs-studio"));
            }
        }
        return dirs::data_dir().map(|d| d.join("obs-studio"));
    }
    if cfg!(target_os = "macos") {
        return dirs::home_dir().map(|h| h.join("Library/Application Support/obs-studio"));
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.trim().is_empty() {
            return Some(PathBuf::from(xdg).join("obs-studio"));
        }
    }
    dirs::home_dir().map(|h| h.join(".config/obs-studio"))
}

/// Return the argv prefix that starts OBS, or `None` when it is not installed.
pub fn find_obs_command() -> Option<Vec<String>> {
    if cfg!(target_os = "windows") {
        for name in ["obs64", "obs"] {
            if let Some(p) = find_tool(name) {
                return Some(vec![p.to_string_lossy().to_string()]);
            }
        }
        for env_key in ["ProgramFiles", "ProgramFiles(x86)"] {
            if let Ok(base) = std::env::var(env_key) {
                let cand = Path::new(&base)
                    .join("obs-studio")
                    .join("bin")
                    .join("64bit")
                    .join("obs64.exe");
                if cand.is_file() {
                    return Some(vec![cand.to_string_lossy().to_string()]);
                }
            }
        }
        for cand in [
            "C:\\Program Files\\obs-studio\\bin\\64bit\\obs64.exe",
            "C:\\Program Files (x86)\\obs-studio\\bin\\64bit\\obs64.exe",
        ] {
            if Path::new(cand).is_file() {
                return Some(vec![cand.to_string()]);
            }
        }
        return None;
    }
    if cfg!(target_os = "macos") {
        let app = "/Applications/OBS.app/Contents/MacOS/OBS";
        if Path::new(app).is_file() {
            return Some(vec![app.to_string()]);
        }
    }
    if let Some(p) = find_tool("obs") {
        return Some(vec![p.to_string_lossy().to_string()]);
    }
    if let Some(flatpak) = find_tool("flatpak") {
        let ok = Command::new(&flatpak)
            .args(["info", "com.obsproject.Studio"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false);
        if ok {
            return Some(vec![
                flatpak.to_string_lossy().to_string(),
                "run".to_string(),
                "com.obsproject.Studio".to_string(),
            ]);
        }
    }
    None
}

fn basic_dir() -> Option<PathBuf> {
    obs_config_dir().map(|d| d.join("basic"))
}

/// Sorted OBS profile names.
pub fn obs_profiles() -> Vec<String> {
    let Some(dir) = basic_dir().map(|b| b.join("profiles")) else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut names: Vec<String> = read
        .filter_map(|e| e.ok())
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
        .collect();
    names.sort();
    names
}

fn scene_collection_files() -> Vec<(String, PathBuf)> {
    let Some(dir) = basic_dir().map(|b| b.join("scenes")) else {
        return Vec::new();
    };
    let Ok(read) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = read
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("json"))
        .collect();
    files.sort();
    files
        .into_iter()
        .map(|path| {
            let stem = path
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let name = std::fs::read_to_string(&path)
                .ok()
                .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                .and_then(|v| v.get("name").and_then(|n| n.as_str()).map(|s| s.to_string()))
                .filter(|n| !n.trim().is_empty())
                .unwrap_or(stem);
            (name, path)
        })
        .collect()
}

/// Sorted display names of scene collections.
pub fn obs_collections() -> Vec<String> {
    let mut names: Vec<String> = scene_collection_files()
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names.dedup();
    names
}

/// Scenes belonging to a scene collection (accepts either the collection's
/// display name or its JSON file path).
pub fn obs_scenes(collection: &str) -> Vec<String> {
    let trimmed = collection.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let path = {
        let direct = Path::new(trimmed);
        if direct.is_file() {
            Some(direct.to_path_buf())
        } else {
            scene_collection_files()
                .into_iter()
                .find(|(name, path)| {
                    name == trimmed
                        || path.file_stem().and_then(|s| s.to_str()) == Some(trimmed)
                })
                .map(|(_, path)| path)
        }
    };
    let Some(path) = path else {
        return Vec::new();
    };
    let Ok(text) = std::fs::read_to_string(&path) else {
        return Vec::new();
    };
    let Ok(data) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let mut scenes: Vec<String> = Vec::new();
    if let Some(sources) = data.get("sources").and_then(|s| s.as_array()) {
        for source in sources {
            if source.get("id").and_then(|v| v.as_str()) == Some("scene") {
                if let Some(name) = source.get("name").and_then(|v| v.as_str()) {
                    if !name.is_empty() {
                        scenes.push(name.to_string());
                    }
                }
            }
        }
    }
    if scenes.is_empty() {
        if let Some(order) = data.get("scene_order").and_then(|v| v.as_array()) {
            for item in order {
                if let Some(name) = item.get("name").and_then(|v| v.as_str()) {
                    if !name.is_empty() {
                        scenes.push(name.to_string());
                    }
                }
            }
        }
    }
    scenes
}

/// OBS command-line flags for the selected profile/collection/scene and
/// start actions.
pub fn build_obs_args(setup: &StreamSetup) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    if !setup.obs_profile.trim().is_empty() {
        args.push("--profile".into());
        args.push(setup.obs_profile.trim().to_string());
    }
    if !setup.obs_collection.trim().is_empty() {
        args.push("--collection".into());
        args.push(setup.obs_collection.trim().to_string());
    }
    if !setup.obs_scene.trim().is_empty() {
        args.push("--scene".into());
        args.push(setup.obs_scene.trim().to_string());
    }
    if setup.start_streaming {
        args.push("--startstreaming".into());
    }
    if setup.start_recording {
        args.push("--startrecording".into());
    }
    let extra = setup.obs_extra_args.trim();
    if !extra.is_empty() {
        args.extend(split_words(extra));
    }
    args
}

/// One launch step in a plan.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PlanStep {
    pub label: String,
    pub program: String,
    pub args: Vec<String>,
}

fn python_program() -> String {
    if cfg!(target_os = "windows") {
        if find_tool("py").is_some() || find_tool("python").is_some() {
            "py".to_string()
        } else {
            "python".to_string()
        }
    } else if find_tool("python3").is_some() || find_tool("python").is_some() {
        "python3".to_string()
    } else {
        "python".to_string()
    }
}

/// Turn a setup into an ordered list of launch steps (OBS, Python script, apps).
pub fn build_plan(setup: &StreamSetup) -> Vec<PlanStep> {
    let mut plan: Vec<PlanStep> = Vec::new();
    if setup.enabled {
        let (program, mut args) = match find_obs_command() {
            Some(prefix) => {
                let mut it = prefix.into_iter();
                let program = it.next().unwrap_or_default();
                (program, it.collect::<Vec<String>>())
            }
            None => (String::new(), Vec::new()),
        };
        args.extend(build_obs_args(setup));
        plan.push(PlanStep {
            label: "OBS".to_string(),
            program,
            args,
        });
    }
    let script = setup.python_script.trim();
    if !script.is_empty() {
        let script = expand_tilde(script);
        let mut args = vec![script];
        args.extend(split_words(&setup.python_args));
        plan.push(PlanStep {
            label: "Python script".to_string(),
            program: python_program(),
            args,
        });
    }
    for app in &setup.apps {
        let command = app.command.trim();
        if command.is_empty() {
            continue;
        }
        let mut parts = split_words(command);
        if parts.is_empty() {
            continue;
        }
        parts[0] = expand_tilde(&parts[0]);
        let program = parts.remove(0);
        let mut args = parts;
        args.extend(split_words(&app.args));
        let label = if app.name.trim().is_empty() {
            command.to_string()
        } else {
            app.name.trim().to_string()
        };
        plan.push(PlanStep {
            label,
            program,
            args,
        });
    }
    plan
}

/// Result of attempting to launch one plan step.
#[derive(Clone, Debug, Serialize)]
pub struct StepResult {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

fn resolve_program(program: &str) -> std::result::Result<PathBuf, String> {
    if program.is_empty() {
        return Err("empty command".to_string());
    }
    if program.contains('/') || program.contains('\\') {
        let path = PathBuf::from(program);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!("not found: {program}"));
    }
    find_tool(program).ok_or_else(|| format!("command not found on PATH: {program}"))
}

/// Launch each plan step detached (does not wait for any process).
pub fn execute_plan(
    steps: &[PlanStep],
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Vec<StepResult> {
    let mut results: Vec<StepResult> = Vec::with_capacity(steps.len());
    let total = steps.len().max(1);
    for (idx, step) in steps.iter().enumerate() {
        let outcome: std::result::Result<(), String> = (|| {
            if step.program.is_empty() {
                if step.label == "OBS" {
                    return Err(
                        "OBS not found (looked for 'obs' and the Flatpak). Install OBS or add it to PATH."
                            .to_string(),
                    );
                }
                return Err("empty command".to_string());
            }
            let exe = resolve_program(&step.program)?;
            let mut cmd = Command::new(&exe);
            cmd.args(&step.args)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            if step.label == "Python script" {
                if let Some(script) = step.args.first() {
                    if let Some(parent) = Path::new(script).parent() {
                        if parent.is_dir() {
                            cmd.current_dir(parent);
                        }
                    }
                }
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                cmd.process_group(0);
            }
            cmd.spawn().map(|_child| ()).map_err(|e| e.to_string())
        })();
        let (ok, detail) = match outcome {
            Ok(()) => {
                let mut line = step.program.clone();
                for a in &step.args {
                    if !line.is_empty() {
                        line.push(' ');
                    }
                    line.push_str(a);
                }
                (true, format!("→ {line}"))
            }
            Err(e) => (false, format!("✗ {}: {e}", step.label)),
        };
        if let Some(cb) = progress.as_mut() {
            cb(
                ((idx + 1) as f64 / total as f64).clamp(0.0, 1.0),
                &detail,
            );
        }
        results.push(StepResult {
            label: step.label.clone(),
            ok,
            detail,
        });
    }
    results
}

/// Convenience helper kept for symmetry with other modules.
pub fn available() -> bool {
    find_obs_command().is_some()
}

/// Dummy use of `Result` alias so the module's error convention matches the
/// rest of the crate.
pub fn noop_check() -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_normalisation() {
        let s = StreamSetup::default();
        assert!(s.enabled);
        assert!(!s.start_streaming);
        assert!(!s.start_recording);
        assert!(s.apps.is_empty());
        assert_eq!(s.obs_profile, "");

        let from_json: StreamSetup = serde_json::from_str(r#"{"name":"  Gaming  "}"#).unwrap();
        assert_eq!(from_json.name, "  Gaming  ");
        assert!(from_json.enabled);
        assert_eq!(from_json.apps.len(), 0);

        let mut setup = StreamSetup::default();
        setup.name = "  ".into();
        setup.obs_scene = " Main ".into();
        setup.apps = vec![
            AppEntry {
                name: "Spotify".into(),
                command: " spotify ".into(),
                args: " --x ".into(),
            },
            AppEntry {
                name: "Empty".into(),
                command: "   ".into(),
                args: String::new(),
            },
        ];
        let n = normalise_setup(setup);
        assert_eq!(n.name, "Untitled setup");
        assert_eq!(n.obs_scene, "Main");
        assert_eq!(n.apps.len(), 1);
        assert_eq!(n.apps[0].command, "spotify");
        assert_eq!(n.apps[0].args, "--x");

        assert_eq!(default_setup("Gaming").name, "Gaming");
    }

    #[test]
    fn word_splitting_handles_quotes() {
        assert_eq!(
            split_words("a 'b c' \"d e\" f\\ g"),
            vec!["a", "b c", "d e", "f g"]
        );
        assert_eq!(split_words("  "), Vec::<String>::new());
        assert_eq!(split_words("'unterminated"), vec!["unterminated"]);
    }

    #[test]
    fn obs_args_follow_original() {
        let setup = StreamSetup {
            obs_profile: "Work".into(),
            obs_collection: "Stream".into(),
            obs_scene: "Intro".into(),
            start_streaming: true,
            start_recording: true,
            obs_extra_args: "--minimize-to-tray --foo 'bar baz'".into(),
            ..Default::default()
        };
        let args = build_obs_args(&setup);
        assert_eq!(
            args,
            vec![
                "--profile",
                "Work",
                "--collection",
                "Stream",
                "--scene",
                "Intro",
                "--startstreaming",
                "--startrecording",
                "--minimize-to-tray",
                "--foo",
                "bar baz"
            ]
        );
        let empty = build_obs_args(&StreamSetup::default());
        assert!(empty.is_empty());
    }

    #[test]
    fn plan_includes_obs_script_and_apps() {
        let setup = StreamSetup {
            enabled: true,
            python_script: "/tmp/helper.py".into(),
            python_args: "--flag 'a b'".into(),
            apps: vec![AppEntry {
                name: "Echo".into(),
                command: "echo".into(),
                args: "hello there".into(),
            }],
            ..Default::default()
        };
        let plan = build_plan(&setup);
        assert_eq!(plan.len(), 3);
        assert_eq!(plan[0].label, "OBS");
        assert_eq!(plan[1].label, "Python script");
        assert_eq!(plan[1].args[0], "/tmp/helper.py");
        assert_eq!(plan[1].args[1], "--flag");
        assert_eq!(plan[1].args[2], "a b");
        assert_eq!(plan[2].label, "Echo");
        assert_eq!(plan[2].program, "echo");
        assert_eq!(plan[2].args, vec!["hello", "there"]);

        let no_obs = StreamSetup {
            enabled: false,
            python_script: String::new(),
            apps: vec![],
            ..Default::default()
        };
        assert!(build_plan(&no_obs).is_empty());
    }

    #[test]
    fn execute_plan_runs_harmless_commands() {
        if !cfg!(unix) {
            return;
        }
        let steps = vec![
            PlanStep {
                label: "echo".into(),
                program: "echo".into(),
                args: vec!["hello".into()],
            },
            PlanStep {
                label: "true".into(),
                program: "true".into(),
                args: vec![],
            },
            PlanStep {
                label: "missing".into(),
                program: "definitely-not-a-real-command-xyz".into(),
                args: vec![],
            },
            PlanStep {
                label: "OBS".into(),
                program: String::new(),
                args: vec![],
            },
        ];
        let mut last = 0.0;
        let results = execute_plan(&steps, Some(&mut |f, _| last = f));
        assert_eq!(results.len(), 4);
        assert!(results[0].ok, "{:?}", results[0]);
        assert!(results[1].ok, "{:?}", results[1]);
        assert!(!results[2].ok);
        assert!(results[2].detail.contains("not found"), "{:?}", results[2]);
        assert!(!results[3].ok);
        assert!(results[3].detail.contains("OBS not found"), "{:?}", results[3]);
        assert_eq!(last, 1.0);
    }

    #[test]
    fn obs_discovery_degrades_gracefully() {
        let _ = obs_config_dir();
        let _ = find_obs_command();
        let profiles = obs_profiles();
        let collections = obs_collections();
        assert!(profiles.iter().all(|p| !p.is_empty()));
        assert!(collections.iter().all(|c| !c.is_empty()));
        assert!(obs_scenes("").is_empty());
        assert!(obs_scenes("no-such-collection-xyz").is_empty());
        assert!(obs_scenes("/nonexistent/file.json").is_empty());
    }
}
