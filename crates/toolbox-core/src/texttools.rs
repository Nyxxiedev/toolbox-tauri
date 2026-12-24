//! Text tools: case conversion, line sorting/cleaning, counting and find & replace.
//!
//! Port of `toolbox/tools/texttools.py` (pure logic only).

use regex::Regex;
use serde::Serialize;

/// Ordered list of transforms as `(label, op_id)`, mirroring `TRANSFORMS`.
const TRANSFORMS: &[(&str, &str)] = &[
    ("UPPERCASE", "upper"),
    ("lowercase", "lower"),
    ("Title Case", "title"),
    ("Sentence case", "sentence"),
    ("Reverse characters", "reverse"),
    ("Reverse line order", "reverse_lines"),
    ("Sort lines A→Z", "sort_lines"),
    ("Sort lines Z→A", "sort_lines_desc"),
    ("Remove duplicate lines", "unique_lines"),
    ("Strip whitespace around lines", "strip_lines"),
    ("Remove empty lines", "remove_empty"),
    ("snake_case", "snake"),
    ("kebab-case", "kebab"),
    ("Numbered lines", "numbered"),
];

/// All available transforms as `(op_id, label)` so the UI can list them.
pub fn text_ops() -> Vec<(String, String)> {
    TRANSFORMS
        .iter()
        .map(|(label, op)| (op.to_string(), label.to_string()))
        .collect()
}

/// Split text into lines like Python's `str.splitlines()` for the common
/// line endings (`\r\n`, `\n`, `\r`). A trailing line ending does not produce
/// an extra empty line.
fn split_lines(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'\r' {
            out.push(&text[start..i]);
            if i + 1 < bytes.len() && bytes[i + 1] == b'\n' {
                i += 2;
            } else {
                i += 1;
            }
            start = i;
        } else if bytes[i] == b'\n' {
            out.push(&text[start..i]);
            i += 1;
            start = i;
        } else {
            i += 1;
        }
    }
    if start < bytes.len() {
        out.push(&text[start..]);
    }
    out
}

/// Split words on non-alphanumeric characters and camelCase boundaries, like
/// the original `_words` helper.
fn words(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut prev: Option<char> = None;
    for c in text.chars() {
        let boundary = match (prev, c) {
            (Some(p), c2) if p.is_ascii_lowercase() || p.is_ascii_digit() => {
                c2.is_ascii_uppercase()
            }
            _ => false,
        };
        if boundary && !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        if c.is_ascii_alphanumeric() {
            current.push(c);
        } else if !current.is_empty() {
            out.push(std::mem::take(&mut current));
        }
        prev = Some(c);
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

/// Python-like `str.title()`: uppercase the first letter of each alphabetic
/// run and lowercase the rest.
fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut prev_is_alpha = false;
    for c in text.chars() {
        if c.is_alphabetic() {
            if prev_is_alpha {
                out.extend(c.to_lowercase());
            } else {
                out.extend(c.to_uppercase());
            }
            prev_is_alpha = true;
        } else {
            out.push(c);
            prev_is_alpha = false;
        }
    }
    out
}

fn sentence_case(text: &str) -> String {
    // (^\s*[a-zA-Z])|([.!?]\s+[a-zA-Z]) — uppercase the matched character.
    let re = Regex::new(r"^(\s*)([a-zA-Z])|([.!?]\s+)([a-zA-Z])").expect("valid regex");
    re.replace_all(text, |caps: &regex::Captures| {
        if let (Some(ws), Some(letter)) = (caps.get(1), caps.get(2)) {
            let mut s = String::with_capacity(caps[0].len());
            s.push_str(ws.as_str());
            s.push_str(&letter.as_str().to_uppercase());
            s
        } else {
            let ws = caps.get(3).map(|m| m.as_str()).unwrap_or("");
            let letter = caps.get(4).map(|m| m.as_str()).unwrap_or("");
            let mut s = String::with_capacity(caps[0].len());
            s.push_str(ws);
            s.push_str(&letter.to_uppercase());
            s
        }
    })
    .into_owned()
}

/// Apply a named text transformation (see [`text_ops`]).
///
/// An unknown or empty op returns the input unchanged. Use
/// [`try_transform_text`] when an error is preferred.
pub fn transform_text(text: &str, op: &str) -> String {
    if op.is_empty() {
        return text.to_string();
    }
    match op {
        "upper" => text.to_uppercase(),
        "lower" => text.to_lowercase(),
        "title" => title_case(text),
        "sentence" => sentence_case(text),
        "reverse" => text.chars().rev().collect(),
        "reverse_lines" => {
            let lines = split_lines(text);
            let mut out = lines
                .iter()
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            if text.ends_with('\n') {
                out.push('\n');
            }
            out
        }
        "sort_lines" => {
            let mut lines = split_lines(text);
            lines.sort_by_key(|l| l.to_lowercase());
            lines.join("\n")
        }
        "sort_lines_desc" => {
            let mut lines = split_lines(text);
            lines.sort_by(|a, b| b.to_lowercase().cmp(&a.to_lowercase()));
            lines.join("\n")
        }
        "unique_lines" => {
            let mut seen = std::collections::HashSet::new();
            let mut out = Vec::new();
            for line in split_lines(text) {
                if seen.insert(line.to_string()) {
                    out.push(line);
                }
            }
            out.join("\n")
        }
        "strip_lines" => split_lines(text)
            .iter()
            .map(|l| l.trim())
            .collect::<Vec<_>>()
            .join("\n"),
        "remove_empty" => split_lines(text)
            .iter()
            .filter(|l| !l.trim().is_empty())
            .cloned()
            .collect::<Vec<_>>()
            .join("\n"),
        "snake" => words(text)
            .iter()
            .map(|w| w.to_lowercase())
            .collect::<Vec<_>>()
            .join("_"),
        "kebab" => words(text)
            .iter()
            .map(|w| w.to_lowercase())
            .collect::<Vec<_>>()
            .join("-"),
        "numbered" => {
            let lines = split_lines(text);
            let width = lines.len().to_string().len();
            lines
                .iter()
                .enumerate()
                .map(|(i, line)| format!("{:>width$}. {}", i + 1, line, width = width))
                .collect::<Vec<_>>()
                .join("\n")
        }
        _ => text.to_string(),
    }
}

/// Like [`transform_text`], but returns an error for unknown transform ids.
pub fn try_transform_text(text: &str, op: &str) -> crate::Result<String> {
    if op.is_empty() || TRANSFORMS.iter().any(|(_, id)| *id == op) {
        Ok(transform_text(text, op))
    } else {
        Err(format!("Unknown text transform: {op}").into())
    }
}

/// Replace `find` with `replace`.
///
/// When `whole_word` is true, matches must be bounded by word boundaries.
/// When `find` is empty the text is returned unchanged.
pub fn replace_text(
    text: &str,
    find: &str,
    replace: &str,
    case_sensitive: bool,
    whole_word: bool,
) -> String {
    if find.is_empty() {
        return text.to_string();
    }
    let escaped = regex::escape(find);
    let mut pattern = String::new();
    if !case_sensitive {
        pattern.push_str("(?i)");
    }
    if whole_word {
        pattern.push_str(r"\b");
    }
    pattern.push_str(&escaped);
    if whole_word {
        pattern.push_str(r"\b");
    }
    match Regex::new(&pattern) {
        Ok(re) => re.replace_all(text, regex::NoExpand(replace)).into_owned(),
        Err(_) => text.to_string(),
    }
}

/// Full-featured replace returning `(new_text, replacements)`.
///
/// Mirrors the original `replace_text` options: literal or regex search,
/// case sensitivity. Invalid regex returns an error. This is an addition to
/// the required API so the UI can expose Regex + match count like the Python
/// page did.
pub fn replace_text_count(
    text: &str,
    find: &str,
    replace: &str,
    case_sensitive: bool,
    regex: bool,
) -> crate::Result<(String, usize)> {
    if find.is_empty() {
        return Ok((text.to_string(), 0));
    }
    let pattern = if regex {
        if case_sensitive {
            find.to_string()
        } else {
            format!("(?i){find}")
        }
    } else {
        let escaped = regex::escape(find);
        if case_sensitive {
            escaped
        } else {
            format!("(?i){escaped}")
        }
    };
    let re = Regex::new(&pattern).map_err(|e| format!("Invalid regular expression: {e}"))?;
    let count = re.find_iter(text).count();
    let out = re.replace_all(text, regex::NoExpand(replace)).into_owned();
    Ok((out, count))
}

/// Text statistics mirroring the original `count_text`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Counts {
    pub characters: usize,
    pub characters_no_spaces: usize,
    pub words: usize,
    pub lines: usize,
    pub sentences: usize,
}

/// Character, word, line and sentence counts.
pub fn count_text(text: &str) -> Counts {
    let words = text.split_whitespace().count();
    let lines = if text.is_empty() { 0 } else { split_lines(text).len() };
    let sentences = Regex::new(r"[.!?]+")
        .expect("valid regex")
        .split(text)
        .filter(|s| !s.trim().is_empty())
        .count();
    Counts {
        characters: text.chars().count(),
        characters_no_spaces: text.chars().filter(|c| !c.is_whitespace()).count(),
        words,
        lines,
        sentences,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ops_listed() {
        let ops = text_ops();
        assert_eq!(ops.len(), TRANSFORMS.len());
        assert!(ops.iter().any(|(id, label)| id == "upper" && label == "UPPERCASE"));
        assert!(ops.iter().any(|(id, _)| id == "numbered"));
    }

    #[test]
    fn case_transforms() {
        assert_eq!(transform_text("hello World", "upper"), "HELLO WORLD");
        assert_eq!(transform_text("Hello World", "lower"), "hello world");
        assert_eq!(transform_text("hello world", "title"), "Hello World");
        assert_eq!(
            transform_text("they're fine", "title"),
            "They'Re Fine"
        );
        assert_eq!(
            transform_text("hello. world! again", "sentence"),
            "Hello. World! Again"
        );
        assert_eq!(transform_text("  first line. second", "sentence"), "  First line. Second");
        assert_eq!(transform_text("abc", "reverse"), "cba");
        assert_eq!(transform_text("héllo", "reverse"), "olléh");
    }

    #[test]
    fn line_transforms() {
        assert_eq!(transform_text("a\nb\nc", "reverse_lines"), "c\nb\na");
        assert_eq!(transform_text("a\nb\n", "reverse_lines"), "b\na\n");
        assert_eq!(transform_text("b\nA\nc", "sort_lines"), "A\nb\nc");
        assert_eq!(transform_text("b\nA\nc", "sort_lines_desc"), "c\nb\nA");
        assert_eq!(transform_text("a\nb\na\nc\nb", "unique_lines"), "a\nb\nc");
        assert_eq!(transform_text("  a  \n b ", "strip_lines"), "a\nb");
        assert_eq!(transform_text("a\n\n  \nb", "remove_empty"), "a\nb");
        assert_eq!(transform_text("x\ny", "numbered"), "1. x\n2. y");
        let ten = (1..=10).map(|i| i.to_string()).collect::<Vec<_>>().join("\n");
        let numbered = transform_text(&ten, "numbered");
        assert!(numbered.starts_with(" 1. 1\n"));
        assert!(numbered.ends_with("10. 10"));
    }

    #[test]
    fn word_transforms() {
        assert_eq!(transform_text("helloWorld foo-bar", "snake"), "hello_world_foo_bar");
        assert_eq!(transform_text("HelloWorld", "kebab"), "hello-world");
        assert_eq!(transform_text("XMLHttp 2Request", "snake"), "xmlhttp_2_request");
        assert_eq!(transform_text("", "snake"), "");
    }

    #[test]
    fn unknown_op_returns_input() {
        assert_eq!(transform_text("abc", "nope"), "abc");
        assert_eq!(transform_text("abc", ""), "abc");
        assert!(try_transform_text("abc", "nope").is_err());
        assert_eq!(try_transform_text("abc", "upper").unwrap(), "ABC");
    }

    #[test]
    fn replace_literal() {
        assert_eq!(replace_text("foo bar foo", "foo", "baz", true, false), "baz bar baz");
        assert_eq!(replace_text("Foo foo", "foo", "x", false, false), "x x");
        assert_eq!(replace_text("Foo foo", "foo", "x", true, false), "Foo x");
        assert_eq!(replace_text("cat scatter cat", "cat", "dog", true, true), "dog scatter dog");
        assert_eq!(replace_text("abc", "", "x", true, false), "abc");
        assert_eq!(replace_text("a.b a.b", "a.b", "X", true, false), "X X");
        assert_eq!(replace_text("price 1", "1", "$2", true, false), "price $2");
    }

    #[test]
    fn replace_count_regex() {
        let (out, n) = replace_text_count("a1 b2", r"\d", "#", true, true).unwrap();
        assert_eq!((out.as_str(), n), ("a# b#", 2));
        let (out, n) = replace_text_count("A a", "a", "x", false, false).unwrap();
        assert_eq!((out.as_str(), n), ("x x", 2));
        assert!(replace_text_count("a", "(", "x", true, true).is_err());
    }

    #[test]
    fn counts() {
        let c = count_text("Hello world. This is fine!\n\nSecond paragraph?");
        assert_eq!(c.characters, 45);
        assert_eq!(c.characters_no_spaces, 38);
        assert_eq!(c.words, 7);
        assert_eq!(c.lines, 3);
        assert_eq!(c.sentences, 3);
        let empty = count_text("");
        assert_eq!(empty.characters, 0);
        assert_eq!(empty.lines, 0);
        assert_eq!(empty.words, 0);
        assert_eq!(empty.sentences, 0);
        let trailing = count_text("a\n");
        assert_eq!(trailing.lines, 1);
    }
}
