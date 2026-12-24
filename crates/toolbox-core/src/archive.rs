//! Archive tool: create, list and extract ZIP / TAR(.gz) archives safely.
//!
//! Ported from `toolbox/tools/archive.py`. Path-traversal members are rejected
//! before anything is written, symlink/device members are skipped on extract.
//! `.tar.bz2`/`.tar.xz` are recognised but unsupported in this build because
//! only deflate/gzip compression crates are linked in.

use crate::Result;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use serde::Serialize;
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use walkdir::WalkDir;

/// A single member of an archive.
#[derive(Clone, Debug, Serialize)]
pub struct ArchiveEntry {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

/// Detect the archive kind from a path's extension.
///
/// Returns `"zip"`, `"tar"`, `"tar.gz"`, `"tar.bz2"`, `"tar.xz"` or
/// `"unknown"`.
pub fn archive_kind(path: &str) -> &'static str {
    let lower = path.to_ascii_lowercase();
    if lower.ends_with(".zip") {
        "zip"
    } else if lower.ends_with(".tar.gz") || lower.ends_with(".tgz") {
        "tar.gz"
    } else if lower.ends_with(".tar.bz2") || lower.ends_with(".tbz2") {
        "tar.bz2"
    } else if lower.ends_with(".tar.xz") || lower.ends_with(".txz") {
        "tar.xz"
    } else if lower.ends_with(".tar") {
        "tar"
    } else {
        "unknown"
    }
}

fn unsupported(kind: &str) -> String {
    format!(
        "Archive type '{kind}' is not supported in this build (bzip2/xz compression is not compiled in); use .zip, .tar or .tar.gz"
    )
}

fn expand_tilde(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(rest);
        }
    } else if path == "~" {
        if let Some(home) = dirs::home_dir() {
            return home;
        }
    }
    PathBuf::from(path)
}

fn abs_path(path: &Path) -> PathBuf {
    if let Ok(p) = fs::canonicalize(path) {
        return p;
    }
    if let Ok(p) = std::path::absolute(path) {
        return p;
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

fn collect_entries(sources: &[String], dest: &str) -> Result<Vec<(PathBuf, String)>> {
    let dest_abs = abs_path(Path::new(dest));
    let mut entries: Vec<(PathBuf, String)> = Vec::new();
    for src in sources {
        let src_path = expand_tilde(src);
        let src_abs = abs_path(&src_path);
        if !src_abs.exists() {
            return Err(format!("Input not found: {src}").into());
        }
        if src_abs.is_file() {
            if src_abs != dest_abs {
                let name = src_abs
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".to_string());
                entries.push((src_abs, name));
            }
            continue;
        }
        let base = src_abs
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "folder".to_string());
        for entry in WalkDir::new(&src_abs).into_iter().filter_entry(|e| {
            e.path() == src_abs || abs_path(e.path()) != dest_abs
        }) {
            let entry = match entry {
                Ok(e) => e,
                Err(_) => continue,
            };
            if !entry.file_type().is_file() {
                continue;
            }
            let full = abs_path(entry.path());
            if full == dest_abs {
                continue;
            }
            let rel = entry
                .path()
                .strip_prefix(&src_abs)
                .unwrap_or(entry.path());
            let rel_str = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy().to_string())
                .collect::<Vec<_>>()
                .join("/");
            entries.push((entry.path().to_path_buf(), format!("{base}/{rel_str}")));
        }
    }
    entries.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(entries)
}

fn tick(
    progress: &mut Option<&mut dyn FnMut(f64, &str)>,
    done: &mut u64,
    total: u64,
    extra: u64,
    last_pct: &mut i32,
) {
    *done += extra;
    if let Some(cb) = progress.as_mut() {
        let pct = ((*done as f64 * 100.0 / total.max(1) as f64) as i32).min(99);
        if pct != *last_pct {
            *last_pct = pct;
            cb((pct as f64 / 100.0).clamp(0.0, 1.0), "Archiving...");
        }
    }
}

/// Create a zip/tar/tar.gz archive from files and folders.
pub fn create_archive(
    sources: &[String],
    dest: &str,
    kind: &str,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<()> {
    if sources.is_empty() {
        return Err("Add at least one file or folder".into());
    }
    if dest.is_empty() {
        return Err("Choose where to save the archive".into());
    }
    let effective = if kind.trim().is_empty() || kind.eq_ignore_ascii_case("auto") {
        archive_kind(dest)
    } else {
        let k = kind.trim().to_ascii_lowercase();
        match k.as_str() {
            "zip" => "zip",
            "tar" => "tar",
            "tar.gz" | "tgz" => "tar.gz",
            "tar.bz2" | "tbz2" => "tar.bz2",
            "tar.xz" | "txz" => "tar.xz",
            other => {
                return Err(format!(
                    "Unsupported archive type '{other}' — use .zip, .tar, .tar.gz, .tar.bz2 or .tar.xz"
                )
                .into())
            }
        }
    };
    if effective == "tar.bz2" || effective == "tar.xz" || effective == "unknown" {
        return Err(unsupported(effective).into());
    }
    let entries = collect_entries(sources, dest)?;
    if entries.is_empty() {
        return Err("Nothing to archive (only the destination file was selected)".into());
    }
    let dest_path = Path::new(dest);
    if let Some(parent) = dest_path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let total: u64 = entries
        .iter()
        .map(|(p, _)| fs::metadata(p).map(|m| m.len()).unwrap_or(0))
        .sum::<u64>()
        .max(1);
    let mut done = 0u64;
    let mut last_pct = -1i32;

    match effective {
        "zip" => {
            let file = File::create(dest_path)?;
            let mut zw = zip::ZipWriter::new(file);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            for (path, arcname) in &entries {
                let mut src = File::open(path)?;
                let size = src.metadata().map(|m| m.len()).unwrap_or(0);
                zw.start_file(arcname.as_str(), options)
                    .map_err(|e| format!("Could not add {arcname}: {e}"))?;
                io::copy(&mut src, &mut zw)?;
                tick(&mut progress, &mut done, total, size, &mut last_pct);
            }
            zw.finish()
                .map_err(|e| format!("Could not finish archive: {e}"))?;
        }
        "tar" => {
            let file = File::create(dest_path)?;
            let mut file = write_tar(file, &entries, &mut progress, &mut done, total, &mut last_pct)?;
            file.flush()?;
        }
        "tar.gz" => {
            let file = File::create(dest_path)?;
            let enc = GzEncoder::new(file, Compression::default());
            let enc = write_tar(enc, &entries, &mut progress, &mut done, total, &mut last_pct)?;
            enc.finish()?;
        }
        other => return Err(unsupported(other).into()),
    }
    if let Some(cb) = progress.as_mut() {
        cb(1.0, "Done");
    }
    Ok(())
}

fn write_tar<W: Write>(
    writer: W,
    entries: &[(PathBuf, String)],
    progress: &mut Option<&mut dyn FnMut(f64, &str)>,
    done: &mut u64,
    total: u64,
    last_pct: &mut i32,
) -> Result<W> {
    let mut builder = tar::Builder::new(writer);
    for (path, arcname) in entries {
        let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
        builder
            .append_path_with_name(path, arcname)
            .map_err(|e| format!("Could not add {arcname}: {e}"))?;
        tick(progress, done, total, size, last_pct);
    }
    let writer = builder.into_inner()?;
    Ok(writer)
}

/// List the members of an archive.
pub fn list_archive(path: &str) -> Result<Vec<ArchiveEntry>> {
    if !Path::new(path).is_file() {
        return Err(format!("Archive not found: {path}").into());
    }
    let kind = archive_kind(path);
    let mut items = Vec::new();
    match kind {
        "zip" => {
            let file = File::open(path)?;
            let mut archive =
                zip::ZipArchive::new(file).map_err(|e| format!("Could not read zip: {e}"))?;
            for i in 0..archive.len() {
                let entry = archive
                    .by_index(i)
                    .map_err(|e| format!("Could not read zip entry: {e}"))?;
                items.push(ArchiveEntry {
                    name: entry.name().to_string(),
                    size: entry.size(),
                    is_dir: entry.is_dir(),
                });
            }
        }
        "tar" => {
            let file = File::open(path)?;
            list_tar(file, &mut items)?;
        }
        "tar.gz" => {
            let file = File::open(path)?;
            list_tar(GzDecoder::new(file), &mut items)?;
        }
        "tar.bz2" | "tar.xz" => return Err(unsupported(kind).into()),
        _ => {
            return Err(
                "Unsupported archive type — use .zip, .tar, .tar.gz/.tgz, .tar.bz2 or .tar.xz"
                    .into(),
            )
        }
    }
    Ok(items)
}

fn list_tar<R: Read>(reader: R, items: &mut Vec<ArchiveEntry>) -> Result<()> {
    let mut archive = tar::Archive::new(reader);
    let entries = archive
        .entries()
        .map_err(|e| format!("Could not read tar: {e}"))?;
    for entry in entries {
        let entry = entry.map_err(|e| format!("Could not read tar entry: {e}"))?;
        let path = entry
            .path()
            .map_err(|e| format!("Invalid tar entry path: {e}"))?;
        let header = entry.header();
        items.push(ArchiveEntry {
            name: path.to_string_lossy().replace('\\', "/"),
            size: header.size().unwrap_or(0),
            is_dir: header.entry_type().is_dir(),
        });
    }
    Ok(())
}

/// Resolve an archive member inside *dest_dir*, rejecting traversal/absolute
/// paths. Lexical resolution mirrors the original `_safe_target`.
pub fn safe_target(dest_dir: &Path, member: &Path) -> Result<PathBuf> {
    let mut parts: Vec<std::ffi::OsString> = Vec::new();
    for comp in member.components() {
        match comp {
            Component::Normal(part) => {
                let s = part.to_string_lossy();
                if s == "." || s.is_empty() {
                    continue;
                }
                parts.push(part.to_os_string());
            }
            Component::CurDir => {}
            Component::ParentDir => {
                if parts.pop().is_none() {
                    return Err(format!(
                        "Refusing unsafe archive path: {:?}",
                        member.to_string_lossy()
                    )
                    .into());
                }
            }
            Component::RootDir | Component::Prefix(_) => {
                return Err(format!(
                    "Refusing unsafe archive path: {:?}",
                    member.to_string_lossy()
                )
                .into())
            }
        }
    }
    if parts.is_empty() {
        return Err(format!(
            "Refusing unsafe archive path: {:?}",
            member.to_string_lossy()
        )
        .into());
    }
    let mut target = dest_dir.to_path_buf();
    for part in parts {
        target.push(part);
    }
    Ok(target)
}

/// Safely extract an archive into *dest_dir*; returns the number of files
/// extracted (directories are not counted).
pub fn extract_archive(
    src: &str,
    dest_dir: &str,
    mut progress: Option<&mut dyn FnMut(f64, &str)>,
) -> Result<usize> {
    let src_path = Path::new(src);
    if !src_path.is_file() {
        return Err(format!("Archive not found: {src}").into());
    }
    let kind = archive_kind(src);
    let dest = Path::new(dest_dir);
    fs::create_dir_all(dest)?;
    let mut count = 0usize;
    match kind {
        "zip" => {
            let file = File::open(src_path)?;
            let mut archive =
                zip::ZipArchive::new(file).map_err(|e| format!("Could not read zip: {e}"))?;
            let total = archive.len().max(1);
            for i in 0..archive.len() {
                let mut entry = archive
                    .by_index(i)
                    .map_err(|e| format!("Could not read zip entry: {e}"))?;
                let name = entry.name().to_string();
                let member = Path::new(&name);
                let target = safe_target(dest, member)?;
                // Refuse symlinks entirely (they can redirect writes elsewhere).
                let mode = entry.unix_mode().unwrap_or(0) & 0o170000;
                if mode == 0o120000 {
                    continue;
                }
                if entry.is_dir() || name.ends_with('/') {
                    fs::create_dir_all(&target)?;
                } else {
                    if let Some(parent) = target.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    let mut out = File::create(&target)?;
                    io::copy(&mut entry, &mut out)?;
                    count += 1;
                }
                if let Some(cb) = progress.as_mut() {
                    let frac = ((i + 1) as f64 / total as f64).clamp(0.0, 1.0);
                    cb(frac.min(0.99), "Extracting...");
                }
            }
        }
        "tar" => {
            let file = File::open(src_path)?;
            count = extract_tar(file, dest, &mut progress)?;
        }
        "tar.gz" => {
            let file = File::open(src_path)?;
            count = extract_tar(GzDecoder::new(file), dest, &mut progress)?;
        }
        "tar.bz2" | "tar.xz" => return Err(unsupported(kind).into()),
        _ => {
            return Err(
                "Unsupported archive type — use .zip, .tar, .tar.gz/.tgz, .tar.bz2 or .tar.xz"
                    .into(),
            )
        }
    }
    if let Some(cb) = progress.as_mut() {
        cb(1.0, "Done");
    }
    Ok(count)
}

fn extract_tar<R: Read>(
    reader: R,
    dest: &Path,
    progress: &mut Option<&mut dyn FnMut(f64, &str)>,
) -> Result<usize> {
    let mut archive = tar::Archive::new(reader);
    let mut entries = archive
        .entries()
        .map_err(|e| format!("Could not read tar: {e}"))?;
    let mut count = 0usize;
    let mut idx = 0usize;
    while let Some(entry) = entries.next() {
        let mut entry = entry.map_err(|e| format!("Could not read tar entry: {e}"))?;
        idx += 1;
        let entry_type = entry.header().entry_type();
        // Skip symlinks, hard links, devices and other special members.
        if entry_type.is_symlink()
            || entry_type.is_hard_link()
            || entry_type.is_block_special()
            || entry_type.is_character_special()
            || entry_type.is_fifo()
        {
            continue;
        }
        let path = entry
            .path()
            .map_err(|e| format!("Invalid tar entry path: {e}"))?
            .into_owned();
        let target = safe_target(dest, &path)?;
        if entry_type.is_dir() {
            fs::create_dir_all(&target)?;
        } else if entry_type.is_file() {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = File::create(&target)?;
            io::copy(&mut entry, &mut out)?;
            count += 1;
        }
        if let Some(cb) = progress.as_mut() {
            let frac = (1.0 - 1.0 / (idx as f64 + 2.0)).min(0.99);
            cb(frac, "Extracting...");
        }
    }
    Ok(count)
}

/// Format a byte count into a short human-readable size.
pub fn human_size(size: f64) -> String {
    let mut value = size;
    for unit in ["B", "KB", "MB", "GB", "TB"] {
        if value < 1024.0 || unit == "TB" {
            return if unit == "B" {
                format!("{value:.0} {unit}")
            } else {
                format!("{value:.1} {unit}")
            };
        }
        value /= 1024.0;
    }
    format!("{value:.1} TB")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn sample_tree(dir: &Path) -> String {
        let src = dir.join("folder");
        fs::create_dir_all(src.join("sub")).unwrap();
        fs::write(src.join("a.txt"), b"hello world").unwrap();
        fs::write(src.join("sub").join("b.txt"), b"nested").unwrap();
        let solo = dir.join("solo.txt");
        fs::write(&solo, b"solo file").unwrap();
        solo.to_string_lossy().to_string()
    }

    fn round_trip(ext: &str, expected_kind: &str) {
        let tmp = tempfile::tempdir().unwrap();
        let solo = sample_tree(tmp.path());
        let folder = tmp.path().join("folder").to_string_lossy().to_string();
        let dest = tmp.path().join(format!("out.{ext}"));
        let dest_s = dest.to_string_lossy().to_string();
        assert_eq!(archive_kind(&dest_s), expected_kind);
        let mut last = 0.0;
        create_archive(
            &[solo.clone(), folder],
            &dest_s,
            expected_kind,
            Some(&mut |f, _| last = f),
        )
        .unwrap();
        assert_eq!(last, 1.0);
        assert!(dest.metadata().unwrap().len() > 0);

        let entries = list_archive(&dest_s).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"solo.txt"), "{names:?}");
        assert!(names.contains(&"folder/a.txt"), "{names:?}");
        assert!(names.contains(&"folder/sub/b.txt"), "{names:?}");

        let out = tmp.path().join("extracted");
        let out_s = out.to_string_lossy().to_string();
        let n = extract_archive(&dest_s, &out_s, Some(&mut |_, _| {})).unwrap();
        assert_eq!(n, 3);
        assert_eq!(fs::read(out.join("solo.txt")).unwrap(), b"solo file");
        assert_eq!(fs::read(out.join("folder/a.txt")).unwrap(), b"hello world");
        assert_eq!(
            fs::read(out.join("folder/sub/b.txt")).unwrap(),
            b"nested"
        );
    }

    #[test]
    fn archive_kind_detects_extensions() {
        assert_eq!(archive_kind("a.zip"), "zip");
        assert_eq!(archive_kind("a.ZIP"), "zip");
        assert_eq!(archive_kind("a.tar"), "tar");
        assert_eq!(archive_kind("a.tar.gz"), "tar.gz");
        assert_eq!(archive_kind("a.tgz"), "tar.gz");
        assert_eq!(archive_kind("a.tar.bz2"), "tar.bz2");
        assert_eq!(archive_kind("a.tbz2"), "tar.bz2");
        assert_eq!(archive_kind("a.tar.xz"), "tar.xz");
        assert_eq!(archive_kind("a.txz"), "tar.xz");
        assert_eq!(archive_kind("a.rar"), "unknown");
        assert_eq!(archive_kind("a.txt"), "unknown");
    }

    #[test]
    fn zip_tar_and_targz_round_trip() {
        round_trip("zip", "zip");
        round_trip("tar", "tar");
        round_trip("tar.gz", "tar.gz");
    }

    #[test]
    fn unsupported_compression_is_clear() {
        let tmp = tempfile::tempdir().unwrap();
        let solo = sample_tree(tmp.path());
        for ext in ["tar.bz2", "tar.xz"] {
            let dest = tmp.path().join(format!("x.{ext}"));
            let err = create_archive(
                &[solo.clone()],
                &dest.to_string_lossy(),
                archive_kind(&dest.to_string_lossy()),
                None,
            )
            .unwrap_err()
            .to_string();
            assert!(err.contains("not supported in this build"), "{err}");
        }
        assert!(create_archive(&[], "x.zip", "zip", None).is_err());
    }

    #[test]
    fn zip_slip_entry_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let evil = tmp.path().join("evil.zip");
        {
            let file = File::create(&evil).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("../escape.txt", opts).unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }
        let out = tmp.path().join("out");
        let err = extract_archive(
            &evil.to_string_lossy(),
            &out.to_string_lossy(),
            None,
        )
        .unwrap_err()
        .to_string();
        assert!(err.contains("Refusing unsafe archive path"), "{err}");
        assert!(!tmp.path().join("escape.txt").exists());

        let abs = tmp.path().join("abs.zip");
        {
            let file = File::create(&abs).unwrap();
            let mut zw = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default();
            zw.start_file("/tmp/absolute.txt", opts).unwrap();
            zw.write_all(b"pwned").unwrap();
            zw.finish().unwrap();
        }
        let err = extract_archive(&abs.to_string_lossy(), &out.to_string_lossy(), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Refusing unsafe archive path"), "{err}");
    }

    #[test]
    fn tar_slip_entry_is_rejected() {
        let tmp = tempfile::tempdir().unwrap();
        let evil = tmp.path().join("evil.tar");
        {
            let file = File::create(&evil).unwrap();
            let mut builder = tar::Builder::new(file);
            let mut header = tar::Header::new_gnu();
            header.set_size(5);
            header.set_mode(0o644);
            header.set_cksum();
            // Build a header with a deliberate "../" path via set_path? tar
            // crate refuses; construct the raw name instead.
            let mut raw = header.clone();
            {
                let bytes = raw.as_mut_bytes();
                let name = b"../escape.txt";
                bytes[..name.len()].copy_from_slice(name);
                bytes[name.len()] = 0;
            }
            raw.set_cksum();
            builder.append(&raw, &b"pwned"[..]).unwrap();
            builder.finish().unwrap();
        }
        let out = tmp.path().join("out");
        let err = extract_archive(&evil.to_string_lossy(), &out.to_string_lossy(), None)
            .unwrap_err()
            .to_string();
        assert!(err.contains("Refusing unsafe archive path"), "{err}");
        assert!(!tmp.path().join("escape.txt").exists());
    }

    #[test]
    fn human_size_formats_like_original() {
        assert_eq!(human_size(0.0), "0 B");
        assert_eq!(human_size(1023.0), "1023 B");
        assert_eq!(human_size(1024.0), "1.0 KB");
        assert_eq!(human_size(1536.0), "1.5 KB");
        assert_eq!(human_size(1024.0 * 1024.0), "1.0 MB");
        assert_eq!(human_size(1024.0_f64.powi(4)), "1.0 TB");
        assert_eq!(human_size(1024.0_f64.powi(5)), "1024.0 TB");
    }
}
