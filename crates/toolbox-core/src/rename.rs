//! Bulk rename: preview and apply rule-based renames.
//!
//! Port of `toolbox/tools/rename.py` (planning and two-phase apply logic).

use std::fs;
use std::path::{Path, PathBuf};

use regex::RegexBuilder;
use serde::{Deserialize, Serialize};

/// Options controlling how file stems are rewritten.
///
/// `number_position` is `"end"` (default) or `"start"`. All fields have
/// defaults so partial JSON objects deserialize cleanly.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct RenameOptions {
    pub find: String,
    pub replace: String,
    /// Case sensitive find/replace (default `true`, like the original).
    pub case_sensitive: bool,
    pub prefix: String,
    pub suffix: String,
    pub numbering: bool,
    pub number_start: i64,
    pub number_step: i64,
    pub number_pad: usize,
    pub number_sep: String,
    /// `"end"` or `"start"`.
    pub number_position: String,
}

impl Default for RenameOptions {
    fn default() -> Self {
        Self {
            find: String::new(),
            replace: String::new(),
            case_sensitive: true,
            prefix: String::new(),
            suffix: String::new(),
            numbering: false,
            number_start: 1,
            number_step: 1,
            number_pad: 3,
            number_sep: "_".to_string(),
            number_position: "end".to_string(),
        }
    }
}

/// One planned rename. `old`/`new` are bare file names (not full paths).
///
/// `status` is `"ok"`, `"conflict"` or `"invalid"`. Unchanged files are
/// `"ok"` with `new == old`; they are skipped when applying.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct RenameRow {
    pub old: String,
    pub new: String,
    pub status: String,
    pub reason: Option<String>,
}

/// Python `os.path.splitext` for a bare file name. Leading dots do not start
/// an extension: `".bashrc"` → `(".bashrc", "")`, `"a.tar.gz"` →
/// `("a.tar", ".gz")`, `".config.json"` → `(".config", ".json")`.
fn split_ext(name: &str) -> (&str, &str) {
    match name.rfind('.') {
        Some(idx) if idx > 0 && name[..idx].chars().any(|c| c != '.') => {
            (&name[..idx], &name[idx..])
        }
        _ => (name, ""),
    }
}

/// Compute the new stem for one file.
///
/// `number` is the number to use when numbering is enabled.
pub fn new_stem_for(stem: &str, opts: &RenameOptions, number: i64) -> String {
    let replaced = if opts.find.is_empty() {
        stem.to_string()
    } else if opts.case_sensitive {
        stem.replace(&opts.find, &opts.replace)
    } else {
        let pattern = regex::escape(&opts.find);
        match RegexBuilder::new(&pattern)
            .case_insensitive(true)
            .build()
        {
            Ok(re) => re
                .replace_all(stem, regex::NoExpand(&opts.replace))
                .into_owned(),
            Err(_) => stem.to_string(),
        }
    };
    let mut base = format!("{}{}{}", opts.prefix, replaced, opts.suffix);
    if opts.numbering {
        let pad = opts.number_pad.clamp(1, 256);
        let num = format!("{:0width$}", number, width = pad);
        if matches!(
            opts.number_position.trim().to_ascii_lowercase().as_str(),
            "start" | "beginning" | "front"
        ) {
            base = format!("{num}{}{base}", opts.number_sep);
        } else {
            base = format!("{base}{}{num}", opts.number_sep);
        }
    }
    base
}

fn is_invalid_name(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() || name == "." || name == ".." || name.contains('/') || name.contains('\0')
    {
        return true;
    }
    false
}

/// Compute new names for the files in `folder` and flag conflicts.
///
/// Only regular files directly inside `folder` are considered (no
/// subdirectories, no recursion), sorted case-insensitively by name. Stale
/// `.toolbox_rename_*` temporary files are skipped.
///
/// Conflict rules mirror the original:
/// * invalid name (empty, `/`, NUL, `.`/`..`),
/// * duplicate target name among changed rows,
/// * target already exists as any file in the folder (even one being renamed
///   away in the same plan).
pub fn plan_renames(folder: &str, opts: &RenameOptions) -> crate::Result<Vec<RenameRow>> {
    let mut names: Vec<String> = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if !file_type.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(".toolbox_rename_") {
            continue;
        }
        names.push(name);
    }
    names.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b)));

    let existing: std::collections::HashSet<&str> = names.iter().map(|s| s.as_str()).collect();

    let mut rows: Vec<RenameRow> = Vec::with_capacity(names.len());
    for (i, name) in names.iter().enumerate() {
        let (stem, ext) = split_ext(name);
        let number = opts
            .number_start
            .saturating_add((i as i64).saturating_mul(opts.number_step));
        let new_stem = new_stem_for(stem, opts, number);
        let new_name = format!("{new_stem}{ext}");
        rows.push(RenameRow {
            old: name.clone(),
            new: new_name,
            status: "ok".to_string(),
            reason: None,
        });
    }

    let mut counts: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for row in &rows {
        if row.new != row.old {
            *counts.entry(row.new.clone()).or_insert(0) += 1;
        }
    }
    for row in &mut rows {
        if row.new == row.old {
            continue;
        }
        if is_invalid_name(&row.new) {
            row.status = "invalid".to_string();
            row.reason = Some("invalid name".to_string());
        } else if counts.get(row.new.as_str()).copied().unwrap_or(0) > 1 {
            row.status = "conflict".to_string();
            row.reason = Some("duplicate target name".to_string());
        } else if existing.contains(row.new.as_str()) {
            row.status = "conflict".to_string();
            row.reason = Some("file already exists".to_string());
        }
    }
    Ok(rows)
}

fn valid_file_name(name: &str) -> bool {
    !is_invalid_name(name) && !name.contains('\\')
}

/// Apply planned renames in `folder` using temporary names, so swaps and
/// case-only changes are safe.
///
/// Refuses (returns `Err`) if any row's status is not `"ok"`, or if an old/new
/// name is not a plain file name. Unchanged rows are skipped. Returns the
/// `(old, new)` pairs that were renamed. On any failure all completed moves
/// are rolled back (best effort) and an error is returned.
pub fn apply_renames(folder: &str, rows: &[RenameRow]) -> crate::Result<Vec<(String, String)>> {
    if let Some(bad) = rows.iter().find(|r| r.status != "ok") {
        return Err(format!(
            "Cannot apply renames: {} has status {} ({})",
            bad.old,
            bad.status,
            bad.reason.as_deref().unwrap_or("no reason")
        )
        .into());
    }
    for row in rows {
        if !valid_file_name(&row.old) || !valid_file_name(&row.new) {
            return Err(format!("Invalid file name in plan: {:?} → {:?}", row.old, row.new).into());
        }
    }
    let folder_path = Path::new(folder);
    if !folder_path.is_dir() {
        return Err(format!("Folder not found: {folder}").into());
    }

    let changed: Vec<&RenameRow> = rows.iter().filter(|r| r.old != r.new).collect();
    if changed.is_empty() {
        return Ok(Vec::new());
    }

    // Phase 1: move every source to a unique temporary name.
    let token = crate::crypto::random_token(6);
    let mut staged: Vec<(PathBuf, PathBuf, PathBuf, &RenameRow)> = Vec::new();
    let mk_tmp = |i: usize| -> PathBuf {
        let mut candidate = folder_path.join(format!(".toolbox_rename_{token}_{i}"));
        let mut attempt = 0;
        while candidate.exists() {
            attempt += 1;
            candidate = folder_path.join(format!(".toolbox_rename_{token}_{i}_{attempt}"));
        }
        candidate
    };

    for (i, row) in changed.iter().enumerate() {
        let old_path = folder_path.join(&row.old);
        let new_path = folder_path.join(&row.new);
        let tmp_path = mk_tmp(i);
        match fs::rename(&old_path, &tmp_path) {
            Ok(()) => staged.push((old_path, tmp_path, new_path, row)),
            Err(e) => {
                // Roll back anything already staged.
                for (old_p, tmp_p, _, _) in staged.iter().rev() {
                    let _ = fs::rename(tmp_p, old_p);
                }
                return Err(format!("Could not rename {}: {e}", row.old).into());
            }
        }
    }

    // Phase 2: move temporaries to their final names.
    for idx in 0..staged.len() {
        let (_old_path, tmp_path, new_path, row) = &staged[idx];
        if let Err(e) = fs::rename(tmp_path, new_path) {
            // Roll back: restore everything that has not yet been finalized,
            // and move already-finalized files back to their old names.
            for (j, (o, t, _n, _)) in staged.iter().enumerate().skip(idx).rev() {
                if j == idx {
                    let _ = fs::rename(t, o);
                } else if t.exists() && o.exists() {
                    let _ = fs::rename(t, o);
                }
            }
            for (o, t, n, _) in staged.iter().take(idx) {
                if n.exists() && !o.exists() {
                    let _ = fs::rename(n, o);
                }
                let _ = t; // temporary no longer exists for finalized rows
            }
            return Err(format!("Could not rename {} to {}: {e}", row.old, row.new).into());
        }
    }

    Ok(changed
        .iter()
        .map(|r| (r.old.clone(), r.new.clone()))
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| s.to_string()).collect()
    }

    fn make_files(dir: &Path, list: &[&str]) {
        for name in list {
            fs::write(dir.join(name), name.as_bytes()).unwrap();
        }
    }

    #[test]
    fn splitext_matches_python() {
        assert_eq!(split_ext("photo.tar.gz"), ("photo.tar", ".gz"));
        assert_eq!(split_ext("plain"), ("plain", ""));
        assert_eq!(split_ext(".bashrc"), (".bashrc", ""));
        assert_eq!(split_ext(".config.json"), (".config", ".json"));
        assert_eq!(split_ext("..foo"), ("..foo", ""));
        assert_eq!(split_ext("a."), ("a", "."));
        assert_eq!(split_ext(""), ("", ""));
    }

    #[test]
    fn new_stem_rules() {
        let opts = RenameOptions {
            find: "IMG".to_string(),
            replace: "photo".to_string(),
            prefix: "pre_".to_string(),
            suffix: "_suf".to_string(),
            ..Default::default()
        };
        assert_eq!(new_stem_for("IMG_001", &opts, 1), "pre_photo_001_suf");

        let opts = RenameOptions {
            find: "img".to_string(),
            replace: "x".to_string(),
            case_sensitive: false,
            ..Default::default()
        };
        assert_eq!(new_stem_for("IMG_img", &opts, 1), "x_x");
        let strict = RenameOptions {
            find: "img".to_string(),
            replace: "x".to_string(),
            ..Default::default()
        };
        assert_eq!(new_stem_for("IMG_img", &strict, 1), "IMG_x");

        let numbered = RenameOptions {
            numbering: true,
            number_pad: 3,
            number_sep: "-".to_string(),
            ..Default::default()
        };
        assert_eq!(new_stem_for("a", &numbered, 7), "a-007");
        let start_num = RenameOptions {
            number_position: "start".to_string(),
            ..numbered.clone()
        };
        assert_eq!(new_stem_for("a", &start_num, 7), "007-a");
        let small_pad = RenameOptions {
            number_pad: 0,
            ..numbered.clone()
        };
        assert_eq!(new_stem_for("a", &small_pad, 7), "a-7");
        let negative = RenameOptions {
            number_pad: 4,
            ..numbered.clone()
        };
        assert_eq!(new_stem_for("a", &negative, -5), "a--005");
    }

    #[test]
    fn options_defaults_and_partial_json() {
        let d = RenameOptions::default();
        assert!(d.case_sensitive);
        assert_eq!(d.number_sep, "_");
        assert_eq!(d.number_pad, 3);
        assert_eq!(d.number_position, "end");
        assert_eq!(d.number_start, 1);
        assert_eq!(d.number_step, 1);
        assert!(!d.numbering);
        let parsed: RenameOptions =
            serde_json::from_str(r#"{"find":"a","replace":"b","numbering":true}"#).unwrap();
        assert_eq!(parsed.find, "a");
        assert_eq!(parsed.replace, "b");
        assert!(parsed.numbering);
        assert!(parsed.case_sensitive);
        assert_eq!(parsed.number_pad, 3);
    }

    #[test]
    fn plan_sorts_numbers_and_keeps_extensions() {
        let dir = tempfile::tempdir().unwrap();
        make_files(dir.path(), &["b.txt", "A.txt", "c.md"]);
        fs::create_dir(dir.path().join("sub")).unwrap();
        fs::write(dir.path().join(".toolbox_rename_old_1"), b"tmp").unwrap();
        let opts = RenameOptions {
            find: "a".to_string(),
            replace: "z".to_string(),
            case_sensitive: false,
            numbering: true,
            number_start: 10,
            number_step: 5,
            number_pad: 2,
            ..Default::default()
        };
        let rows = plan_renames(&dir.path().to_string_lossy(), &opts).unwrap();
        let olds: Vec<_> = rows.iter().map(|r| r.old.as_str()).collect();
        assert_eq!(olds, vec!["A.txt", "b.txt", "c.md"]);
        let news: Vec<_> = rows.iter().map(|r| r.new.as_str()).collect();
        assert_eq!(news, vec!["z_10.txt", "b_15.txt", "c_20.md"]);
        assert!(rows.iter().all(|r| r.status == "ok" && r.reason.is_none()));
    }

    #[test]
    fn plan_flags_conflicts_and_invalid() {
        let dir = tempfile::tempdir().unwrap();
        make_files(dir.path(), &["a1.txt", "a2.txt"]);
        // Both become "a.txt" → duplicate target.
        let opts = RenameOptions {
            find: "1".to_string(),
            replace: "".to_string(),
            ..Default::default()
        };
        let rows = plan_renames(&dir.path().to_string_lossy(), &opts).unwrap();
        // a1.txt -> a.txt (new), a2.txt unchanged.
        assert_eq!(rows[0].new, "a.txt");
        assert_eq!(rows[0].status, "ok");

        // Replace digits so both collide: find "a" replace "x":
        make_files(dir.path(), &["a1.txt", "a2.txt"]);
        let opts = RenameOptions {
            find: "1".to_string(),
            replace: "2".to_string(),
            ..Default::default()
        };
        let rows = plan_renames(&dir.path().to_string_lossy(), &opts).unwrap();
        // a1.txt -> a2.txt which exists (and a2.txt is unchanged).
        let row = rows.iter().find(|r| r.old == "a1.txt").unwrap();
        assert_eq!(row.status, "conflict");
        assert_eq!(row.reason.as_deref(), Some("file already exists"));

        // Duplicate among changed rows: both map to the same target.
        fs::remove_file(dir.path().join("a1.txt")).unwrap();
        fs::remove_file(dir.path().join("a2.txt")).unwrap();
        make_files(dir.path(), &["a.txt", "A.txt"]);
        let opts3 = RenameOptions {
            find: "a".to_string(),
            replace: "z".to_string(),
            case_sensitive: false,
            ..Default::default()
        };
        let rows3 = plan_renames(&dir.path().to_string_lossy(), &opts3).unwrap();
        assert_eq!(rows3.iter().filter(|r| r.new == "z.txt").count(), 2);
        // Both changed, duplicate target:
        assert!(rows3.iter().all(|r| r.status == "conflict"
            && r.reason.as_deref() == Some("duplicate target name")));

        // Invalid name via prefix containing '/'.
        make_files(dir.path(), &["x.txt"]);
        let opts = RenameOptions {
            prefix: "bad/".to_string(),
            ..Default::default()
        };
        let rows = plan_renames(&dir.path().to_string_lossy(), &opts).unwrap();
        let row = rows.iter().find(|r| r.old == "x.txt").unwrap();
        assert_eq!(row.status, "invalid");
        assert_eq!(row.reason.as_deref(), Some("invalid name"));

        // Unchanged files are ok.
        let rows = plan_renames(&dir.path().to_string_lossy(), &RenameOptions::default()).unwrap();
        let row = rows.iter().find(|r| r.old == "x.txt").unwrap();
        assert_eq!(row.status, "ok");
        assert_eq!(row.new, "x.txt");
    }

    #[test]
    fn plan_errors_on_missing_folder() {
        assert!(plan_renames("/definitely/not/here", &RenameOptions::default()).is_err());
    }

    #[test]
    fn apply_renames_basic_and_skips_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        make_files(dir.path(), &["a.txt", "b.txt"]);
        let opts = RenameOptions {
            prefix: "new_".to_string(),
            find: "a".to_string(),
            replace: "x".to_string(),
            ..Default::default()
        };
        let folder = dir.path().to_string_lossy().to_string();
        let rows = plan_renames(&folder, &opts).unwrap();
        let done = apply_renames(&folder, &rows).unwrap();
        assert_eq!(
            done,
            vec![
                ("a.txt".to_string(), "new_x.txt".to_string()),
                ("b.txt".to_string(), "new_b.txt".to_string())
            ]
        );
        assert!(dir.path().join("new_x.txt").exists());
        assert!(dir.path().join("new_b.txt").exists());
        assert!(!dir.path().join("a.txt").exists());
        assert_eq!(
            fs::read_to_string(dir.path().join("new_x.txt")).unwrap(),
            "a.txt"
        );
    }

    #[test]
    fn apply_swaps_and_case_only() {
        let dir = tempfile::tempdir().unwrap();
        make_files(dir.path(), &["a.txt", "b.txt"]);
        fs::write(dir.path().join("a.txt"), b"content-a").unwrap();
        fs::write(dir.path().join("b.txt"), b"content-b").unwrap();
        let folder = dir.path().to_string_lossy().to_string();
        let rows = vec![
            RenameRow {
                old: "a.txt".into(),
                new: "b.txt".into(),
                status: "ok".into(),
                reason: None,
            },
            RenameRow {
                old: "b.txt".into(),
                new: "a.txt".into(),
                status: "ok".into(),
                reason: None,
            },
        ];
        let done = apply_renames(&folder, &rows).unwrap();
        assert_eq!(done.len(), 2);
        assert_eq!(fs::read(dir.path().join("a.txt")).unwrap(), b"content-b");
        assert_eq!(fs::read(dir.path().join("b.txt")).unwrap(), b"content-a");

        // Case-only change.
        let rows = vec![RenameRow {
            old: "a.txt".into(),
            new: "A.TXT".into(),
            status: "ok".into(),
            reason: None,
        }];
        apply_renames(&folder, &rows).unwrap();
        assert!(dir.path().join("A.TXT").exists());
        assert!(!dir.path().join("a.txt").exists());
        assert_eq!(fs::read(dir.path().join("A.TXT")).unwrap(), b"content-b");
        // No leftover temp files.
        let leftovers: Vec<_> = fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.starts_with(".toolbox_rename_"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn apply_refuses_conflicts_and_duplicates() {
        let dir = tempfile::tempdir().unwrap();
        make_files(dir.path(), &["a.txt", "b.txt"]);
        let folder = dir.path().to_string_lossy().to_string();

        let conflict_rows = vec![
            RenameRow {
                old: "a.txt".into(),
                new: "b.txt".into(),
                status: "conflict".into(),
                reason: Some("file already exists".into()),
            },
            RenameRow {
                old: "b.txt".into(),
                new: "c.txt".into(),
                status: "ok".into(),
                reason: None,
            },
        ];
        assert!(apply_renames(&folder, &conflict_rows).is_err());
        assert!(dir.path().join("a.txt").exists());
        assert!(dir.path().join("b.txt").exists());
        assert!(!dir.path().join("c.txt").exists());

        // Duplicate targets flagged by the planner are refused.
        fs::remove_file(dir.path().join("a.txt")).unwrap();
        fs::remove_file(dir.path().join("b.txt")).unwrap();
        make_files(dir.path(), &["a.txt", "A.txt"]);
        let opts = RenameOptions {
            find: "a".to_string(),
            replace: "z".to_string(),
            case_sensitive: false,
            ..Default::default()
        };
        let rows = plan_renames(&folder, &opts).unwrap();
        assert!(rows.iter().any(|r| r.status == "conflict"));
        assert!(apply_renames(&folder, &rows).is_err());
        assert!(dir.path().join("a.txt").exists());
        assert!(dir.path().join("A.txt").exists());
        assert!(!dir.path().join("z.txt").exists());

        // Missing source file causes failure and rollback of other staged files.
        fs::remove_file(dir.path().join("A.txt")).unwrap();
        let rows = vec![
            RenameRow {
                old: "a.txt".into(),
                new: "x.txt".into(),
                status: "ok".into(),
                reason: None,
            },
            RenameRow {
                old: "missing.txt".into(),
                new: "y.txt".into(),
                status: "ok".into(),
                reason: None,
            },
        ];
        assert!(apply_renames(&folder, &rows).is_err());
        assert!(dir.path().join("a.txt").exists());
        assert!(!dir.path().join("x.txt").exists());
        assert!(!dir.path().join("y.txt").exists());
    }

    #[test]
    fn apply_rejects_path_traversal() {
        let dir = tempfile::tempdir().unwrap();
        make_files(dir.path(), &["a.txt"]);
        let folder = dir.path().to_string_lossy().to_string();
        let rows = vec![RenameRow {
            old: "a.txt".into(),
            new: "../escape.txt".into(),
            status: "ok".into(),
            reason: None,
        }];
        assert!(apply_renames(&folder, &rows).is_err());
        assert!(dir.path().join("a.txt").exists());
    }
}
