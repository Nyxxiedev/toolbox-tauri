//! Tauri command layer: thin wrappers around `toolbox-core` plus OS glue
//! (file dialogs, clipboard, image previews, opening files).

use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::mpsc;

use base64::Engine as _;
use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tauri_plugin_dialog::{DialogExt, FilePath};

use toolbox_core::{
    archive, audioclean, bgremove, config, convert, crypto, effects, ffmpeg, gifmaker, palette,
    passwords, qr, random, rename, screencap, speedtest, stream, texttools, units, voice, youtube,
};

type CmdResult<T> = Result<T, String>;

fn err<E: std::fmt::Display>(e: E) -> String {
    e.to_string()
}

fn emit_job(app: &AppHandle, id: Option<&str>, fraction: f64, message: &str) {
    if let Some(id) = id {
        let _ = app.emit(
            "job",
            json!({ "id": id, "fraction": fraction, "message": message }),
        );
    }
}

fn data_url_png(bytes: &[u8]) -> String {
    format!(
        "data:image/png;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    )
}

fn encode_png(img: &image::RgbaImage) -> CmdResult<Vec<u8>> {
    let mut buf = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(img.clone())
        .write_to(&mut buf, image::ImageFormat::Png)
        .map_err(err)?;
    Ok(buf.into_inner())
}

fn load_rgba(path: &str) -> CmdResult<image::RgbaImage> {
    let img = image::open(path).map_err(|e| format!("Could not open image: {e}"))?;
    Ok(img.to_rgba8())
}

fn fit_within(img: image::RgbaImage, max_dim: u32) -> image::RgbaImage {
    if max_dim == 0 || (img.width() <= max_dim && img.height() <= max_dim) {
        return img;
    }
    let scale = max_dim as f64 / img.width().max(img.height()) as f64;
    let w = ((img.width() as f64 * scale).round() as u32).max(1);
    let h = ((img.height() as f64 * scale).round() as u32).max(1);
    image::imageops::resize(&img, w, h, image::imageops::FilterType::Triangle)
}

fn unique_path(path: PathBuf, overwrite: bool) -> PathBuf {
    if overwrite || !path.exists() {
        return path;
    }
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path
        .extension()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let parent = path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let mut i = 1u32;
    loop {
        let name = if ext.is_empty() {
            format!("{stem} ({i})")
        } else {
            format!("{stem} ({i}).{ext}")
        };
        let cand = parent.join(name);
        if !cand.exists() {
            return cand;
        }
        i += 1;
    }
}

fn file_label(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

// =====================================================================
// Status & generic helpers
// =====================================================================

#[derive(Serialize)]
struct ToolStatus {
    ffmpeg: bool,
    ffprobe: bool,
    ytdlp: bool,
    obs: bool,
    platform: &'static str,
}

#[tauri::command]
async fn tool_status() -> ToolStatus {
    ToolStatus {
        ffmpeg: ffmpeg::find_tool("ffmpeg").is_some(),
        ffprobe: ffmpeg::find_tool("ffprobe").is_some(),
        ytdlp: youtube::find_ytdlp().is_some(),
        obs: stream::find_obs_command().is_some(),
        platform: std::env::consts::OS,
    }
}

fn apply_filters<R: tauri::Runtime>(
    mut dlg: tauri_plugin_dialog::FileDialogBuilder<R>,
    filters: &[Vec<String>],
) -> tauri_plugin_dialog::FileDialogBuilder<R> {
    for f in filters {
        if let Some((name, exts)) = f.split_first() {
            let ext_refs: Vec<&str> = exts
                .iter()
                .map(|s| s.as_str())
                .filter(|s| !s.is_empty() && *s != "*")
                .collect();
            if !ext_refs.is_empty() {
                dlg = dlg.add_filter(name, &ext_refs);
            }
        }
    }
    dlg
}

#[tauri::command]
async fn pick_files(
    app: AppHandle,
    title: Option<String>,
    filters: Vec<Vec<String>>,
    multiple: Option<bool>,
) -> CmdResult<Vec<String>> {
    let (tx, rx) = mpsc::channel::<Vec<FilePath>>();
    let mut dlg = app.dialog().file();
    if let Some(t) = title {
        dlg = dlg.set_title(t);
    }
    dlg = apply_filters(dlg, &filters);
    if multiple.unwrap_or(true) {
        dlg.pick_files(move |files| {
            let _ = tx.send(files.unwrap_or_default());
        });
    } else {
        dlg.pick_file(move |file| {
            let _ = tx.send(file.into_iter().collect());
        });
    }
    let files = rx.recv().map_err(err)?;
    Ok(files
        .into_iter()
        .filter_map(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

#[tauri::command]
async fn pick_folder(app: AppHandle, title: Option<String>) -> CmdResult<Option<String>> {
    let (tx, rx) = mpsc::channel::<Option<FilePath>>();
    let mut dlg = app.dialog().file();
    if let Some(t) = title {
        dlg = dlg.set_title(t);
    }
    dlg.pick_folder(move |folder| {
        let _ = tx.send(folder);
    });
    let folder = rx.recv().map_err(err)?;
    Ok(folder
        .and_then(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn pick_save(
    app: AppHandle,
    title: Option<String>,
    default_name: Option<String>,
    filters: Vec<Vec<String>>,
) -> CmdResult<Option<String>> {
    let (tx, rx) = mpsc::channel::<Option<FilePath>>();
    let mut dlg = app.dialog().file();
    if let Some(t) = title {
        dlg = dlg.set_title(t);
    }
    if let Some(name) = default_name {
        if !name.is_empty() {
            dlg = dlg.set_file_name(name);
        }
    }
    dlg = apply_filters(dlg, &filters);
    dlg.save_file(move |file| {
        let _ = tx.send(file);
    });
    let file = rx.recv().map_err(err)?;
    Ok(file
        .and_then(|f| f.into_path().ok())
        .map(|p| p.to_string_lossy().into_owned()))
}

#[tauri::command]
async fn open_path(path: String) -> CmdResult<()> {
    let p = PathBuf::from(&path);
    if !p.exists() {
        return Err(format!("Path no longer exists: {path}"));
    }
    let mut cmd = if cfg!(target_os = "macos") {
        let mut c = Command::new("open");
        c.arg(&p);
        c
    } else if cfg!(target_os = "windows") {
        let mut c = Command::new("explorer");
        c.arg(&p);
        c
    } else {
        let mut c = Command::new("xdg-open");
        c.arg(&p);
        c
    };
    cmd.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not open {path}: {e}"))?;
    Ok(())
}

#[tauri::command]
async fn copy_text(text: String) -> CmdResult<()> {
    let mut cb = arboard::Clipboard::new().map_err(err)?;
    cb.set_text(text).map_err(err)
}

#[tauri::command]
async fn read_text_file(path: String) -> CmdResult<String> {
    fs::read_to_string(&path).map_err(|e| format!("Could not read file: {e}"))
}

#[tauri::command]
async fn write_text_file(path: String, content: String) -> CmdResult<()> {
    fs::write(&path, content).map_err(|e| format!("Could not write file: {e}"))
}

#[tauri::command]
async fn get_config() -> Value {
    config::load_config()
}

#[tauri::command]
async fn set_config(key: String, value: Value) -> CmdResult<()> {
    config::config_set(&key, value).map_err(err)
}

#[tauri::command]
async fn open_image(path: String, max_size: Option<u32>) -> CmdResult<String> {
    let img = load_rgba(&path)?;
    let img = fit_within(img, max_size.unwrap_or(1600));
    Ok(data_url_png(&encode_png(&img)?))
}

// =====================================================================
// File conversion
// =====================================================================

const CONVERT_CATEGORIES: &[(&str, &str, &[&str], &[&str])] = &[
    (
        "images",
        "Images",
        &[
            "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "ico", "tga",
        ],
        &[
            "png", "jpg", "jpeg", "webp", "bmp", "tiff", "gif", "ico", "tga",
        ],
    ),
    (
        "audio",
        "Audio",
        &[
            "mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "wma", "aiff", "aif",
        ],
        &[
            "mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "wma", "aiff",
        ],
    ),
    (
        "video",
        "Video",
        &[
            "mp4", "webm", "mkv", "mov", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "3gp",
        ],
        &[
            "mp4", "webm", "mkv", "mov", "avi", "gif", "mp3", "wav", "ogg", "m4a",
        ],
    ),
    (
        "documents",
        "Documents",
        &["md", "markdown", "html", "htm", "txt"],
        &["pdf", "html"],
    ),
    (
        "data",
        "Data files",
        &["json", "yaml", "yml", "csv", "tsv"],
        &["json", "yaml", "csv", "tsv"],
    ),
];

fn category_exs(id: &str) -> &'static [&'static str] {
    CONVERT_CATEGORIES
        .iter()
        .find(|c| c.0 == id)
        .map(|c| c.2)
        .unwrap_or(&[])
}

fn category_for(path: &str) -> Option<&'static str> {
    let ext = Path::new(path)
        .extension()
        .map(|s| s.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    CONVERT_CATEGORIES
        .iter()
        .find(|c| c.2.contains(&ext.as_str()))
        .map(|c| c.0)
}

#[tauri::command]
async fn convert_spec() -> Value {
    json!({
        "categories": CONVERT_CATEGORIES
            .iter()
            .map(|(id, label, exts, targets)| json!({
                "id": id, "label": label, "exts": exts, "targets": targets
            }))
            .collect::<Vec<_>>()
    })
}

#[tauri::command]
async fn convert_collect_folder(
    folder: String,
    category: String,
    recursive: Option<bool>,
) -> CmdResult<Vec<String>> {
    let exts = category_exs(&category);
    let recursive = recursive.unwrap_or(true);
    let mut found = Vec::new();
    let walker = walkdir_files(&folder, recursive)?;
    for p in walker {
        let ext = p
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        if exts.contains(&ext.as_str()) {
            found.push(p.to_string_lossy().into_owned());
        }
    }
    found.sort();
    Ok(found)
}

fn walkdir_files(folder: &str, recursive: bool) -> CmdResult<Vec<PathBuf>> {
    let mut out = Vec::new();
    let mut stack = vec![PathBuf::from(folder)];
    while let Some(dir) = stack.pop() {
        let rd = fs::read_dir(&dir).map_err(|e| format!("Could not read folder: {e}"))?;
        for entry in rd.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if recursive {
                    stack.push(path);
                }
            } else if path.is_file() {
                out.push(path);
            }
        }
    }
    Ok(out)
}

#[derive(Serialize)]
struct ConvertResult {
    src: String,
    dst: String,
    ok: bool,
    error: String,
}

#[tauri::command]
async fn convert_batch(
    app: AppHandle,
    job_id: Option<String>,
    files: Vec<String>,
    target: String,
    quality: Option<String>,
    out_dir: Option<String>,
    overwrite: Option<bool>,
) -> CmdResult<Vec<ConvertResult>> {
    let quality = quality.unwrap_or_else(|| "balanced".to_string());
    let overwrite = overwrite.unwrap_or(false);
    let target = target.to_lowercase();
    let total = files.len().max(1);
    let mut results = Vec::with_capacity(files.len());

    for (i, src) in files.iter().enumerate() {
        let prepared = (|| -> CmdResult<String> {
            let src_path = Path::new(src);
            if !src_path.is_file() {
                return Err("File not found".to_string());
            }
            let dir = match out_dir.as_deref() {
                Some(d) if !d.trim().is_empty() => PathBuf::from(d),
                _ => src_path
                    .parent()
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from(".")),
            };
            fs::create_dir_all(&dir).map_err(err)?;
            let stem = src_path
                .file_stem()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_else(|| "output".to_string());
            let suffix = if target == "yaml" {
                ".yaml".to_string()
            } else {
                format!(".{target}")
            };
            let dst = unique_path(dir.join(format!("{stem}{suffix}")), overwrite);
            Ok(dst.to_string_lossy().into_owned())
        })();

        match prepared {
            Ok(dst) => {
                let base = i as f64 / total as f64;
                let span = 1.0 / total as f64;
                let mut prog = |frac: f64, msg: &str| {
                    emit_job(&app, job_id.as_deref(), base + frac * span, msg);
                };
                emit_job(
                    &app,
                    job_id.as_deref(),
                    base,
                    &format!("Converting {}", file_label(Path::new(src))),
                );
                match convert::convert_file(src, &dst, &target, &quality, Some(&mut prog)) {
                    Ok(()) => results.push(ConvertResult {
                        src: src.clone(),
                        dst,
                        ok: true,
                        error: String::new(),
                    }),
                    Err(e) => results.push(ConvertResult {
                        src: src.clone(),
                        dst,
                        ok: false,
                        error: e.to_string(),
                    }),
                }
            }
            Err(e) => results.push(ConvertResult {
                src: src.clone(),
                dst: String::new(),
                ok: false,
                error: e,
            }),
        }
    }
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(results)
}

// =====================================================================
// Image effects
// =====================================================================

#[tauri::command]
async fn effects_meta() -> Value {
    json!({
        "defaults": effects::EffectSettings::default(),
        "presets": effects::builtin_presets(),
        "palettes": effects::palette_names(),
    })
}

#[tauri::command]
async fn effects_preview(
    path: String,
    settings: effects::EffectSettings,
    max_width: Option<u32>,
) -> CmdResult<String> {
    let img = load_rgba(&path)?;
    let preview = fit_within(img, max_width.unwrap_or(900).max(64));
    let scaled = effects::settings_for_width(&settings, preview.width());
    let out = effects::apply_effects(&preview, &scaled);
    Ok(data_url_png(&encode_png(&out)?))
}

#[tauri::command]
async fn effects_save(
    path: String,
    out_path: String,
    settings: effects::EffectSettings,
) -> CmdResult<String> {
    effects::apply_effects_file(&path, &out_path, &settings).map_err(err)?;
    Ok(out_path)
}

#[tauri::command]
async fn effects_batch(
    app: AppHandle,
    job_id: Option<String>,
    folder: String,
    out_dir: String,
    settings: effects::EffectSettings,
    overwrite: Option<bool>,
) -> CmdResult<Vec<ConvertResult>> {
    let overwrite = overwrite.unwrap_or(false);
    let img_exts = ["png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "tga"];
    let mut files: Vec<PathBuf> = walkdir_files(&folder, true)?
        .into_iter()
        .filter(|p| {
            p.extension()
                .map(|s| img_exts.contains(&s.to_string_lossy().to_lowercase().as_str()))
                .unwrap_or(false)
        })
        .collect();
    files.sort();
    fs::create_dir_all(&out_dir).map_err(err)?;
    let total = files.len().max(1);
    let mut results = Vec::with_capacity(files.len());

    for (i, src) in files.iter().enumerate() {
        let src_s = src.to_string_lossy().into_owned();
        let ext = src
            .extension()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_else(|| "png".to_string());
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "image".to_string());
        let dst = unique_path(
            Path::new(&out_dir).join(format!("{stem}-fx.{ext}")),
            overwrite,
        );
        let dst_s = dst.to_string_lossy().into_owned();
        let base = i as f64 / total as f64;
        let span = 1.0 / total as f64;
        let mut prog = |frac: f64, msg: &str| {
            emit_job(&app, job_id.as_deref(), base + frac * span, msg);
        };
        match effects::apply_effects_file(&src_s, &dst_s, &settings) {
            Ok(()) => {
                emit_job(
                    &app,
                    job_id.as_deref(),
                    base + span,
                    &format!("Saved {}", file_label(&dst)),
                );
                results.push(ConvertResult {
                    src: src_s,
                    dst: dst_s,
                    ok: true,
                    error: String::new(),
                });
            }
            Err(e) => results.push(ConvertResult {
                src: src_s,
                dst: dst_s,
                ok: false,
                error: e.to_string(),
            }),
        }
        let _ = &mut prog;
    }
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(results)
}

// =====================================================================
// QR code, background remover, palette
// =====================================================================

#[tauri::command]
async fn qr_make(opts: qr::QrOptions, out_path: Option<String>) -> CmdResult<String> {
    let png = qr::make_qr_png(&opts).map_err(err)?;
    if let Some(dst) = out_path {
        if !dst.trim().is_empty() {
            fs::write(&dst, &png).map_err(|e| format!("Could not save QR code: {e}"))?;
            return Ok(dst);
        }
    }
    Ok(data_url_png(&png))
}

#[tauri::command]
async fn bg_auto_color(path: String) -> CmdResult<[u8; 3]> {
    let img = load_rgba(&path)?;
    Ok(bgremove::auto_bg_color(&img))
}

#[tauri::command]
async fn bg_preview(
    path: String,
    bg: [u8; 3],
    tolerance: f64,
    feather: f64,
    max_width: Option<u32>,
) -> CmdResult<String> {
    let img = load_rgba(&path)?;
    let base = fit_within(img, 1600);
    let out = bgremove::remove_background(&base, bg, tolerance, feather);
    let shown = fit_within(out, max_width.unwrap_or(1100).max(64));
    Ok(data_url_png(&encode_png(&shown)?))
}

#[tauri::command]
async fn bg_save(
    path: String,
    bg: [u8; 3],
    tolerance: f64,
    feather: f64,
    out_path: String,
) -> CmdResult<String> {
    let img = load_rgba(&path)?;
    let out = bgremove::remove_background(&img, bg, tolerance, feather);
    let png = encode_png(&out)?;
    fs::write(&out_path, png).map_err(|e| format!("Could not save PNG: {e}"))?;
    Ok(out_path)
}

#[tauri::command]
async fn palette_extract(path: String, count: Option<u8>) -> CmdResult<Vec<palette::Swatch>> {
    let img = load_rgba(&path)?;
    Ok(palette::extract_palette(&img, count.unwrap_or(6)))
}

// =====================================================================
// GIF, voice, audio clean-up
// =====================================================================

#[tauri::command]
async fn gif_images(
    app: AppHandle,
    job_id: Option<String>,
    images: Vec<String>,
    out_path: String,
    width: Option<u32>,
    fps: Option<u32>,
    loop_forever: Option<bool>,
) -> CmdResult<String> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    gifmaker::make_gif_from_images(
        &images,
        &out_path,
        width.unwrap_or(480),
        fps.unwrap_or(10),
        loop_forever.unwrap_or(true),
        Some(&mut prog),
    )
    .map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(out_path)
}

#[tauri::command]
async fn gif_video(
    app: AppHandle,
    job_id: Option<String>,
    video: String,
    out_path: String,
    width: Option<u32>,
    fps: Option<u32>,
    loop_forever: Option<bool>,
) -> CmdResult<String> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    gifmaker::make_gif_from_video(
        &video,
        &out_path,
        width.unwrap_or(480),
        fps.unwrap_or(10),
        loop_forever.unwrap_or(true),
        Some(&mut prog),
    )
    .map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(out_path)
}

#[tauri::command]
async fn voice_presets() -> Vec<(String, voice::VoiceSettings)> {
    voice::voice_presets()
}

#[tauri::command]
async fn voice_convert(
    app: AppHandle,
    job_id: Option<String>,
    src: String,
    dst: String,
    settings: voice::VoiceSettings,
) -> CmdResult<String> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    voice::convert_voice(&src, &dst, &settings, Some(&mut prog)).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(dst)
}

#[tauri::command]
async fn audioclean_targets() -> Vec<(f64, String)> {
    audioclean::normalise_targets()
}

#[tauri::command]
async fn audioclean_run(
    app: AppHandle,
    job_id: Option<String>,
    src: String,
    dst: String,
    settings: audioclean::CleanSettings,
) -> CmdResult<String> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    audioclean::clean_audio(&src, &dst, &settings, Some(&mut prog)).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(dst)
}

// =====================================================================
// Rename, archive
// =====================================================================

#[tauri::command]
async fn rename_plan(folder: String, opts: rename::RenameOptions) -> CmdResult<Vec<rename::RenameRow>> {
    rename::plan_renames(&folder, &opts).map_err(err)
}

#[tauri::command]
async fn rename_apply(
    folder: String,
    rows: Vec<rename::RenameRow>,
) -> CmdResult<Vec<(String, String)>> {
    rename::apply_renames(&folder, &rows).map_err(err)
}

#[tauri::command]
async fn archive_create(
    app: AppHandle,
    job_id: Option<String>,
    sources: Vec<String>,
    dest: String,
) -> CmdResult<String> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    archive::create_archive(&sources, &dest, "auto", Some(&mut prog)).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(dest)
}

#[tauri::command]
async fn archive_list(path: String) -> CmdResult<Vec<archive::ArchiveEntry>> {
    archive::list_archive(&path).map_err(err)
}

#[tauri::command]
async fn archive_extract(
    app: AppHandle,
    job_id: Option<String>,
    path: String,
    dest_dir: String,
) -> CmdResult<usize> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    let count = archive::extract_archive(&path, &dest_dir, Some(&mut prog)).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(count)
}

// =====================================================================
// Text tools, units, passwords, hashes
// =====================================================================

#[tauri::command]
async fn text_ops() -> Vec<(String, String)> {
    texttools::text_ops()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct PythonRunResult {
    interpreter: String,
    exit_code: Option<i32>,
    success: bool,
    stdout: String,
    stderr: String,
}

#[tauri::command]
async fn run_python_file(
    script_path: String,
    args: Vec<String>,
    working_dir: Option<String>,
) -> CmdResult<PythonRunResult> {
    let script = PathBuf::from(&script_path);
    if !script.is_file() {
        return Err("Choose an existing Python script file.".into());
    }
    if !script
        .extension()
        .map(|ext| ext.to_string_lossy().eq_ignore_ascii_case("py"))
        .unwrap_or(false)
    {
        return Err("The selected file must use the .py extension.".into());
    }
    let cwd = working_dir
        .filter(|value| !value.trim().is_empty())
        .map(PathBuf::from)
        .or_else(|| script.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."));
    if !cwd.is_dir() {
        return Err(format!("Working directory does not exist: {}", cwd.display()));
    }

    let mut candidates: Vec<(String, Vec<String>)> = Vec::new();
    if let Ok(path) = std::env::var("TOOLBOX_PYTHON") {
        if !path.trim().is_empty() {
            candidates.push((path, Vec::new()));
        }
    }
    if cfg!(windows) {
        candidates.push(("py".into(), vec!["-3".into()]));
        candidates.push(("python".into(), Vec::new()));
    } else {
        candidates.push(("python3".into(), Vec::new()));
        candidates.push(("python".into(), Vec::new()));
    }

    for (interpreter, prefix) in candidates {
        let mut command = Command::new(&interpreter);
        command.args(prefix).arg(&script).args(&args).current_dir(&cwd);
        match command.output() {
            Ok(output) => {
                return Ok(PythonRunResult {
                    interpreter,
                    exit_code: output.status.code(),
                    success: output.status.success(),
                    stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                    stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => return Err(format!("Could not start Python: {error}")),
        }
    }
    Err("Python was not found. Install Python 3, or set TOOLBOX_PYTHON to its executable path.".into())
}

#[tauri::command]
async fn text_transform(text: String, op: String) -> CmdResult<String> {
    texttools::try_transform_text(&text, &op).map_err(err)
}

#[tauri::command]
async fn text_replace(
    text: String,
    find: String,
    replace: String,
    case_sensitive: Option<bool>,
    whole_word: Option<bool>,
) -> CmdResult<String> {
    Ok(texttools::replace_text(
        &text,
        &find,
        &replace,
        case_sensitive.unwrap_or(false),
        whole_word.unwrap_or(false),
    ))
}

#[tauri::command]
async fn text_count(text: String) -> texttools::Counts {
    texttools::count_text(&text)
}

#[tauri::command]
async fn units_categories() -> Vec<units::UnitCategory> {
    units::categories()
}

#[tauri::command]
async fn unit_convert(category: String, from: String, to: String, value: f64) -> CmdResult<f64> {
    units::convert_unit(&category, &from, &to, value).map_err(err)
}

#[tauri::command]
async fn unit_format(value: f64) -> String {
    units::format_result(value)
}

#[tauri::command]
async fn hash_algorithms() -> Vec<&'static str> {
    passwords::hash_algorithms()
}

#[tauri::command]
async fn password_generate(
    length: Option<usize>,
    upper: Option<bool>,
    lower: Option<bool>,
    digits: Option<bool>,
    symbols: Option<bool>,
    avoid_ambiguous: Option<bool>,
) -> CmdResult<String> {
    passwords::generate_password(
        length.unwrap_or(20),
        upper.unwrap_or(true),
        lower.unwrap_or(true),
        digits.unwrap_or(true),
        symbols.unwrap_or(true),
        avoid_ambiguous.unwrap_or(false),
    )
    .map_err(err)
}

#[tauri::command]
async fn password_passphrase(
    words: Option<usize>,
    separator: Option<String>,
    capitalize: Option<bool>,
    add_number: Option<bool>,
) -> CmdResult<String> {
    let sep = separator.unwrap_or_else(|| "-".to_string());
    passwords::generate_passphrase(
        words.unwrap_or(4),
        &sep,
        capitalize.unwrap_or(false),
        add_number.unwrap_or(false),
    )
    .map_err(err)
}

#[tauri::command]
async fn password_strength(password: String) -> (u8, String) {
    passwords::password_strength(&password)
}

#[tauri::command]
async fn hash_text(text: String, algorithm: String) -> CmdResult<String> {
    passwords::hash_text(&text, &algorithm).map_err(err)
}

#[tauri::command]
async fn hash_file(
    app: AppHandle,
    job_id: Option<String>,
    path: String,
    algorithm: String,
) -> CmdResult<String> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    let digest = passwords::hash_file(&path, &algorithm, Some(&mut prog)).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(digest)
}

#[tauri::command]
async fn checksum_verify(path: String, expected: String, algorithm: String) -> CmdResult<bool> {
    passwords::verify_checksum(&path, &expected, &algorithm).map_err(err)
}

// =====================================================================
// Cryptography, random
// =====================================================================

#[tauri::command]
async fn crypto_encrypt_text(password: String, text: String) -> CmdResult<String> {
    crypto::encrypt_text(&password, &text).map_err(err)
}

#[tauri::command]
async fn crypto_decrypt_text(password: String, payload: String) -> CmdResult<String> {
    crypto::decrypt_text(&password, &payload).map_err(err)
}

#[tauri::command]
async fn crypto_encrypt_file(
    app: AppHandle,
    job_id: Option<String>,
    password: String,
    src: String,
    dst: String,
) -> CmdResult<String> {
    emit_job(&app, job_id.as_deref(), 0.1, "Encrypting…");
    crypto::encrypt_file(&password, &src, &dst).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(dst)
}

#[tauri::command]
async fn crypto_decrypt_file(
    app: AppHandle,
    job_id: Option<String>,
    password: String,
    src: String,
    dst: String,
) -> CmdResult<String> {
    emit_job(&app, job_id.as_deref(), 0.1, "Decrypting…");
    crypto::decrypt_file(&password, &src, &dst).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(dst)
}

#[tauri::command]
async fn crypto_keypair() -> CmdResult<crypto::KeyPair> {
    crypto::generate_keypair().map_err(err)
}

#[tauri::command]
async fn crypto_sign(secret_key: String, message: String) -> CmdResult<String> {
    crypto::sign_text(&secret_key, &message).map_err(err)
}

#[tauri::command]
async fn crypto_verify(
    public_key: String,
    message: String,
    signature: String,
) -> CmdResult<bool> {
    crypto::verify_text(&public_key, &message, &signature).map_err(err)
}

#[tauri::command]
async fn crypto_random_token(bytes: Option<usize>) -> String {
    crypto::random_token(bytes.unwrap_or(32).clamp(1, 256))
}

#[tauri::command]
async fn random_pick(items: Vec<String>, count: Option<usize>, unique: Option<bool>) -> CmdResult<Vec<String>> {
    random::pick(&items, count.unwrap_or(1), unique.unwrap_or(true)).map_err(err)
}

#[tauri::command]
async fn random_shuffle(items: Vec<String>) -> Vec<String> {
    random::shuffle(&items)
}

#[tauri::command]
async fn random_coin() -> bool {
    random::flip_coin()
}

#[tauri::command]
async fn random_dice(sides: Option<u32>, count: Option<usize>) -> CmdResult<Vec<u32>> {
    random::roll_dice(sides.unwrap_or(6), count.unwrap_or(1)).map_err(err)
}

// =====================================================================
// YouTube, stream setup, speed test, screen capture
// =====================================================================

#[tauri::command]
async fn youtube_info(url: String) -> CmdResult<youtube::VideoInfo> {
    youtube::info(&url).map_err(err)
}

#[tauri::command]
async fn youtube_download(
    app: AppHandle,
    job_id: Option<String>,
    url: String,
    mode: Option<String>,
    quality: Option<String>,
    out_dir: String,
) -> CmdResult<String> {
    let mode = mode.unwrap_or_else(|| "mp4".to_string());
    let quality = quality.unwrap_or_else(|| "best".to_string());
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    let path = youtube::download(&url, &mode, &quality, &out_dir, Some(&mut prog)).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(path)
}

#[tauri::command]
async fn stream_default_setup() -> stream::StreamSetup {
    let mut s = stream::default_setup("Default setup");
    s.enabled = true;
    s
}

#[tauri::command]
async fn stream_obs_info() -> Value {
    let collections: Vec<Value> = stream::obs_collections()
        .into_iter()
        .map(|name| {
            let scenes = stream::obs_scenes(&name);
            json!({ "name": name, "scenes": scenes })
        })
        .collect();
    json!({
        "found": stream::find_obs_command().is_some(),
        "profiles": stream::obs_profiles(),
        "collections": collections,
    })
}

#[tauri::command]
async fn stream_build_plan(setup: stream::StreamSetup) -> Vec<stream::PlanStep> {
    stream::build_plan(&stream::normalise_setup(setup))
}

#[tauri::command]
async fn stream_execute(steps: Vec<stream::PlanStep>) -> Vec<stream::StepResult> {
    stream::execute_plan(&steps, None)
}

#[tauri::command]
async fn speedtest_run(app: AppHandle, job_id: Option<String>) -> CmdResult<speedtest::SpeedResult> {
    let mut prog = |frac: f64, msg: &str| emit_job(&app, job_id.as_deref(), frac, msg);
    let res = speedtest::run(Some(&mut prog)).map_err(err)?;
    emit_job(&app, job_id.as_deref(), 1.0, "Done");
    Ok(res)
}

#[tauri::command]
async fn capture_screen() -> CmdResult<String> {
    let png = screencap::capture_screen_png().map_err(err)?;
    Ok(data_url_png(&png))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            tool_status,
            pick_files,
            pick_folder,
            pick_save,
            open_path,
            copy_text,
            read_text_file,
            write_text_file,
            get_config,
            set_config,
            open_image,
            convert_spec,
            convert_collect_folder,
            convert_batch,
            effects_meta,
            effects_preview,
            effects_save,
            effects_batch,
            qr_make,
            bg_auto_color,
            bg_preview,
            bg_save,
            palette_extract,
            gif_images,
            gif_video,
            voice_presets,
            voice_convert,
            audioclean_targets,
            audioclean_run,
            rename_plan,
            rename_apply,
            archive_create,
            archive_list,
            archive_extract,
            text_ops,
            run_python_file,
            text_transform,
            text_replace,
            text_count,
            units_categories,
            unit_convert,
            unit_format,
            hash_algorithms,
            password_generate,
            password_passphrase,
            password_strength,
            hash_text,
            hash_file,
            checksum_verify,
            crypto_encrypt_text,
            crypto_decrypt_text,
            crypto_encrypt_file,
            crypto_decrypt_file,
            crypto_keypair,
            crypto_sign,
            crypto_verify,
            crypto_random_token,
            random_pick,
            random_shuffle,
            random_coin,
            random_dice,
            youtube_info,
            youtube_download,
            stream_default_setup,
            stream_obs_info,
            stream_build_plan,
            stream_execute,
            speedtest_run,
            capture_screen,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Toolbox");
}
