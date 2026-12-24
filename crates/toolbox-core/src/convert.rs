//! File conversion: images, audio/video, documents and data files.
//!
//! Ported from the original Python `tools/convert.py`. Pure logic only: the
//! caller decides where outputs go; [`convert_file`] writes directly to `dst`.

use crate::ffmpeg;
use crate::{pdf, Result};
use image::codecs::gif::GifEncoder;
use image::codecs::ico::IcoEncoder;
use image::codecs::jpeg::JpegEncoder;
use image::codecs::png::PngEncoder;
use image::codecs::tga::TgaEncoder;
use image::codecs::tiff::TiffEncoder;
use image::codecs::webp::WebPEncoder;
use image::codecs::bmp::BmpEncoder;
use image::imageops::FilterType;
use image::metadata::Orientation;
use image::{DynamicImage, ExtendedColorType, ImageDecoder, ImageEncoder, ImageReader};
use pulldown_cmark::{html as cmark_html, Options, Parser};
use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use std::fmt;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use walkdir::WalkDir;

// ---------------------------------------------------------------------------
// categories
// ---------------------------------------------------------------------------

const IMAGE_EXTS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "tif", "tiff", "gif", "ico", "tga",
];
const AUDIO_EXTS: &[&str] = &[
    "mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "wma", "aiff", "aif",
];
const VIDEO_EXTS: &[&str] = &[
    "mp4", "webm", "mkv", "mov", "avi", "m4v", "mpg", "mpeg", "wmv", "flv", "3gp",
];
const DOC_EXTS: &[&str] = &["md", "markdown", "html", "htm", "txt"];
const DATA_EXTS: &[&str] = &["json", "yaml", "yml", "csv", "tsv"];

const IMAGE_TARGETS: &[&str] = &[
    "png", "jpg", "jpeg", "webp", "bmp", "tiff", "gif", "ico", "tga",
];
const AUDIO_TARGETS: &[&str] = &[
    "mp3", "wav", "flac", "ogg", "opus", "m4a", "aac", "wma", "aiff",
];
const VIDEO_TARGETS: &[&str] = &["mp4", "webm", "mkv", "mov", "avi", "gif"];
const VIDEO_AUDIO_TARGETS: &[&str] = &["mp3", "wav", "ogg", "m4a"];
const DOC_TARGETS: &[&str] = &["pdf", "html"];
const DATA_TARGETS: &[&str] = &["json", "yaml", "csv", "tsv"];

/// Lower-case extension without the leading dot (empty when there is none).
pub fn ext_of(path: &str) -> String {
    Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
}

fn normalize_ext(ext: &str) -> String {
    ext.trim().trim_start_matches('.').to_ascii_lowercase()
}

fn normalize_category(category: &str) -> &str {
    match category.trim().to_ascii_lowercase().as_str() {
        "image" | "images" => "image",
        "audio" | "audios" => "audio",
        "video" | "videos" => "video",
        "document" | "documents" | "doc" | "docs" => "document",
        "data" | "data files" | "datafiles" => "data",
        _ => category.trim(),
    }
}

/// Classify an extension into `"image"`, `"audio"`, `"video"`, `"document"`
/// or `"data"`. Accepts extensions with or without a leading dot.
pub fn category_of(ext: &str) -> Option<&'static str> {
    let ext = normalize_ext(ext);
    let ext = ext.as_str();
    if IMAGE_EXTS.contains(&ext) {
        Some("image")
    } else if AUDIO_EXTS.contains(&ext) {
        Some("audio")
    } else if VIDEO_EXTS.contains(&ext) {
        Some("video")
    } else if DOC_EXTS.contains(&ext) {
        Some("document")
    } else if DATA_EXTS.contains(&ext) {
        Some("data")
    } else {
        None
    }
}

/// Target extensions allowed for `source_ext` in `category`.
///
/// Mirrors the original `allowed_targets` rules. Both singular and plural
/// category names are accepted.
pub fn allowed_targets(category: &str, source_ext: &str) -> Vec<String> {
    let cat = normalize_category(category);
    let ext = normalize_ext(source_ext);
    let ext = ext.as_str();
    match cat {
        "document" => {
            let targets: &[&str] = match ext {
                "md" | "markdown" => &["pdf", "html"],
                "html" | "htm" | "txt" => &["pdf"],
                _ => &[],
            };
            targets.iter().map(|t| t.to_string()).collect()
        }
        "data" => {
            let allowed: &[&str] = match ext {
                "json" => &["yaml", "csv", "tsv"],
                "yaml" | "yml" => &["json", "csv", "tsv"],
                "csv" => &["json", "yaml", "tsv"],
                "tsv" => &["json", "yaml", "csv"],
                _ => &[],
            };
            DATA_TARGETS
                .iter()
                .filter(|t| allowed.contains(t))
                .map(|t| t.to_string())
                .collect()
        }
        "image" => IMAGE_TARGETS
            .iter()
            .filter(|t| **t != ext)
            .map(|t| t.to_string())
            .collect(),
        "audio" => AUDIO_TARGETS
            .iter()
            .filter(|t| **t != ext || (**t == "aiff" && ext == "aif"))
            .map(|t| t.to_string())
            .collect(),
        "video" => VIDEO_TARGETS
            .iter()
            .chain(VIDEO_AUDIO_TARGETS.iter())
            .filter(|t| **t != ext)
            .map(|t| t.to_string())
            .collect(),
        _ => Vec::new(),
    }
}

/// Sensible default target for a category/source pair.
///
/// Prefers the original defaults (`png`, `mp3`, `mp4`, `pdf`, `json`) and
/// falls back to the first allowed target when that would be a no-op.
pub fn default_target_for(category: &str, source_ext: &str) -> String {
    let cat = normalize_category(category);
    let preferred = match cat {
        "image" => "png",
        "audio" => "mp3",
        "video" => "mp4",
        "document" => "pdf",
        "data" => "json",
        _ => return String::new(),
    };
    let allowed = allowed_targets(cat, source_ext);
    if allowed.iter().any(|t| t == preferred) {
        preferred.to_string()
    } else {
        allowed.first().cloned().unwrap_or_else(|| preferred.to_string())
    }
}

/// Return `path` unless it already exists (and `overwrite` is false), in which
/// case append ` (1)`, ` (2)`, … before the extension.
pub fn unique_output(path: &str, overwrite: bool) -> String {
    let p = PathBuf::from(path);
    if overwrite || !p.exists() {
        return p.to_string_lossy().to_string();
    }
    let parent = p.parent().map(PathBuf::from).unwrap_or_default();
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file")
        .to_string();
    let suffix = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    let mut i = 1u64;
    loop {
        let name = format!("{stem} ({i}){suffix}");
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate.to_string_lossy().to_string();
        }
        i += 1;
    }
}

/// Collect regular files in `folder` whose extension is in `exts`
/// (with or without leading dots). Result is sorted.
pub fn collect_folder(folder: &str, exts: &[String], recursive: bool) -> Result<Vec<String>> {
    let wanted: Vec<String> = exts.iter().map(|e| normalize_ext(e)).collect();
    let depth = if recursive { usize::MAX } else { 1 };
    let mut found: Vec<String> = Vec::new();
    for entry in WalkDir::new(folder)
        .max_depth(depth)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !entry.file_type().is_file() {
            continue;
        }
        let path = entry.path();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        if wanted.iter().any(|w| w == &ext) {
            found.push(path.to_string_lossy().to_string());
        }
    }
    found.sort();
    Ok(found)
}

// ---------------------------------------------------------------------------
// images
// ---------------------------------------------------------------------------

enum Pixels {
    Rgb(image::RgbImage),
    Rgba(image::RgbaImage),
}

impl Pixels {
    fn from_image(img: &DynamicImage, alpha: bool) -> Self {
        if alpha {
            Pixels::Rgba(img.to_rgba8())
        } else {
            Pixels::Rgb(img.to_rgb8())
        }
    }

    fn dims(&self) -> (u32, u32) {
        match self {
            Pixels::Rgb(i) => i.dimensions(),
            Pixels::Rgba(i) => i.dimensions(),
        }
    }

    fn raw(&self) -> &[u8] {
        match self {
            Pixels::Rgb(i) => i.as_raw(),
            Pixels::Rgba(i) => i.as_raw(),
        }
    }

    fn color(&self) -> ExtendedColorType {
        match self {
            Pixels::Rgb(_) => ExtendedColorType::Rgb8,
            Pixels::Rgba(_) => ExtendedColorType::Rgba8,
        }
    }
}

fn rgb_on_white(img: &DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    let (w, h) = rgba.dimensions();
    let mut out = image::RgbImage::new(w, h);
    for (x, y, p) in rgba.enumerate_pixels() {
        let a = p[3] as u32;
        let blend = |c: u8| -> u8 { ((c as u32 * a + 255 * (255 - a)) / 255) as u8 };
        out.put_pixel(x, y, image::Rgb([blend(p[0]), blend(p[1]), blend(p[2])]));
    }
    out
}

fn encode_image(img: DynamicImage, target: &str, quality: &str) -> Result<Vec<u8>> {
    let q: u8 = match quality {
        "high" => 93,
        "small" => 65,
        _ => 82,
    };
    let has_alpha = img.color().has_alpha();
    let mut buf: Vec<u8> = Vec::new();
    match target {
        "jpg" | "jpeg" => {
            let rgb = if has_alpha {
                rgb_on_white(&img)
            } else {
                img.to_rgb8()
            };
            let (w, h) = rgb.dimensions();
            JpegEncoder::new_with_quality(&mut buf, q)
                .write_image(rgb.as_raw(), w, h, ExtendedColorType::Rgb8)?;
        }
        "bmp" => {
            let rgb = if has_alpha {
                rgb_on_white(&img)
            } else {
                img.to_rgb8()
            };
            let (w, h) = rgb.dimensions();
            BmpEncoder::new(&mut buf).write_image(
                rgb.as_raw(),
                w,
                h,
                ExtendedColorType::Rgb8,
            )?;
        }
        "png" => {
            let pix = Pixels::from_image(&img, has_alpha);
            let (w, h) = pix.dims();
            PngEncoder::new(&mut buf).write_image(pix.raw(), w, h, pix.color())?;
        }
        "webp" => {
            // image 0.25 only ships a lossless WebP encoder, so quality does
            // not apply here.
            let pix = Pixels::from_image(&img, has_alpha);
            let (w, h) = pix.dims();
            WebPEncoder::new_lossless(&mut buf).write_image(pix.raw(), w, h, pix.color())?;
        }
        "tiff" => {
            let pix = Pixels::from_image(&img, has_alpha);
            let (w, h) = pix.dims();
            let mut cur = Cursor::new(Vec::new());
            TiffEncoder::new(&mut cur).write_image(pix.raw(), w, h, pix.color())?;
            buf = cur.into_inner();
        }
        "tga" => {
            let pix = Pixels::from_image(&img, has_alpha);
            let (w, h) = pix.dims();
            TgaEncoder::new(&mut buf).write_image(pix.raw(), w, h, pix.color())?;
        }
        "gif" => {
            let pix = Pixels::from_image(&img, has_alpha);
            let (w, h) = pix.dims();
            let speed = if quality == "high" { 1 } else { 10 };
            GifEncoder::new_with_speed(&mut buf, speed)
                .write_image(pix.raw(), w, h, pix.color())?;
        }
        "ico" => {
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            let side = w.max(h);
            let mut canvas =
                image::RgbaImage::from_pixel(side, side, image::Rgba([0, 0, 0, 0]));
            let ox = ((side - w) / 2) as i64;
            let oy = ((side - h) / 2) as i64;
            image::imageops::overlay(&mut canvas, &rgba, ox, oy);
            let sized = if side > 256 {
                image::imageops::resize(&canvas, 256, 256, FilterType::Lanczos3)
            } else {
                canvas
            };
            let (sw, sh) = sized.dimensions();
            IcoEncoder::new(&mut buf).write_image(
                sized.as_raw(),
                sw,
                sh,
                ExtendedColorType::Rgba8,
            )?;
        }
        other => {
            return Err(format!("Unsupported image target format: {other}").into());
        }
    }
    Ok(buf)
}

/// Convert an image file. EXIF orientation is applied and alpha is composited
/// on white for formats that do not support transparency (JPEG, BMP).
pub fn convert_image(src: &str, dst: &str, target: &str, quality: &str) -> Result<()> {
    let target = target.to_ascii_lowercase();
    if !IMAGE_TARGETS.contains(&target.as_str()) {
        return Err(format!("Unsupported image target format: {target}").into());
    }
    let reader = ImageReader::open(src)
        .map_err(|e| format!("Could not open image {src}: {e}"))?
        .with_guessed_format()
        .map_err(|e| format!("Could not read image {src}: {e}"))?;
    let mut decoder = reader.into_decoder()?;
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut img = DynamicImage::from_decoder(decoder)?;
    img.apply_orientation(orientation);
    let bytes = encode_image(img, &target, quality)?;
    fs::write(dst, bytes)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// audio / video
// ---------------------------------------------------------------------------

/// Convert audio (or extract audio from video) / video via ffmpeg.
pub fn convert_media(
    src: &str,
    dst: &str,
    target: &str,
    source_is_video: bool,
    quality: &str,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    let duration = ffmpeg::probe_duration(src).unwrap_or(0.0);
    let target = target.to_ascii_lowercase();
    let mut args: Vec<String> = vec!["-i".into(), src.to_string()];

    if AUDIO_TARGETS.contains(&target.as_str()) {
        if source_is_video {
            args.push("-vn".into());
        }
        args.extend(ffmpeg::nice_audio_codec(&target, quality));
        if target == "mp3" {
            args.push("-id3v2_version".into());
            args.push("3".into());
        }
    } else if VIDEO_TARGETS.contains(&target.as_str()) {
        if target == "gif" {
            let scale_width = if quality == "high" { 640 } else { 480 };
            let fps = if quality == "high" { 20 } else { 15 };
            let vf = format!(
                "fps={fps},scale='min({scale_width},iw)':-1:flags=lanczos,split[s0][s1];[s0]palettegen=stats_mode=diff[p];[s1][p]paletteuse=dither=bayer:bayer_scale=4"
            );
            args.push("-vf".into());
            args.push(vf);
            args.push("-an".into());
            args.push("-loop".into());
            args.push("0".into());
        } else {
            args.extend(ffmpeg::nice_video_codec(&target, quality));
            if matches!(target.as_str(), "mp4" | "mov" | "mkv") {
                args.push("-pix_fmt".into());
                args.push("yuv420p".into());
            }
        }
    } else {
        return Err(format!("Unsupported target format: {target}").into());
    }

    args.push(dst.to_string());
    let mut report = |f: f64, m: &str| {
        if let Some(cb) = progress.as_deref_mut() {
            cb(f, m);
        }
    };
    ffmpeg::run_ffmpeg(&args, Some(duration), Some(&mut report))
}

// ---------------------------------------------------------------------------
// documents
// ---------------------------------------------------------------------------

/// Inline CSS for generated standalone HTML documents.
pub const HTML_DOC_CSS: &str = r#"
:root { color-scheme: light; }
body { font-family: -apple-system, "Segoe UI", "Noto Sans", Roboto, Helvetica, Arial, sans-serif;
       max-width: 820px; margin: 40px auto; padding: 0 22px; color: #1d2330; line-height: 1.65;
       font-size: 16px; background: #ffffff; }
h1, h2, h3, h4 { line-height: 1.25; color: #0f1420; margin-top: 1.6em; margin-bottom: 0.55em; }
h1 { font-size: 2em; border-bottom: 1px solid #e3e7ef; padding-bottom: 0.3em; }
h2 { font-size: 1.45em; border-bottom: 1px solid #edf0f5; padding-bottom: 0.25em; }
a { color: #3454d1; }
code { font-family: "JetBrains Mono", "Noto Sans Mono", Consolas, monospace; font-size: 0.9em;
       background: #f1f3f8; padding: 0.12em 0.35em; border-radius: 4px; }
pre { background: #f5f6fa; border: 1px solid #e3e7ef; border-radius: 8px; padding: 14px 16px;
      overflow-x: auto; }
pre code { background: transparent; padding: 0; font-size: 0.88em; }
blockquote { border-left: 3px solid #b9c4e8; margin-left: 0; padding-left: 14px; color: #55607a; }
table { border-collapse: collapse; width: 100%; margin: 1em 0; }
th, td { border: 1px solid #dfe4ee; padding: 7px 11px; text-align: left; }
th { background: #f4f6fb; }
img { max-width: 100%; }
hr { border: none; border-top: 1px solid #e3e7ef; margin: 2em 0; }
"#;

/// Lean CSS kept for parity with the original PDF document styling.
pub const PDF_DOC_CSS: &str = r#"
body { font-family: "Noto Sans", "DejaVu Sans", sans-serif; font-size: 10.5pt; color: #1a1d24; }
h1 { font-size: 20pt; margin-top: 0; margin-bottom: 8px; }
h2 { font-size: 15pt; margin-top: 16px; margin-bottom: 6px; }
h3 { font-size: 12.5pt; margin-top: 12px; margin-bottom: 4px; }
p { margin-top: 4px; margin-bottom: 8px; line-height: 140%; }
pre { font-family: "Noto Sans Mono", "DejaVu Sans Mono", monospace; font-size: 9pt;
      background-color: #f2f4f8; padding: 6px; }
code { font-family: "Noto Sans Mono", "DejaVu Sans Mono", monospace; font-size: 9.5pt; }
blockquote { color: #555f76; margin-left: 14px; }
th { background-color: #eef1f7; }
table { border-collapse: collapse; }
td, th { border: 1px solid #c9cfdb; padding: 4px 6px; }
a { color: #2f52c9; }
"#;

fn escape_html(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#x27;"),
            _ => out.push(ch),
        }
    }
    out
}

fn title_or_default(title: &str) -> &str {
    if title.is_empty() {
        "Document"
    } else {
        title
    }
}

/// Convert Markdown to a standalone styled HTML document.
pub fn markdown_to_html_body(markdown_text: &str, title: &str) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let parser = Parser::new_ext(markdown_text, opts);
    let mut body = String::new();
    cmark_html::push_html(&mut body, parser);
    let safe_title = escape_html(title_or_default(title));
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{safe_title}</title>\n<style>{HTML_DOC_CSS}</style>\n</head>\n<body>\n{body}</body>\n</html>\n"
    )
}

/// Wrap plain text in a standalone styled HTML document.
pub fn text_to_html_document(text: &str, title: &str) -> String {
    let safe_title = escape_html(title_or_default(title));
    let body = escape_html(text);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\">\n<head>\n<meta charset=\"utf-8\">\n<title>{safe_title}</title>\n<style>{HTML_DOC_CSS}\npre.plain {{ white-space: pre-wrap; font-family: 'Noto Sans Mono', monospace; background: transparent; border: none; padding: 0; }}</style>\n</head>\n<body>\n<pre class=\"plain\">{body}</pre>\n</body>\n</html>\n"
    )
}

/// Convert a document (Markdown, HTML or plain text) to HTML or PDF.
pub fn convert_document(src: &str, dst: &str, target: &str) -> Result<()> {
    let src_ext = ext_of(src);
    let target = target.to_ascii_lowercase();
    let bytes = fs::read(src)?;
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let title = Path::new(src)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("Document")
        .to_string();

    let html_text = match src_ext.as_str() {
        "md" | "markdown" => markdown_to_html_body(&text, &title),
        "html" | "htm" => text.clone(),
        _ => text_to_html_document(&text, &title),
    };

    match target.as_str() {
        "html" => {
            if matches!(src_ext.as_str(), "html" | "htm") {
                return Err("Source is already HTML".into());
            }
            fs::write(dst, html_text.as_bytes())?;
            Ok(())
        }
        "pdf" => {
            if src_ext == "txt" {
                pdf::text_to_pdf(&text, dst, &title)
            } else {
                pdf::html_to_pdf(&html_text, dst, &title)
            }
        }
        other => Err(format!("Unsupported document target: {other}").into()),
    }
}

// ---------------------------------------------------------------------------
// data files
// ---------------------------------------------------------------------------

/// Order-preserving JSON-like value used for structured data conversion.
#[derive(Clone, Debug, PartialEq)]
enum Data {
    Null,
    Bool(bool),
    Num(serde_json::Number),
    Str(String),
    Arr(Vec<Data>),
    Obj(Vec<(String, Data)>),
}

impl<'de> Deserialize<'de> for Data {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct DataVisitor;

        impl<'de> Visitor<'de> for DataVisitor {
            type Value = Data;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("any JSON value")
            }

            fn visit_bool<E>(self, v: bool) -> std::result::Result<Data, E> {
                Ok(Data::Bool(v))
            }

            fn visit_i64<E>(self, v: i64) -> std::result::Result<Data, E> {
                Ok(Data::Num(v.into()))
            }

            fn visit_u64<E>(self, v: u64) -> std::result::Result<Data, E> {
                Ok(Data::Num(v.into()))
            }

            fn visit_f64<E: de::Error>(self, v: f64) -> std::result::Result<Data, E> {
                let n = serde_json::Number::from_f64(v)
                    .ok_or_else(|| E::custom("non-finite number"))?;
                Ok(Data::Num(n))
            }

            fn visit_str<E>(self, v: &str) -> std::result::Result<Data, E> {
                Ok(Data::Str(v.to_string()))
            }

            fn visit_string<E>(self, v: String) -> std::result::Result<Data, E> {
                Ok(Data::Str(v))
            }

            fn visit_none<E>(self) -> std::result::Result<Data, E> {
                Ok(Data::Null)
            }

            fn visit_unit<E>(self) -> std::result::Result<Data, E> {
                Ok(Data::Null)
            }

            fn visit_some<D2>(self, d: D2) -> std::result::Result<Data, D2::Error>
            where
                D2: Deserializer<'de>,
            {
                Data::deserialize(d)
            }

            fn visit_seq<A: SeqAccess<'de>>(
                self,
                mut seq: A,
            ) -> std::result::Result<Data, A::Error> {
                let mut items = Vec::new();
                while let Some(item) = seq.next_element::<Data>()? {
                    items.push(item);
                }
                Ok(Data::Arr(items))
            }

            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Data, A::Error> {
                let mut entries = Vec::new();
                while let Some((k, v)) = map.next_entry::<String, Data>()? {
                    entries.push((k, v));
                }
                Ok(Data::Obj(entries))
            }
        }

        deserializer.deserialize_any(DataVisitor)
    }
}

fn from_yaml_value(v: serde_yaml::Value) -> Data {
    match v {
        serde_yaml::Value::Null => Data::Null,
        serde_yaml::Value::Bool(b) => Data::Bool(b),
        serde_yaml::Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                Data::Num(i.into())
            } else if let Some(u) = n.as_u64() {
                Data::Num(u.into())
            } else if let Some(f) = n.as_f64() {
                serde_json::Number::from_f64(f)
                    .map(Data::Num)
                    .unwrap_or(Data::Null)
            } else {
                Data::Null
            }
        }
        serde_yaml::Value::String(s) => Data::Str(s),
        serde_yaml::Value::Sequence(seq) => {
            Data::Arr(seq.into_iter().map(from_yaml_value).collect())
        }
        serde_yaml::Value::Mapping(map) => Data::Obj(
            map.into_iter()
                .map(|(k, v)| (yaml_key_to_string(k), from_yaml_value(v)))
                .collect(),
        ),
        serde_yaml::Value::Tagged(t) => from_yaml_value(t.value),
    }
}

fn yaml_key_to_string(k: serde_yaml::Value) -> String {
    match k {
        serde_yaml::Value::String(s) => s,
        serde_yaml::Value::Bool(b) => b.to_string(),
        serde_yaml::Value::Number(n) => n.to_string(),
        serde_yaml::Value::Null => "null".to_string(),
        other => serde_yaml::to_string(&other)
            .map(|s| s.trim().to_string())
            .unwrap_or_else(|_| "key".to_string()),
    }
}

fn to_yaml_value(v: &Data) -> serde_yaml::Value {
    match v {
        Data::Null => serde_yaml::Value::Null,
        Data::Bool(b) => serde_yaml::Value::Bool(*b),
        Data::Num(n) => {
            if let Some(i) = n.as_i64() {
                serde_yaml::Value::Number(i.into())
            } else if let Some(u) = n.as_u64() {
                serde_yaml::Value::Number(u.into())
            } else if let Some(f) = n.as_f64() {
                serde_yaml::Value::Number(f.into())
            } else {
                serde_yaml::Value::Null
            }
        }
        Data::Str(s) => serde_yaml::Value::String(s.clone()),
        Data::Arr(items) => {
            serde_yaml::Value::Sequence(items.iter().map(to_yaml_value).collect())
        }
        Data::Obj(entries) => {
            let mut map = serde_yaml::Mapping::new();
            for (k, val) in entries {
                map.insert(serde_yaml::Value::String(k.clone()), to_yaml_value(val));
            }
            serde_yaml::Value::Mapping(map)
        }
    }
}

fn json_string(s: &str) -> String {
    serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
}

fn write_json_compact(v: &Data, out: &mut String) {
    match v {
        Data::Null => out.push_str("null"),
        Data::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Data::Num(n) => out.push_str(&n.to_string()),
        Data::Str(s) => out.push_str(&json_string(s)),
        Data::Arr(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                write_json_compact(item, out);
            }
            out.push(']');
        }
        Data::Obj(entries) => {
            out.push('{');
            for (i, (k, val)) in entries.iter().enumerate() {
                if i > 0 {
                    out.push_str(", ");
                }
                out.push_str(&json_string(k));
                out.push_str(": ");
                write_json_compact(val, out);
            }
            out.push('}');
        }
    }
}

fn write_json_pretty(v: &Data, level: usize, out: &mut String) {
    let pad = "  ".repeat(level);
    let inner = "  ".repeat(level + 1);
    match v {
        Data::Null => out.push_str("null"),
        Data::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Data::Num(n) => out.push_str(&n.to_string()),
        Data::Str(s) => out.push_str(&json_string(s)),
        Data::Arr(items) if items.is_empty() => out.push_str("[]"),
        Data::Arr(items) => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&inner);
                write_json_pretty(item, level + 1, out);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad);
            out.push(']');
        }
        Data::Obj(entries) if entries.is_empty() => out.push_str("{}"),
        Data::Obj(entries) => {
            out.push_str("{\n");
            for (i, (k, val)) in entries.iter().enumerate() {
                out.push_str(&inner);
                out.push_str(&json_string(k));
                out.push_str(": ");
                write_json_pretty(val, level + 1, out);
                if i + 1 < entries.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&pad);
            out.push('}');
        }
    }
}

fn is_int_literal(s: &str) -> bool {
    if s == "0" {
        return true;
    }
    let b = s.as_bytes();
    let mut i = 0usize;
    if b[0] == b'+' || b[0] == b'-' {
        i = 1;
    }
    if i >= b.len() || !(b[i] >= b'1' && b[i] <= b'9') {
        return false;
    }
    i += 1;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            return false;
        }
        i += 1;
    }
    true
}

fn looks_like_float(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() {
        return false;
    }
    let mut i = 0usize;
    if b[i] == b'+' || b[i] == b'-' {
        i += 1;
    }
    let int_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let int_digits = i - int_start;
    if i < b.len() && b[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let frac_digits = i - frac_start;
        if int_digits == 0 && frac_digits == 0 {
            return false;
        }
        if i < b.len() && (b[i] == b'e' || b[i] == b'E') {
            i += 1;
            if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
                i += 1;
            }
            let exp_start = i;
            while i < b.len() && b[i].is_ascii_digit() {
                i += 1;
            }
            if i == exp_start {
                return false;
            }
        }
        i == b.len()
    } else if i < b.len() && (b[i] == b'e' || b[i] == b'E') && int_digits > 0 {
        i += 1;
        if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
            i += 1;
        }
        let exp_start = i;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        i != exp_start && i == b.len()
    } else {
        false
    }
}

fn infer_cell(value: &str) -> Data {
    let s = value.trim();
    if s.is_empty() {
        return Data::Null;
    }
    match s.to_ascii_lowercase().as_str() {
        "true" => return Data::Bool(true),
        "false" => return Data::Bool(false),
        "null" | "none" => return Data::Null,
        _ => {}
    }
    if is_int_literal(s) {
        if let Ok(i) = s.parse::<i64>() {
            return Data::Num(i.into());
        }
        if let Ok(u) = s.parse::<u64>() {
            return Data::Num(u.into());
        }
    }
    if looks_like_float(s) {
        if let Ok(f) = s.parse::<f64>() {
            if f.is_finite() {
                if let Some(n) = serde_json::Number::from_f64(f) {
                    return Data::Num(n);
                }
            }
        }
    }
    Data::Str(value.to_string())
}

fn load_structured(src: &str) -> Result<Data> {
    let ext = ext_of(src);
    let bytes = fs::read(src)?;
    let text = String::from_utf8_lossy(&bytes);
    let text = text.trim_start_matches('\u{feff}');
    match ext.as_str() {
        "json" => {
            if text.trim().is_empty() {
                return Ok(Data::Arr(Vec::new()));
            }
            Ok(serde_json::from_str::<Data>(text)?)
        }
        "yaml" | "yml" => {
            if text.trim().is_empty() {
                return Ok(Data::Null);
            }
            let yaml: serde_yaml::Value = serde_yaml::from_str(text)?;
            Ok(from_yaml_value(yaml))
        }
        "csv" | "tsv" => {
            let delimiter = if ext == "tsv" { b'\t' } else { b',' };
            let mut reader = csv::ReaderBuilder::new()
                .delimiter(delimiter)
                .has_headers(false)
                .flexible(true)
                .from_reader(text.as_bytes());
            let mut rows: Vec<Vec<String>> = Vec::new();
            for record in reader.records() {
                let record = record.map_err(|e| format!("CSV parse error: {e}"))?;
                if record.iter().any(|c| !c.trim().is_empty()) {
                    rows.push(record.iter().map(|c| c.to_string()).collect());
                }
            }
            if rows.is_empty() {
                return Ok(Data::Arr(Vec::new()));
            }
            let header: Vec<String> = rows[0].iter().map(|h| h.trim().to_string()).collect();
            let mut out = Vec::new();
            for row in rows.iter().skip(1) {
                let mut entries: Vec<(String, Data)> = Vec::new();
                for (i, key) in header.iter().enumerate() {
                    let cell = row.get(i).map(String::as_str).unwrap_or("");
                    let val = infer_cell(cell);
                    if let Some(pos) = entries.iter().position(|(k, _)| k == key) {
                        entries[pos].1 = val;
                    } else {
                        entries.push((key.clone(), val));
                    }
                }
                out.push(Data::Obj(entries));
            }
            Ok(Data::Arr(out))
        }
        other => Err(format!("Unsupported data file: .{other}").into()),
    }
}

fn flatten_object(entries: &[(String, Data)], prefix: &str, out: &mut Vec<(String, Data)>) {
    for (k, v) in entries {
        let key = if prefix.is_empty() {
            k.clone()
        } else {
            format!("{prefix}.{k}")
        };
        match v {
            Data::Obj(inner) if !inner.is_empty() => flatten_object(inner, &key, out),
            _ => out.push((key, v.clone())),
        }
    }
}

fn rows_from_data(data: &Data) -> (Vec<String>, Vec<Vec<Data>>) {
    match data {
        Data::Null => (Vec::new(), Vec::new()),
        Data::Obj(entries) => {
            if !entries.is_empty() {
                let all_arrays = entries
                    .iter()
                    .all(|(_, v)| matches!(v, Data::Arr(_)));
                if all_arrays {
                    let len = match &entries[0].1 {
                        Data::Arr(a) => a.len(),
                        _ => 0,
                    };
                    let same_len = entries
                        .iter()
                        .all(|(_, v)| matches!(v, Data::Arr(a) if a.len() == len));
                    if same_len {
                        let cols: Vec<String> =
                            entries.iter().map(|(k, _)| k.clone()).collect();
                        let mut rows = Vec::with_capacity(len);
                        for i in 0..len {
                            let mut row = Vec::with_capacity(entries.len());
                            for (_, v) in entries {
                                if let Data::Arr(a) = v {
                                    row.push(a[i].clone());
                                }
                            }
                            rows.push(row);
                        }
                        return (cols, rows);
                    }
                }
            }
            if entries.is_empty() {
                return (Vec::new(), Vec::new());
            }
            let mut flat = Vec::new();
            flatten_object(entries, "", &mut flat);
            let cols = flat.iter().map(|(k, _)| k.clone()).collect();
            let row = flat.into_iter().map(|(_, v)| v).collect();
            (cols, vec![row])
        }
        Data::Arr(items) => {
            if items.is_empty() {
                return (Vec::new(), Vec::new());
            }
            if items.iter().all(|it| matches!(it, Data::Obj(_))) {
                let mut flat_rows: Vec<Vec<(String, Data)>> = Vec::with_capacity(items.len());
                let mut cols: Vec<String> = Vec::new();
                for item in items {
                    let mut flat = Vec::new();
                    if let Data::Obj(entries) = item {
                        flatten_object(entries, "", &mut flat);
                    }
                    for (k, _) in &flat {
                        if !cols.contains(k) {
                            cols.push(k.clone());
                        }
                    }
                    flat_rows.push(flat);
                }
                let rows: Vec<Vec<Data>> = flat_rows
                    .into_iter()
                    .map(|flat| {
                        let mut row = vec![Data::Null; cols.len()];
                        for (k, v) in flat {
                            if let Some(pos) = cols.iter().position(|c| c == &k) {
                                row[pos] = v;
                            }
                        }
                        row
                    })
                    .collect();
                (cols, rows)
            } else {
                (
                    vec!["value".to_string()],
                    items.iter().map(|it| vec![it.clone()]).collect(),
                )
            }
        }
        other => (vec!["value".to_string()], vec![vec![other.clone()]]),
    }
}

fn cell_to_text(value: &Data) -> String {
    match value {
        Data::Null => String::new(),
        Data::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Data::Num(n) => n.to_string(),
        Data::Str(s) => s.clone(),
        Data::Arr(_) | Data::Obj(_) => {
            let mut s = String::new();
            write_json_compact(value, &mut s);
            s
        }
    }
}

/// Convert JSON, YAML, CSV or TSV to another structured format.
pub fn convert_data(src: &str, dst: &str, target: &str) -> Result<()> {
    let target = target.to_ascii_lowercase();
    let data = load_structured(src)?;
    let output: Vec<u8> = match target.as_str() {
        "json" => {
            let mut s = String::new();
            write_json_pretty(&data, 0, &mut s);
            s.push('\n');
            s.into_bytes()
        }
        "yaml" => {
            let yaml = to_yaml_value(&data);
            let mut s = serde_yaml::to_string(&yaml)?;
            if !s.ends_with('\n') {
                s.push('\n');
            }
            s.into_bytes()
        }
        "csv" | "tsv" => {
            let (cols, rows) = rows_from_data(&data);
            if cols.is_empty() {
                Vec::new()
            } else {
                let delimiter = if target == "tsv" { b'\t' } else { b',' };
                let mut writer = csv::WriterBuilder::new()
                    .delimiter(delimiter)
                    .terminator(csv::Terminator::CRLF)
                    .from_writer(Vec::new());
                writer.write_record(&cols)?;
                for row in rows {
                    let cells: Vec<String> = row.iter().map(cell_to_text).collect();
                    writer.write_record(&cells)?;
                }
                writer.flush()?;
                writer
                    .into_inner()
                    .map_err(|e| format!("CSV write error: {e}"))?
            }
        }
        other => return Err(format!("Unsupported data target: {other}").into()),
    };
    fs::write(dst, output)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// one-file dispatcher
// ---------------------------------------------------------------------------

fn same_file(src: &str, dst: &str) -> bool {
    if Path::new(src) == Path::new(dst) {
        return true;
    }
    match (fs::canonicalize(src), fs::canonicalize(dst)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Convert one file to `dst`, detecting the category from the source extension.
///
/// `quality` is `"high"`, `"balanced"` (default) or `"small"`.
pub fn convert_file(
    src: &str,
    dst: &str,
    target: &str,
    quality: &str,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    if !Path::new(src).is_file() {
        return Err("file not found".into());
    }
    let src_ext = ext_of(src);
    let target = target.to_ascii_lowercase();
    let category = category_of(&src_ext)
        .ok_or_else(|| format!("Unsupported source file type: .{src_ext}"))?;
    if !allowed_targets(category, &src_ext)
        .iter()
        .any(|t| t == &target)
    {
        return Err(format!("cannot convert .{src_ext} to {target}").into());
    }
    if same_file(src, dst) {
        return Err("source and destination are the same file".into());
    }
    if let Some(parent) = Path::new(dst).parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let quality = match quality {
        "high" | "small" => quality,
        _ => "balanced",
    };

    match category {
        "image" => {
            if let Some(cb) = progress.as_deref_mut() {
                cb(0.5, "Converting image...");
            }
            convert_image(src, dst, &target, quality)?;
            if let Some(cb) = progress.as_deref_mut() {
                cb(1.0, "Done");
            }
        }
        "audio" => convert_media(src, dst, &target, false, quality, progress)?,
        "video" => convert_media(src, dst, &target, true, quality, progress)?,
        "document" => {
            convert_document(src, dst, &target)?;
            if let Some(cb) = progress.as_deref_mut() {
                cb(1.0, "Done");
            }
        }
        "data" => {
            convert_data(src, dst, &target)?;
            if let Some(cb) = progress.as_deref_mut() {
                cb(1.0, "Done");
            }
        }
        other => return Err(format!("unknown category {other}").into()),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{Rgba, RgbaImage};

    fn s(path: &Path) -> &str {
        path.to_str().unwrap()
    }

    #[test]
    fn categories_and_targets() {
        assert_eq!(category_of("png"), Some("image"));
        assert_eq!(category_of(".JPG"), Some("image"));
        assert_eq!(category_of("mp3"), Some("audio"));
        assert_eq!(category_of("mp4"), Some("video"));
        assert_eq!(category_of("md"), Some("document"));
        assert_eq!(category_of("yaml"), Some("data"));
        assert_eq!(category_of("exe"), None);

        assert_eq!(
            allowed_targets("image", "png"),
            vec!["jpg", "jpeg", "webp", "bmp", "tiff", "gif", "ico", "tga"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(
            allowed_targets("images", ".jpg"),
            vec!["png", "jpeg", "webp", "bmp", "tiff", "gif", "ico", "tga"]
                .into_iter()
                .map(String::from)
                .collect::<Vec<_>>()
        );
        assert_eq!(allowed_targets("documents", "md"), vec!["pdf", "html"]);
        assert_eq!(allowed_targets("documents", "html"), vec!["pdf"]);
        assert_eq!(allowed_targets("documents", "txt"), vec!["pdf"]);
        assert_eq!(allowed_targets("data", "json"), vec!["yaml", "csv", "tsv"]);
        assert_eq!(allowed_targets("data", "csv"), vec!["json", "yaml", "tsv"]);
        assert_eq!(allowed_targets("data", "tsv"), vec!["json", "yaml", "csv"]);
        assert_eq!(allowed_targets("data", "yaml"), vec!["json", "csv", "tsv"]);
        let vt = allowed_targets("video", "mp4");
        assert!(vt.contains(&"webm".to_string()));
        assert!(vt.contains(&"mp3".to_string()));
        assert!(!vt.contains(&"mp4".to_string()));
        assert_eq!(allowed_targets("audio", "mp3")[0], "wav");
        assert!(allowed_targets("audio", "aif").contains(&"aiff".to_string()));

        assert_eq!(default_target_for("image", "png"), "jpg");
        assert_eq!(default_target_for("images", "webp"), "png");
        assert_eq!(default_target_for("audio", "wav"), "mp3");
        assert_eq!(default_target_for("documents", "md"), "pdf");
        assert_eq!(default_target_for("data", "json"), "yaml");
    }

    #[test]
    fn unique_output_appends_counter() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("out.png");
        assert_eq!(unique_output(s(&base), false), s(&base));
        fs::write(&base, b"x").unwrap();
        let one = unique_output(s(&base), false);
        assert!(one.ends_with("out (1).png"));
        assert_eq!(unique_output(s(&base), true), s(&base));
        fs::write(&one, b"x").unwrap();
        let two = unique_output(s(&base), false);
        assert!(two.ends_with("out (2).png"));
    }

    #[test]
    fn image_conversions_png_to_jpg_webp_and_alpha() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("pic.png");
        let mut img = RgbaImage::new(4, 2);
        for p in img.pixels_mut() {
            *p = Rgba([255, 0, 0, 0]); // fully transparent red
        }
        img.put_pixel(0, 0, Rgba([10, 20, 30, 255]));
        img.save(&src).unwrap();

        let jpg = dir.path().join("pic.jpg");
        convert_file(s(&src), s(&jpg), "jpg", "high", None).unwrap();
        let dec = image::open(&jpg).unwrap();
        assert_eq!((dec.width(), dec.height()), (4, 2));
        let px = dec.to_rgb8().get_pixel(3, 1).0;
        assert!(px[0] > 240 && px[1] > 240 && px[2] > 240, "alpha should flatten on white: {px:?}");
        let px0 = dec.to_rgb8().get_pixel(0, 0).0;
        assert!(px0[0] < 40 && px0[1] < 40 && px0[2] < 50);

        let webp = dir.path().join("pic.webp");
        convert_file(s(&src), s(&webp), "webp", "balanced", None).unwrap();
        let dec = image::open(&webp).unwrap();
        assert_eq!((dec.width(), dec.height()), (4, 2));

        // Keep alpha in PNG.
        let png = dir.path().join("copy.png");
        // Use bmp -> png so target differs from source ext.
        let bmp = dir.path().join("pic.bmp");
        convert_file(s(&src), s(&bmp), "bmp", "balanced", None).unwrap();
        convert_file(s(&bmp), s(&png), "png", "balanced", None).unwrap();
        let dec = image::open(&png).unwrap();
        assert_eq!((dec.width(), dec.height()), (4, 2));

        // GIF / ICO / TGA / TIFF / BMP all encode.
        for target in ["gif", "ico", "tga", "tiff", "bmp"] {
            let out = dir.path().join(format!("out.{target}"));
            let q = if target == "bmp" { "small" } else { "balanced" };
            convert_image(s(&src), s(&out), target, q).unwrap();
            let meta = fs::metadata(&out).unwrap();
            assert!(meta.len() > 0, "empty {target}");
            assert!(image::open(&out).is_ok(), "cannot reopen {target}");
        }

        // Unsupported target is a clean error.
        let bad = dir.path().join("bad.pdf");
        assert!(convert_image(s(&src), s(&bad), "pdf", "balanced").is_err());
    }

    #[test]
    fn ico_is_padded_square_and_limited_to_256() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("wide.png");
        let img = RgbaImage::from_pixel(300, 100, Rgba([1, 2, 3, 255]));
        img.save(&src).unwrap();
        let dst = dir.path().join("wide.ico");
        convert_image(s(&src), s(&dst), "ico", "balanced").unwrap();
        let dec = image::open(&dst).unwrap();
        assert_eq!((dec.width(), dec.height()), (256, 256));
    }

    #[test]
    fn source_file_is_never_modified() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("a.png");
        RgbaImage::from_pixel(2, 2, Rgba([1, 2, 3, 255]))
            .save(&src)
            .unwrap();
        let before = fs::read(&src).unwrap();
        let err = convert_file(s(&src), s(&src), "jpg", "balanced", None);
        assert!(err.is_err());
        assert_eq!(fs::read(&src).unwrap(), before);
        // Disallowed conversion (png -> png) errors.
        let dst = dir.path().join("b.png");
        assert!(convert_file(s(&src), s(&dst), "png", "balanced", None).is_err());
    }

    #[test]
    fn data_json_csv_json_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("in.json");
        fs::write(
            &json,
            r#"[{"name":"Alice","age":30,"active":true,"score":1.5},{"name":"Bob","age":25,"active":false,"score":2.0}]"#,
        )
        .unwrap();
        let csv = dir.path().join("out.csv");
        convert_file(s(&json), s(&csv), "csv", "balanced", None).unwrap();
        let text = fs::read_to_string(&csv).unwrap();
        let first_line = text.lines().next().unwrap();
        assert_eq!(first_line.trim_end(), "name,age,active,score");

        let back = dir.path().join("back.json");
        convert_file(s(&csv), s(&back), "json", "balanced", None).unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&back).unwrap()).unwrap();
        let arr = parsed.as_array().unwrap();
        assert_eq!(arr.len(), 2);
        assert_eq!(arr[0]["name"], "Alice");
        assert_eq!(arr[0]["age"], 30);
        assert_eq!(arr[0]["active"], true);
        assert_eq!(arr[0]["score"], 1.5);
        assert_eq!(arr[1]["active"], false);
        assert_eq!(arr[1]["score"], 2.0);

        let tsv = dir.path().join("out.tsv");
        convert_file(s(&csv), s(&tsv), "tsv", "balanced", None).unwrap();
        let tsv_text = fs::read_to_string(&tsv).unwrap();
        assert!(tsv_text.lines().next().unwrap().contains('\t'));
        let back2 = dir.path().join("back2.json");
        convert_file(s(&tsv), s(&back2), "json", "balanced", None).unwrap();
        let parsed2: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&back2).unwrap()).unwrap();
        assert_eq!(parsed2, parsed);
    }

    #[test]
    fn data_yaml_json_and_nested_flattening() {
        let dir = tempfile::tempdir().unwrap();
        let yaml = dir.path().join("in.yaml");
        fs::write(
            &yaml,
            "name: Widget\nprice: 9.5\ncount: 3\nenabled: true\ntags:\n  - a\n  - b\nnested:\n  x: 1\n  y: 2\n",
        )
        .unwrap();
        let json = dir.path().join("out.json");
        convert_file(s(&yaml), s(&json), "json", "balanced", None).unwrap();
        let text = fs::read_to_string(&json).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(parsed["name"], "Widget");
        assert_eq!(parsed["price"], 9.5);
        assert_eq!(parsed["count"], 3);
        assert_eq!(parsed["enabled"], true);
        assert_eq!(parsed["tags"][1], "b");
        assert_eq!(parsed["nested"]["y"], 2);

        let csv = dir.path().join("out.csv");
        convert_file(s(&yaml), s(&csv), "csv", "balanced", None).unwrap();
        let csv_text = fs::read_to_string(&csv).unwrap();
        let header = csv_text.lines().next().unwrap();
        assert!(header.contains("nested.x"), "header: {header}");
        assert!(header.contains("nested.y"), "header: {header}");

        // JSON -> YAML.
        let yaml2 = dir.path().join("out.yaml");
        convert_file(s(&json), s(&yaml2), "yaml", "balanced", None).unwrap();
        let backup = dir.path().join("back.json");
        convert_file(s(&yaml2), s(&backup), "json", "balanced", None).unwrap();
        let parsed_back: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&backup).unwrap()).unwrap();
        assert_eq!(parsed_back, parsed);
    }

    #[test]
    fn data_array_of_objects_uses_union_of_columns() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("rows.json");
        fs::write(&json, r#"[{"a":1,"b":{"c":"x"}},{"a":2,"d":null}]"#).unwrap();
        let csv = dir.path().join("rows.csv");
        convert_data(s(&json), s(&csv), "csv").unwrap();
        let text = fs::read_to_string(&csv).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0].trim_end(), "a,b.c,d");
        assert_eq!(lines[1].trim_end(), "1,x,");
        assert_eq!(lines[2].trim_end(), "2,,");
    }

    #[test]
    fn data_csv_type_inference() {
        let dir = tempfile::tempdir().unwrap();
        let csv = dir.path().join("in.csv");
        fs::write(
            &csv,
            "s,i,f,b,n,e\nhello,42,-3.5,TRUE,,007\n",
        )
        .unwrap();
        let json = dir.path().join("out.json");
        convert_data(s(&csv), s(&json), "json").unwrap();
        let parsed: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&json).unwrap()).unwrap();
        assert_eq!(parsed[0]["s"], "hello");
        assert_eq!(parsed[0]["i"], 42);
        assert_eq!(parsed[0]["f"], -3.5);
        assert_eq!(parsed[0]["b"], true);
        assert_eq!(parsed[0]["n"], serde_json::Value::Null);
        // "007" is not an int literal per the original regex.
        assert_eq!(parsed[0]["e"], "007");
    }

    #[test]
    fn markdown_to_html_contains_structure() {
        let md = "# Heading\n\nSome **bold** and `code`.\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n- item\n";
        let html = markdown_to_html_body(md, "My <Doc>");
        assert!(html.starts_with("<!DOCTYPE html>"));
        assert!(html.contains("<title>My &lt;Doc&gt;</title>"));
        assert!(html.contains("<h1>Heading</h1>"));
        assert!(html.contains("<strong>bold</strong>"));
        assert!(html.contains("<code>code</code>"));
        assert!(html.contains("<table>"));
        assert!(html.contains("<li>item</li>"));
        assert!(html.contains("<style>"));

        let txt = text_to_html_document("a < b & c", "T");
        assert!(txt.contains("a &lt; b &amp; c"));
        assert!(txt.contains("<pre class=\"plain\">"));
    }

    #[test]
    fn document_conversions_md_html_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let md = dir.path().join("doc.md");
        fs::write(&md, "# Title\n\nHello **world**.\n\n- one\n- two\n").unwrap();
        let html = dir.path().join("doc.html");
        convert_file(s(&md), s(&html), "html", "balanced", None).unwrap();
        let html_text = fs::read_to_string(&html).unwrap();
        assert!(html_text.contains("<h1>Title</h1>"));

        let pdf_out = dir.path().join("doc.pdf");
        convert_file(s(&md), s(&pdf_out), "pdf", "balanced", None).unwrap();
        let bytes = fs::read(&pdf_out).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.contains("xref") && text.contains("trailer") && text.contains("%%EOF"));
        assert!(text.contains("Title"));
        assert!(text.contains("world"));

        let html_pdf = dir.path().join("fromhtml.pdf");
        convert_file(s(&html), s(&html_pdf), "pdf", "balanced", None).unwrap();
        assert!(fs::read(&html_pdf).unwrap().starts_with(b"%PDF-"));

        // HTML cannot be converted to HTML again.
        let html2 = dir.path().join("doc2.html");
        assert!(convert_file(s(&html), s(&html2), "html", "balanced", None).is_err());

        let txt = dir.path().join("notes.txt");
        fs::write(&txt, "line one\nline two\n").unwrap();
        let txt_pdf = dir.path().join("notes.pdf");
        convert_file(s(&txt), s(&txt_pdf), "pdf", "balanced", None).unwrap();
        let text = String::from_utf8_lossy(&fs::read(&txt_pdf).unwrap()).to_string();
        assert!(text.contains("(line one)"));
    }

    #[test]
    fn collect_folder_finds_and_sorts_files() {
        let dir = tempfile::tempdir().unwrap();
        fs::create_dir_all(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join("b.jpg"), b"x").unwrap();
        fs::write(dir.path().join("a.png"), b"x").unwrap();
        fs::write(dir.path().join("sub/c.PNG"), b"x").unwrap();
        fs::write(dir.path().join("sub/d.txt"), b"x").unwrap();
        fs::create_dir(dir.path().join("dir.png")).unwrap();

        let found = collect_folder(
            s(dir.path()),
            &["png".to_string(), ".JPG".to_string()],
            true,
        )
        .unwrap();
        assert_eq!(found.len(), 3);
        let mut sorted = found.clone();
        sorted.sort();
        assert_eq!(found, sorted);
        assert!(found.iter().any(|p| p.ends_with("a.png")));
        assert!(found.iter().any(|p| p.ends_with("b.jpg")));
        assert!(found.iter().any(|p| p.ends_with("c.PNG")));
        assert!(!found.iter().any(|p| p.ends_with("dir.png")));

        let shallow = collect_folder(s(dir.path()), &["png".to_string()], false).unwrap();
        assert_eq!(shallow.len(), 1);
        assert!(shallow[0].ends_with("a.png"));

        let none = collect_folder(s(dir.path()), &["mp3".to_string()], true).unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn media_audio_conversion_roundtrip() {
        if !ffmpeg::have_ffmpeg() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("tone.wav");
        let gen_args: Vec<String> = vec![
            "-f".into(),
            "lavfi".into(),
            "-i".into(),
            "sine=frequency=440:duration=0.4".into(),
            s(&wav).to_string(),
        ];
        if ffmpeg::run_ffmpeg(&gen_args, None, None).is_err() {
            return;
        }
        let mut progress_calls = 0usize;
        let mut cb = |f: f64, _m: &str| {
            if (0.0..=1.0).contains(&f) {
                progress_calls += 1;
            }
        };
        let mp3 = dir.path().join("tone.mp3");
        convert_file(s(&wav), s(&mp3), "mp3", "balanced", Some(&mut cb)).unwrap();
        assert!(fs::metadata(&mp3).unwrap().len() > 100);
        assert!(progress_calls > 0);

        let flac = dir.path().join("tone.flac");
        convert_file(s(&wav), s(&flac), "flac", "high", None).unwrap();
        assert!(fs::metadata(&flac).unwrap().len() > 100);

        // Direct convert_media with wrong target reports an error.
        let bad = dir.path().join("tone.xyz");
        assert!(convert_media(s(&wav), s(&bad), "xyz", false, "balanced", None).is_err());

        // Video -> audio extraction if ffmpeg can generate a tiny clip.
        let mp4 = dir.path().join("clip.mp4");
        let gen_video: Vec<String> = vec![
            "-f".into(),
            "lavfi".into(),
            "-i".into(),
            "testsrc=size=64x48:rate=10:duration=0.5".into(),
            "-f".into(),
            "lavfi".into(),
            "-i".into(),
            "sine=frequency=330:duration=0.5".into(),
            "-c:v".into(),
            "libx264".into(),
            "-pix_fmt".into(),
            "yuv420p".into(),
            "-c:a".into(),
            "aac".into(),
            "-shortest".into(),
            s(&mp4).to_string(),
        ];
        if ffmpeg::run_ffmpeg(&gen_video, None, None).is_ok() {
            let extracted = dir.path().join("extracted.m4a");
            convert_file(s(&mp4), s(&extracted), "m4a", "small", None).unwrap();
            assert!(fs::metadata(&extracted).unwrap().len() > 100);

            let gif = dir.path().join("clip.gif");
            convert_file(s(&mp4), s(&gif), "gif", "small", None).unwrap();
            let bytes = fs::read(&gif).unwrap();
            assert!(bytes.starts_with(b"GIF8"));
        }
    }
}
