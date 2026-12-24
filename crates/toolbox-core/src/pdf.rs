//! Minimal, self-contained PDF writer for document conversion.
//!
//! No external crates are used: the writer emits a valid PDF 1.4 file with
//! built-in Type1 fonts (Helvetica, Helvetica-Bold, Courier and friends) using
//! WinAnsiEncoding, A4 pages, page numbers and a small HTML / Markdown layout
//! engine (headings, paragraphs, lists, code blocks, quotes, tables, rules and
//! inline bold/italic/code).

use crate::Result;
use pulldown_cmark::{Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::fs;

const PAGE_W: f32 = 595.0;
const PAGE_H: f32 = 842.0;
const MARGIN: f32 = 50.0;
const CONTENT_W: f32 = PAGE_W - 2.0 * MARGIN;
const FOOTER_H: f32 = 22.0;
const TEXT_COLOR: [f32; 3] = [0.10, 0.11, 0.14];
const HEADING_COLOR: [f32; 3] = [0.06, 0.08, 0.13];
const MUTED_COLOR: [f32; 3] = [0.33, 0.37, 0.46];
const RULE_COLOR: [f32; 3] = [0.89, 0.91, 0.94];
const CODE_BG: [f32; 3] = [0.95, 0.96, 0.98];

// ---------------------------------------------------------------------------
// public API
// ---------------------------------------------------------------------------

/// Render HTML (or plain text when `plain_text` is `Some`) to a PDF at `dst`.
pub fn render_pdf(
    html_content: &str,
    dst: &str,
    plain_text: Option<&str>,
    title: &str,
) -> Result<()> {
    let bytes = match plain_text {
        Some(text) => text_to_pdf_bytes(text, title),
        None => html_to_pdf_bytes(html_content, title),
    };
    fs::write(dst, bytes)?;
    Ok(())
}

/// Render an HTML fragment or document to a PDF file.
pub fn html_to_pdf(html: &str, dst: &str, title: &str) -> Result<()> {
    fs::write(dst, html_to_pdf_bytes(html, title))?;
    Ok(())
}

/// Render Markdown to a PDF file.
pub fn markdown_to_pdf(markdown: &str, dst: &str, title: &str) -> Result<()> {
    fs::write(dst, markdown_to_pdf_bytes(markdown, title))?;
    Ok(())
}

/// Render plain text to a PDF file.
pub fn text_to_pdf(text: &str, dst: &str, title: &str) -> Result<()> {
    fs::write(dst, text_to_pdf_bytes(text, title))?;
    Ok(())
}

/// Build the bytes of a PDF from an HTML fragment/document.
pub fn html_to_pdf_bytes(html: &str, title: &str) -> Vec<u8> {
    let blocks = html_to_blocks(html);
    build_pdf(&blocks, title)
}

/// Build the bytes of a PDF from Markdown.
pub fn markdown_to_pdf_bytes(markdown: &str, title: &str) -> Vec<u8> {
    let blocks = markdown_to_blocks(markdown);
    build_pdf(&blocks, title)
}

/// Build the bytes of a PDF from plain text.
pub fn text_to_pdf_bytes(text: &str, title: &str) -> Vec<u8> {
    let blocks = text_to_blocks(text);
    build_pdf(&blocks, title)
}

// ---------------------------------------------------------------------------
// document model
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default)]
struct Span {
    text: String,
    bold: bool,
    italic: bool,
    code: bool,
}

#[derive(Clone, Debug)]
enum Block {
    Heading(u8, Vec<Span>),
    Paragraph(Vec<Span>),
    Quote(Vec<Span>),
    Bullet(u8, Vec<Span>),
    Ordered(String, u8, Vec<Span>),
    Code(String),
    Rule,
}

fn push_span(inline: &mut Vec<Span>, text: &str, bold: bool, italic: bool, code: bool) {
    if text.is_empty() {
        return;
    }
    if let Some(last) = inline.last_mut() {
        if last.bold == bold && last.italic == italic && last.code == code {
            last.text.push_str(text);
            return;
        }
    }
    inline.push(Span {
        text: text.to_string(),
        bold,
        italic,
        code,
    });
}

fn trim_spans(mut spans: Vec<Span>) -> Vec<Span> {
    while let Some(last) = spans.last_mut() {
        let trimmed = last.text.trim_end();
        if trimmed.len() == last.text.len() {
            break;
        }
        last.text.truncate(trimmed.len());
        if last.text.is_empty() {
            spans.pop();
        } else {
            break;
        }
    }
    while let Some(first) = spans.first_mut() {
        let trimmed = first.text.trim_start();
        if trimmed.len() == first.text.len() {
            break;
        }
        let start = first.text.len() - trimmed.len();
        first.text.drain(..start);
        if first.text.is_empty() {
            spans.remove(0);
        } else {
            break;
        }
    }
    spans
}

fn flush_paragraph(blocks: &mut Vec<Block>, inline: &mut Vec<Span>, quote: bool) {
    let spans = std::mem::take(inline);
    if spans.iter().any(|s| !s.text.trim().is_empty()) {
        if quote {
            blocks.push(Block::Quote(spans));
        } else {
            blocks.push(Block::Paragraph(spans));
        }
    }
}

fn emit_table(blocks: &mut Vec<Block>, rows: &[(bool, Vec<String>)]) {
    for (header, cells) in rows {
        let joined = cells.join(" | ");
        if joined.trim().is_empty() {
            continue;
        }
        blocks.push(Block::Paragraph(vec![Span {
            text: joined,
            bold: *header,
            italic: false,
            code: false,
        }]));
    }
}

// ---------------------------------------------------------------------------
// text input
// ---------------------------------------------------------------------------

fn text_to_blocks(text: &str) -> Vec<Block> {
    let mut blocks = Vec::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        blocks.push(Block::Paragraph(vec![Span {
            text: line.to_string(),
            ..Default::default()
        }]));
    }
    blocks
}

// ---------------------------------------------------------------------------
// Markdown input
// ---------------------------------------------------------------------------

fn markdown_to_blocks(md: &str) -> Vec<Block> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_FOOTNOTES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);

    let mut blocks: Vec<Block> = Vec::new();
    let mut inline: Vec<Span> = Vec::new();
    let mut bold = 0usize;
    let mut italic = 0usize;
    let mut quote_depth = 0usize;
    let mut heading: Option<u8> = None;
    let mut code_buf: Option<String> = None;
    let mut lists: Vec<(bool, u64)> = Vec::new();
    let mut items: Vec<(u8, bool, String, Vec<Span>)> = Vec::new();
    let mut in_table = false;
    let mut table_rows: Vec<(bool, Vec<String>)> = Vec::new();
    let mut current_row: Vec<String> = Vec::new();
    let mut current_cell = String::new();
    let mut in_cell = false;
    let mut in_head = false;

    for ev in Parser::new_ext(md, opts) {
        match ev {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {}
                Tag::Heading { level, .. } => heading = Some(heading_number(level)),
                Tag::BlockQuote(_) => quote_depth += 1,
                Tag::CodeBlock(_) => code_buf = Some(String::new()),
                Tag::List(start) => lists.push((start.is_some(), start.unwrap_or(1))),
                Tag::Item => {
                    let level = lists.len().saturating_sub(1) as u8;
                    let (ordered, label) = match lists.last_mut() {
                        Some((true, n)) => {
                            let label = format!("{}.", *n);
                            *n += 1;
                            (true, label)
                        }
                        _ => (false, "\u{2022}".to_string()),
                    };
                    let saved = std::mem::take(&mut inline);
                    items.push((level, ordered, label, saved));
                }
                Tag::Table(_) => {
                    in_table = true;
                    table_rows.clear();
                }
                Tag::TableHead => in_head = true,
                Tag::TableRow => current_row.clear(),
                Tag::TableCell => {
                    current_cell.clear();
                    in_cell = true;
                }
                Tag::Strong => bold += 1,
                Tag::Emphasis => italic += 1,
                Tag::FootnoteDefinition(label) => {
                    push_span(&mut inline, &format!("[{}] ", label), false, false, false);
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => {
                    if items.is_empty() && !in_table {
                        flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                    }
                }
                TagEnd::Heading(_) => {
                    if let Some(level) = heading.take() {
                        let spans = trim_spans(std::mem::take(&mut inline));
                        if !spans.is_empty() {
                            blocks.push(Block::Heading(level, spans));
                        }
                    }
                }
                TagEnd::BlockQuote(_) => quote_depth = quote_depth.saturating_sub(1),
                TagEnd::CodeBlock => {
                    let code = code_buf.take().unwrap_or_default();
                    blocks.push(Block::Code(code.trim_end_matches('\n').to_string()));
                }
                TagEnd::List(_) => {
                    lists.pop();
                }
                TagEnd::Item => {
                    if let Some((level, ordered, label, saved)) = items.pop() {
                        let spans = trim_spans(std::mem::take(&mut inline));
                        if !spans.is_empty() {
                            if ordered {
                                blocks.push(Block::Ordered(label, level, spans));
                            } else {
                                blocks.push(Block::Bullet(level, spans));
                            }
                        }
                        inline = saved;
                    }
                }
                TagEnd::Table => {
                    in_table = false;
                    emit_table(&mut blocks, &table_rows);
                    table_rows.clear();
                }
                TagEnd::TableHead => in_head = false,
                TagEnd::TableRow => {
                    let row = std::mem::take(&mut current_row);
                    table_rows.push((in_head, row));
                }
                TagEnd::TableCell => {
                    if in_cell {
                        current_row.push(std::mem::take(&mut current_cell));
                        in_cell = false;
                    }
                }
                TagEnd::Strong => bold = bold.saturating_sub(1),
                TagEnd::Emphasis => italic = italic.saturating_sub(1),
                _ => {}
            },
            Event::Text(t) => {
                if let Some(buf) = code_buf.as_mut() {
                    buf.push_str(&t);
                } else if in_table {
                    if in_cell {
                        current_cell.push_str(&t);
                    }
                } else {
                    push_span(&mut inline, &t, bold > 0, italic > 0, false);
                }
            }
            Event::Code(c) => {
                if in_table {
                    if in_cell {
                        current_cell.push_str(&c);
                    }
                } else {
                    push_span(&mut inline, &c, bold > 0, italic > 0, true);
                }
            }
            Event::Html(h) | Event::InlineHtml(h) => {
                if code_buf.is_none() && !in_table {
                    let text = html_to_text(&h);
                    let text = collapse_ws(&text);
                    if !text.trim().is_empty() {
                        push_span(&mut inline, &text, bold > 0, italic > 0, false);
                    }
                }
            }
            Event::SoftBreak => {
                if in_table {
                    if in_cell {
                        current_cell.push(' ');
                    }
                } else {
                    push_span(&mut inline, " ", bold > 0, italic > 0, false);
                }
            }
            Event::HardBreak => {
                if in_table {
                    if in_cell {
                        current_cell.push(' ');
                    }
                } else {
                    push_span(&mut inline, "\n", bold > 0, italic > 0, false);
                }
            }
            Event::Rule => {
                if items.is_empty() {
                    flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                    blocks.push(Block::Rule);
                }
            }
            Event::TaskListMarker(done) => {
                let marker = if done { "[x] " } else { "[ ] " };
                push_span(&mut inline, marker, bold > 0, italic > 0, false);
            }
            Event::FootnoteReference(label) => {
                let label = format!("[{}]", label);
                if in_table {
                    if in_cell {
                        current_cell.push_str(&label);
                    }
                } else {
                    push_span(&mut inline, &label, bold > 0, italic > 0, false);
                }
            }
            Event::InlineMath(m) | Event::DisplayMath(m) => {
                push_span(&mut inline, &m, bold > 0, italic > 0, true);
            }
        }
    }
    flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
    blocks
}

fn heading_number(level: HeadingLevel) -> u8 {
    match level {
        HeadingLevel::H1 => 1,
        HeadingLevel::H2 => 2,
        HeadingLevel::H3 => 3,
        HeadingLevel::H4 => 4,
        HeadingLevel::H5 => 5,
        HeadingLevel::H6 => 6,
    }
}

// ---------------------------------------------------------------------------
// HTML input
// ---------------------------------------------------------------------------

fn parse_tag(content: &str) -> (bool, bool, String) {
    let trimmed = content.trim();
    let closing = trimmed.starts_with('/');
    let rest = if closing {
        trimmed[1..].trim_start()
    } else {
        trimmed
    };
    let self_closing = rest.ends_with('/');
    let name: String = rest
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == ':')
        .collect::<String>()
        .to_ascii_lowercase();
    (closing, self_closing, name)
}

fn collapse_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_ws = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !in_ws {
                out.push(' ');
                in_ws = true;
            }
        } else {
            out.push(ch);
            in_ws = false;
        }
    }
    out
}

fn html_to_blocks(html: &str) -> Vec<Block> {
    let bytes = html.as_bytes();
    let mut i = 0usize;
    let mut blocks: Vec<Block> = Vec::new();
    let mut inline: Vec<Span> = Vec::new();
    let mut bold = 0usize;
    let mut italic = 0usize;
    let mut code = 0usize;
    let mut skip_tag: Option<String> = None;
    let mut pre = false;
    let mut pre_buf = String::new();
    let mut heading: Option<u8> = None;
    let mut quote_depth = 0usize;
    let mut lists: Vec<(bool, u64)> = Vec::new();
    let mut items: Vec<(u8, bool, String)> = Vec::new();
    let mut in_table = false;
    let mut table_rows: Vec<(bool, Vec<String>)> = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut cell_buf = String::new();
    let mut in_cell = false;
    let mut row_has_header = false;

    while i < bytes.len() {
        if bytes[i] == b'<' {
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                }
                break;
            }
            let Some(rel) = html[i..].find('>') else {
                break;
            };
            let tag_content = &html[i + 1..i + rel];
            i += rel + 2;
            if tag_content.starts_with('!') || tag_content.starts_with('?') {
                continue;
            }
            let (closing, self_closing, name) = parse_tag(tag_content);
            if name.is_empty() {
                continue;
            }
            if let Some(skip) = skip_tag.clone() {
                if closing && name == skip {
                    skip_tag = None;
                }
                continue;
            }
            if !closing
                && matches!(name.as_str(), "script" | "style" | "head" | "title")
            {
                skip_tag = Some(name);
                continue;
            }
            if name == "pre" {
                if closing {
                    pre = false;
                    blocks.push(Block::Code(std::mem::take(&mut pre_buf)));
                } else if !self_closing {
                    if items.is_empty() {
                        flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                    }
                    pre = true;
                    pre_buf.clear();
                }
                continue;
            }
            if pre {
                if !closing && name == "br" {
                    pre_buf.push('\n');
                }
                continue;
            }
            if name.len() == 2 && name.starts_with('h') {
                if let Some(level) = name[1..].parse::<u8>().ok().filter(|l| (1..=6).contains(l)) {
                    if closing {
                        if heading == Some(level) {
                            heading = None;
                            let spans = trim_spans(std::mem::take(&mut inline));
                            if !spans.is_empty() {
                                blocks.push(Block::Heading(level, spans));
                            }
                        }
                    } else if !self_closing {
                        if items.is_empty() {
                            flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                        }
                        heading = Some(level);
                    }
                    continue;
                }
            }
            match name.as_str() {
                "br" => {
                    if !closing {
                        if in_cell {
                            cell_buf.push(' ');
                        } else if items.is_empty() {
                            push_span(&mut inline, "\n", bold > 0, italic > 0, code > 0);
                        } else {
                            push_span(&mut inline, " ", bold > 0, italic > 0, code > 0);
                        }
                    }
                }
                "hr" => {
                    if !closing {
                        if items.is_empty() {
                            flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                            blocks.push(Block::Rule);
                        }
                    }
                }
                "b" | "strong" => {
                    if closing {
                        bold = bold.saturating_sub(1);
                    } else if !self_closing {
                        bold += 1;
                    }
                }
                "i" | "em" => {
                    if closing {
                        italic = italic.saturating_sub(1);
                    } else if !self_closing {
                        italic += 1;
                    }
                }
                "code" | "kbd" | "samp" | "tt" => {
                    if closing {
                        code = code.saturating_sub(1);
                    } else if !self_closing {
                        code += 1;
                    }
                }
                "blockquote" => {
                    if closing {
                        if items.is_empty() {
                            flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                        }
                        quote_depth = quote_depth.saturating_sub(1);
                    } else if !self_closing {
                        if items.is_empty() {
                            flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                        }
                        quote_depth += 1;
                    }
                }
                "ul" | "ol" => {
                    if closing {
                        lists.pop();
                    } else if !self_closing {
                        lists.push((name == "ol", 1));
                    }
                }
                "li" => {
                    if closing {
                        if let Some((level, ordered, label)) = items.pop() {
                            let spans = trim_spans(std::mem::take(&mut inline));
                            if !spans.is_empty() {
                                if ordered {
                                    blocks.push(Block::Ordered(label, level, spans));
                                } else {
                                    blocks.push(Block::Bullet(level, spans));
                                }
                            }
                        }
                    } else if !self_closing {
                        if items.is_empty() {
                            flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                        }
                        let level = lists.len().saturating_sub(1) as u8;
                        let (ordered, label) = match lists.last_mut() {
                            Some((true, n)) => {
                                let label = format!("{}.", *n);
                                *n += 1;
                                (true, label)
                            }
                            _ => (false, "\u{2022}".to_string()),
                        };
                        items.push((level, ordered, label));
                    }
                }
                "table" => {
                    if closing {
                        in_table = false;
                        emit_table(&mut blocks, &table_rows);
                        table_rows.clear();
                    } else if !self_closing {
                        if items.is_empty() {
                            flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                        }
                        in_table = true;
                        table_rows.clear();
                    }
                }
                "tr" => {
                    if closing {
                        let taken = std::mem::take(&mut row);
                        if !taken.is_empty() {
                            table_rows.push((row_has_header, taken));
                        }
                        row_has_header = false;
                    } else if !self_closing {
                        row.clear();
                        row_has_header = false;
                    }
                }
                "td" | "th" => {
                    if closing {
                        if in_cell {
                            row.push(collapse_ws(&cell_buf).trim().to_string());
                            in_cell = false;
                            cell_buf.clear();
                        }
                    } else if !self_closing {
                        in_cell = true;
                        cell_buf.clear();
                        if name == "th" {
                            row_has_header = true;
                        }
                    }
                }
                "p" | "div" | "section" | "article" | "header" | "footer" | "main"
                | "nav" | "aside" | "dt" | "dd" | "figcaption" | "figure" | "body"
                | "html" => {
                    if items.is_empty() && !in_table {
                        flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
                    }
                }
                _ => {}
            }
            continue;
        }

        // Text content up to the next tag.
        let next = find_byte(bytes, i, b'<').unwrap_or(bytes.len());
        let raw = &html[i..next];
        i = next;
        let decoded = decode_entities(raw);
        if pre {
            pre_buf.push_str(&decoded);
        } else if in_table {
            if in_cell {
                cell_buf.push_str(&decoded);
            }
        } else {
            let text = collapse_ws(&decoded);
            if !text.is_empty() {
                push_span(&mut inline, &text, bold > 0, italic > 0, code > 0);
            }
        }
    }

    if pre && !pre_buf.is_empty() {
        blocks.push(Block::Code(pre_buf));
    }
    if !items.is_empty() {
        if items.len() == 1 {
            flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
        }
    }
    if heading.is_none() {
        flush_paragraph(&mut blocks, &mut inline, quote_depth > 0);
    }
    blocks
}

fn find_byte(bytes: &[u8], from: usize, needle: u8) -> Option<usize> {
    bytes
        .get(from..)?
        .iter()
        .position(|b| *b == needle)
        .map(|p| p + from)
}

/// Strip tags and decode entities from a small HTML snippet.
fn html_to_text(html: &str) -> String {
    let bytes = html.as_bytes();
    let mut out = String::new();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'<' {
            if html[i..].starts_with("<!--") {
                if let Some(end) = html[i + 4..].find("-->") {
                    i += 4 + end + 3;
                    continue;
                }
                break;
            }
            if let Some(rel) = html[i..].find('>') {
                i += rel + 2;
                continue;
            }
            break;
        }
        let next = find_byte(bytes, i, b'<').unwrap_or(bytes.len());
        out.push_str(&decode_entities(&html[i..next]));
        i = next;
    }
    out
}

fn decode_entity(entity: &str) -> Option<String> {
    if entity.is_empty() {
        return None;
    }
    if let Some(hex) = entity.strip_prefix("#x").or_else(|| entity.strip_prefix("#X")) {
        let code = u32::from_str_radix(hex, 16).ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    if let Some(dec) = entity.strip_prefix('#') {
        let code = dec.parse::<u32>().ok()?;
        return char::from_u32(code).map(|c| c.to_string());
    }
    let ch = match entity {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "mdash" => '\u{2014}',
        "ndash" => '\u{2013}',
        "hellip" => '\u{2026}',
        "lsquo" => '\u{2018}',
        "rsquo" => '\u{2019}',
        "ldquo" => '\u{201C}',
        "rdquo" => '\u{201D}',
        "copy" => '\u{00A9}',
        "reg" => '\u{00AE}',
        "trade" => '\u{2122}',
        "times" => '\u{00D7}',
        "divide" => '\u{00F7}',
        "deg" => '\u{00B0}',
        "plusmn" => '\u{00B1}',
        "frac12" => '\u{00BD}',
        "frac14" => '\u{00BC}',
        "frac34" => '\u{00BE}',
        "bull" => '\u{2022}',
        "middot" => '\u{00B7}',
        "laquo" => '\u{00AB}',
        "raquo" => '\u{00BB}',
        "euro" => '\u{20AC}',
        "pound" => '\u{00A3}',
        "yen" => '\u{00A5}',
        "cent" => '\u{00A2}',
        "sect" => '\u{00A7}',
        "para" => '\u{00B6}',
        "larr" => '\u{2190}',
        "rarr" => '\u{2192}',
        "uarr" => '\u{2191}',
        "darr" => '\u{2193}',
        "harr" => '\u{2194}',
        "le" => '\u{2264}',
        "ge" => '\u{2265}',
        "ne" => '\u{2260}',
        "minus" => '\u{2212}',
        "check" => '\u{2713}',
        "hearts" => '\u{2665}',
        _ => return None,
    };
    Some(ch.to_string())
}

fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let after = &rest[pos..];
        let window = &after[..after.len().min(14)];
        if let Some(semi) = window.find(';') {
            if semi > 1 {
                if let Some(decoded) = decode_entity(&after[1..semi]) {
                    out.push_str(&decoded);
                    rest = &after[semi + 1..];
                    continue;
                }
            }
        }
        out.push('&');
        rest = &after[1..];
    }
    out.push_str(rest);
    out
}

// ---------------------------------------------------------------------------
// text wrapping
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Font {
    Helvetica,
    HelveticaBold,
    HelveticaOblique,
    HelveticaBoldOblique,
    Courier,
    CourierBold,
}

impl Font {
    const ALL: [(Font, &'static str, &'static str); 6] = [
        (Font::Helvetica, "F1", "Helvetica"),
        (Font::HelveticaBold, "F2", "Helvetica-Bold"),
        (Font::HelveticaOblique, "F3", "Helvetica-Oblique"),
        (Font::HelveticaBoldOblique, "F4", "Helvetica-BoldOblique"),
        (Font::Courier, "F5", "Courier"),
        (Font::CourierBold, "F6", "Courier-Bold"),
    ];

    fn resource(self) -> &'static str {
        match self {
            Font::Helvetica => "F1",
            Font::HelveticaBold => "F2",
            Font::HelveticaOblique => "F3",
            Font::HelveticaBoldOblique => "F4",
            Font::Courier => "F5",
            Font::CourierBold => "F6",
        }
    }

    fn is_mono(self) -> bool {
        matches!(self, Font::Courier | Font::CourierBold)
    }

    fn char_width(self, ch: char, size: f32) -> f32 {
        if self.is_mono() {
            return 0.6 * size;
        }
        let factor = match ch {
            ' ' => 0.278,
            'i' | 'l' | '!' | '|' | '.' | ',' | ':' | ';' | '\'' => 0.278,
            'j' | 't' | 'f' | 'r' | '(' | ')' | '[' | ']' => 0.333,
            'm' => 0.833,
            'w' => 0.722,
            'M' => 0.889,
            'W' => 0.944,
            'c' | 's' | 'z' | 'k' | 'v' | 'x' | 'y' | 'J' | 'L' => 0.5,
            'd' | 'g' | 'h' | 'n' | 'o' | 'p' | 'q' | 'u' | 'b' | 'e' | 'a' => 0.556,
            'A'..='Z' => 0.667,
            '0'..='9' => 0.556,
            '-' | '+' | '=' | '~' | '_' | '<' | '>' => 0.584,
            _ => 0.556,
        };
        let bold_factor = if matches!(
            self,
            Font::HelveticaBold | Font::HelveticaBoldOblique
        ) {
            1.04
        } else {
            1.0
        };
        factor * bold_factor * size
    }

    fn estimate(self, text: &str, size: f32) -> f32 {
        text.chars().map(|c| self.char_width(c, size)).sum()
    }
}

fn span_font(bold: bool, italic: bool, code: bool, base_bold: bool) -> Font {
    let b = bold || base_bold;
    if code {
        if b {
            Font::CourierBold
        } else {
            Font::Courier
        }
    } else if b && italic {
        Font::HelveticaBoldOblique
    } else if b {
        Font::HelveticaBold
    } else if italic {
        Font::HelveticaOblique
    } else {
        Font::Helvetica
    }
}

#[derive(Clone, Debug)]
struct Word {
    text: String,
    font: Font,
    size: f32,
    space_before: bool,
}

#[derive(Clone, Debug, Default)]
struct Line {
    words: Vec<Word>,
    width: f32,
}

struct Wrapper {
    lines: Vec<Line>,
    cur: Line,
    max_width: f32,
}

impl Wrapper {
    fn new(max_width: f32) -> Self {
        Self {
            lines: Vec::new(),
            cur: Line::default(),
            max_width: max_width.max(20.0),
        }
    }

    fn end_line(&mut self) {
        if !self.cur.words.is_empty() {
            let line = std::mem::take(&mut self.cur);
            self.lines.push(line);
        } else {
            self.cur.width = 0.0;
        }
    }

    fn force_break(&mut self) {
        let line = std::mem::take(&mut self.cur);
        self.lines.push(line);
    }

    fn push_word(&mut self, text: &str, font: Font, size: f32, space_before: bool) {
        if text.is_empty() {
            return;
        }
        let space_w = font.estimate(" ", size);
        let ww = font.estimate(text, size);
        let extra = if space_before && !self.cur.words.is_empty() {
            space_w
        } else {
            0.0
        };
        if !self.cur.words.is_empty() && self.cur.width + extra + ww > self.max_width {
            self.end_line();
        }
        let extra = if space_before && !self.cur.words.is_empty() {
            space_w
        } else {
            0.0
        };
        if ww > self.max_width {
            if !self.cur.words.is_empty() {
                self.end_line();
            }
            let mut chunk = String::new();
            let mut chunk_w = 0.0f32;
            for ch in text.chars() {
                let mut tmp = [0u8; 4];
                let cs = ch.encode_utf8(&mut tmp);
                let cw = font.estimate(cs, size);
                if !chunk.is_empty() && chunk_w + cw > self.max_width {
                    self.cur.words.push(Word {
                        text: std::mem::take(&mut chunk),
                        font,
                        size,
                        space_before: false,
                    });
                    self.cur.width += chunk_w;
                    self.end_line();
                    chunk_w = 0.0;
                }
                chunk.push(ch);
                chunk_w += cw;
            }
            if !chunk.is_empty() {
                self.cur.words.push(Word {
                    text: chunk,
                    font,
                    size,
                    space_before: false,
                });
                self.cur.width += chunk_w;
            }
            return;
        }
        self.cur.words.push(Word {
            text: text.to_string(),
            font,
            size,
            space_before: extra > 0.0,
        });
        self.cur.width += extra + ww;
    }

    fn finish(mut self) -> Vec<Line> {
        self.end_line();
        while self
            .lines
            .last()
            .map_or(false, |l| l.words.iter().all(|w| w.text.is_empty()))
        {
            self.lines.pop();
        }
        self.lines
    }
}

fn wrap_spans(spans: &[Span], max_width: f32, base_size: f32, base_bold: bool) -> Vec<Line> {
    let mut wrapper = Wrapper::new(max_width);
    let mut pending_space = false;
    for span in spans {
        let font = span_font(span.bold, span.italic, span.code, base_bold);
        let size = if span.code {
            base_size * 0.92
        } else {
            base_size
        };
        let mut buf = String::new();
        for ch in span.text.chars() {
            if ch == '\n' {
                if !buf.is_empty() {
                    wrapper.push_word(&std::mem::take(&mut buf), font, size, pending_space);
                }
                wrapper.force_break();
                pending_space = false;
            } else if ch.is_whitespace() {
                if !buf.is_empty() {
                    wrapper.push_word(&std::mem::take(&mut buf), font, size, pending_space);
                }
                pending_space = true;
            } else {
                buf.push(ch);
            }
        }
        if !buf.is_empty() {
            wrapper.push_word(&buf, font, size, pending_space);
            pending_space = false;
        }
    }
    wrapper.finish()
}

// ---------------------------------------------------------------------------
// page layout
// ---------------------------------------------------------------------------

#[derive(Clone, Debug)]
enum Op {
    Text {
        x: f32,
        y: f32,
        font: Font,
        size: f32,
        color: [f32; 3],
        text: String,
    },
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        color: [f32; 3],
    },
    Line {
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        color: [f32; 3],
        width: f32,
    },
}

#[derive(Default)]
struct Page {
    ops: Vec<Op>,
}

struct Layout {
    pages: Vec<Page>,
    y: f32,
}

impl Layout {
    fn new() -> Self {
        Self {
            pages: vec![Page::default()],
            y: PAGE_H - MARGIN,
        }
    }

    fn new_page(&mut self) {
        self.pages.push(Page::default());
        self.y = PAGE_H - MARGIN;
    }

    fn ensure(&mut self, h: f32) {
        if self.y - h < MARGIN + FOOTER_H && !self.pages.last().map_or(true, |p| p.ops.is_empty()) {
            self.new_page();
        }
    }

    fn push(&mut self, op: Op) {
        if let Some(page) = self.pages.last_mut() {
            page.ops.push(op);
        }
    }
}

fn draw_line_content(layout: &mut Layout, line: &Line, x_start: f32, color: [f32; 3], line_h: f32, base_size: f32) {
    let mut x = x_start;
    for word in &line.words {
        if word.space_before {
            x += word.font.estimate(" ", word.size);
        }
        if !word.text.is_empty() {
            let baseline = layout.y - line_h / 2.0 + word.size * 0.26;
            layout.push(Op::Text {
                x,
                y: baseline,
                font: word.font,
                size: word.size,
                color,
                text: word.text.clone(),
            });
            x += word.font.estimate(&word.text, word.size);
        }
    }
    let _ = base_size;
}

#[allow(clippy::too_many_arguments)]
fn draw_text_block(
    layout: &mut Layout,
    spans: &[Span],
    size: f32,
    bold: bool,
    indent: f32,
    color: [f32; 3],
    line_h: f32,
    space_before: f32,
    space_after: f32,
    marker: Option<(String, Font, f32, f32)>,
    quote_bar: bool,
) {
    let lines = wrap_spans(spans, CONTENT_W - indent, size, bold);
    if lines.is_empty() {
        return;
    }
    layout.y -= space_before;
    let mut first = true;
    for line in &lines {
        if layout.y - line_h < MARGIN + FOOTER_H {
            layout.new_page();
        }
        if quote_bar {
            layout.push(Op::Line {
                x1: MARGIN + indent - 8.0,
                y1: layout.y,
                x2: MARGIN + indent - 8.0,
                y2: layout.y - line_h,
                color: [0.73, 0.77, 0.91],
                width: 2.0,
            });
        }
        if first {
            if let Some((text, font, msize, mx)) = marker.as_ref() {
                layout.push(Op::Text {
                    x: *mx,
                    y: layout.y - line_h / 2.0 + msize * 0.26,
                    font: *font,
                    size: *msize,
                    color,
                    text: text.clone(),
                });
            }
            first = false;
        }
        if !line.words.is_empty() {
            draw_line_content(layout, line, MARGIN + indent, color, line_h, size);
        }
        layout.y -= line_h;
    }
    layout.y -= space_after;
}

fn draw_code(layout: &mut Layout, code: &str) {
    let pad = 7.0f32;
    let size = 8.5f32;
    let line_h = 11.5f32;
    let max_w = CONTENT_W - 2.0 * pad - 4.0;
    let lines = if code.trim_end_matches('\n').is_empty() {
        vec![Line::default()]
    } else {
        wrap_spans(
            &[Span {
                text: code.trim_end_matches('\n').to_string(),
                ..Default::default()
            }],
            max_w,
            size,
            false,
        )
    };
    let lines = if lines.is_empty() {
        vec![Line::default()]
    } else {
        lines
    };
    layout.ensure(2.0 * pad + 2.0 * line_h + 6.0);
    layout.y -= 8.0;
    let mut idx = 0usize;
    while idx < lines.len() {
        let avail_h = layout.y - (MARGIN + FOOTER_H);
        let max_lines = (((avail_h - 2.0 * pad) / line_h).floor() as isize).max(1) as usize;
        let take = (lines.len() - idx).min(max_lines);
        let chunk_h = take as f32 * line_h + 2.0 * pad;
        let top = layout.y;
        layout.push(Op::Rect {
            x: MARGIN,
            y: top - chunk_h,
            w: CONTENT_W,
            h: chunk_h,
            color: CODE_BG,
        });
        layout.y -= pad;
        for line in &lines[idx..idx + take] {
            draw_line_content(layout, line, MARGIN + pad + 2.0, TEXT_COLOR, line_h, size);
            layout.y -= line_h;
        }
        layout.y = top - chunk_h;
        idx += take;
        if idx < lines.len() {
            layout.new_page();
            layout.y -= 4.0;
        }
    }
    layout.y -= 8.0;
}

fn draw_rule(layout: &mut Layout) {
    layout.ensure(18.0);
    layout.y -= 8.0;
    layout.push(Op::Line {
        x1: MARGIN,
        y1: layout.y,
        x2: PAGE_W - MARGIN,
        y2: layout.y,
        color: RULE_COLOR,
        width: 1.0,
    });
    layout.y -= 10.0;
}

fn layout_blocks(blocks: &[Block]) -> Vec<Page> {
    let mut layout = Layout::new();
    let mut first_block = true;
    for block in blocks {
        match block {
            Block::Heading(level, spans) => {
                let (size, before, after) = match level {
                    1 => (20.0, if first_block { 0.0 } else { 10.0 }, 8.0),
                    2 => (15.0, 16.0, 6.0),
                    3 => (12.5, 12.0, 4.0),
                    _ => (11.0, 10.0, 3.0),
                };
                draw_text_block(
                    &mut layout,
                    spans,
                    size,
                    true,
                    0.0,
                    HEADING_COLOR,
                    size * 1.3,
                    before,
                    after,
                    None,
                    false,
                );
            }
            Block::Paragraph(spans) => {
                draw_text_block(
                    &mut layout,
                    spans,
                    10.5,
                    false,
                    0.0,
                    TEXT_COLOR,
                    15.0,
                    0.0,
                    8.0,
                    None,
                    false,
                );
            }
            Block::Quote(spans) => {
                draw_text_block(
                    &mut layout,
                    spans,
                    10.5,
                    false,
                    14.0,
                    MUTED_COLOR,
                    15.0,
                    2.0,
                    8.0,
                    None,
                    true,
                );
            }
            Block::Bullet(level, spans) => {
                let indent = 16.0 * (*level as f32 + 1.0);
                let marker = Some((
                    "\u{2022}".to_string(),
                    Font::Helvetica,
                    10.5,
                    MARGIN + indent - 12.0,
                ));
                draw_text_block(
                    &mut layout,
                    spans,
                    10.5,
                    false,
                    indent,
                    TEXT_COLOR,
                    14.5,
                    0.0,
                    3.0,
                    marker,
                    false,
                );
            }
            Block::Ordered(label, level, spans) => {
                let base_indent = 16.0 * (*level as f32 + 1.0);
                let label_w = Font::Helvetica.estimate(label, 10.5);
                let indent = base_indent + label_w;
                let marker_x = MARGIN + base_indent;
                let marker = Some((label.clone(), Font::Helvetica, 10.5, marker_x));
                draw_text_block(
                    &mut layout,
                    spans,
                    10.5,
                    false,
                    indent,
                    TEXT_COLOR,
                    14.5,
                    0.0,
                    3.0,
                    marker,
                    false,
                );
            }
            Block::Code(code) => draw_code(&mut layout, code),
            Block::Rule => draw_rule(&mut layout),
        }
        first_block = false;
    }
    let total = layout.pages.len();
    for (i, page) in layout.pages.iter_mut().enumerate() {
        let label = format!("Page {} of {}", i + 1, total);
        let font = Font::Helvetica;
        let size = 8.5;
        let w = font.estimate(&label, size);
        page.ops.push(Op::Text {
            x: (PAGE_W - w) / 2.0,
            y: 30.0,
            font,
            size,
            color: [0.45, 0.48, 0.55],
            text: label,
        });
    }
    layout.pages
}

// ---------------------------------------------------------------------------
// WinAnsi text encoding
// ---------------------------------------------------------------------------

fn winansi_byte(ch: char) -> Option<u8> {
    match ch {
        '\u{20AC}' => Some(0x80),
        '\u{201A}' => Some(0x82),
        '\u{0192}' => Some(0x83),
        '\u{201E}' => Some(0x84),
        '\u{2026}' => Some(0x85),
        '\u{2020}' => Some(0x86),
        '\u{2021}' => Some(0x87),
        '\u{02C6}' => Some(0x88),
        '\u{2030}' => Some(0x89),
        '\u{0160}' => Some(0x8A),
        '\u{2039}' => Some(0x8B),
        '\u{0152}' => Some(0x8C),
        '\u{017D}' => Some(0x8E),
        '\u{2018}' => Some(0x91),
        '\u{2019}' => Some(0x92),
        '\u{201C}' => Some(0x93),
        '\u{201D}' => Some(0x94),
        '\u{2022}' => Some(0x95),
        '\u{2013}' => Some(0x96),
        '\u{2014}' => Some(0x97),
        '\u{02DC}' => Some(0x98),
        '\u{2122}' => Some(0x99),
        '\u{0161}' => Some(0x9A),
        '\u{203A}' => Some(0x9B),
        '\u{0153}' => Some(0x9C),
        '\u{017E}' => Some(0x9E),
        '\u{0178}' => Some(0x9F),
        '\u{00A0}' => Some(0x20),
        c if (0x20..=0x7E).contains(&(c as u32)) => Some(c as u8),
        c if (0xA1..=0xFF).contains(&(c as u32)) => Some(c as u8),
        _ => None,
    }
}

fn symbol_replacement(ch: char) -> Option<&'static str> {
    Some(match ch {
        '\u{00AD}' => "-",
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2015}' | '\u{2212}' => "-",
        '\u{2192}' => "->",
        '\u{2190}' => "<-",
        '\u{2194}' => "<->",
        '\u{21D2}' => "=>",
        '\u{2264}' => "<=",
        '\u{2265}' => ">=",
        '\u{2260}' => "!=",
        '\u{2248}' => "~=",
        '\u{2713}' | '\u{2714}' => "v",
        '\u{2717}' | '\u{2718}' => "x",
        '\u{2605}' | '\u{2606}' => "*",
        '\u{2665}' => "<3",
        '\u{2103}' => "C",
        '\u{2109}' => "F",
        _ => return None,
    })
}

fn is_ignorable(ch: char) -> bool {
    if ch.is_control() {
        return true;
    }
    let code = ch as u32;
    (0x0300..=0x036F).contains(&code)
        || (0x200B..=0x200F).contains(&code)
        || (0xFE00..=0xFE0F).contains(&code)
        || code == 0xFEFF
}

fn push_escaped_byte(out: &mut Vec<u8>, b: u8) {
    match b {
        b'(' | b')' | b'\\' => {
            out.push(b'\\');
            out.push(b);
        }
        0x20..=0x7E => out.push(b),
        _ => {
            out.extend_from_slice(format!("\\{:03o}", b).as_bytes());
        }
    }
}

fn write_pdf_string(out: &mut Vec<u8>, text: &str) {
    out.push(b'(');
    for ch in text.chars() {
        match ch {
            '\t' => out.extend_from_slice(b"    "),
            '\n' | '\r' => out.push(b' '),
            _ => {
                if let Some(b) = winansi_byte(ch) {
                    push_escaped_byte(out, b);
                } else if let Some(rep) = symbol_replacement(ch) {
                    for b in rep.bytes() {
                        push_escaped_byte(out, b);
                    }
                } else if !is_ignorable(ch) {
                    out.push(b'?');
                }
            }
        }
    }
    out.push(b')');
}

fn fmt_num(v: f32) -> String {
    if !v.is_finite() {
        return "0".to_string();
    }
    let s = format!("{:.2}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() {
        "0".to_string()
    } else {
        s.to_string()
    }
}

fn color_cmd(c: [f32; 3]) -> String {
    format!("{} {} {}", fmt_num(c[0]), fmt_num(c[1]), fmt_num(c[2]))
}

fn serialize_ops(ops: &[Op]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    for op in ops {
        match op {
            Op::Text {
                x,
                y,
                font,
                size,
                color,
                text,
            } => {
                out.extend_from_slice(
                    format!(
                        "BT /{} {} Tf {} rg 1 0 0 1 {} {} Tm ",
                        font.resource(),
                        fmt_num(*size),
                        color_cmd(*color),
                        fmt_num(*x),
                        fmt_num(*y)
                    )
                    .as_bytes(),
                );
                write_pdf_string(&mut out, text);
                out.extend_from_slice(b" Tj ET\n");
            }
            Op::Rect {
                x,
                y,
                w,
                h,
                color,
            } => {
                out.extend_from_slice(
                    format!(
                        "{} rg {} {} {} {} re f\n",
                        color_cmd(*color),
                        fmt_num(*x),
                        fmt_num(*y),
                        fmt_num(*w),
                        fmt_num(*h)
                    )
                    .as_bytes(),
                );
            }
            Op::Line {
                x1,
                y1,
                x2,
                y2,
                color,
                width,
            } => {
                out.extend_from_slice(
                    format!(
                        "{} RG {} w {} {} m {} {} l S\n",
                        color_cmd(*color),
                        fmt_num(*width),
                        fmt_num(*x1),
                        fmt_num(*y1),
                        fmt_num(*x2),
                        fmt_num(*y2)
                    )
                    .as_bytes(),
                );
            }
        }
    }
    out
}

// ---------------------------------------------------------------------------
// PDF file assembly
// ---------------------------------------------------------------------------

fn hex_utf16be(text: &str) -> String {
    let mut s = String::from("FEFF");
    for unit in text.encode_utf16() {
        s.push_str(&format!("{:04X}", unit));
    }
    s
}

fn build_pdf(blocks: &[Block], title: &str) -> Vec<u8> {
    let pages = layout_blocks(blocks);

    // Object layout:
    //   1 = Catalog, 2 = Pages, 3 = Info, 4..=9 = fonts, then page/content pairs.
    let mut objects: Vec<Vec<u8>> = Vec::new();
    objects.push(Vec::new()); // 1 catalog
    objects.push(Vec::new()); // 2 pages
    objects.push(Vec::new()); // 3 info
    for (_, _, base) in Font::ALL {
        objects.push(
            format!(
                "<< /Type /Font /Subtype /Type1 /BaseFont /{} /Encoding /WinAnsiEncoding >>",
                base
            )
            .into_bytes(),
        );
    }
    let mut page_ids = Vec::new();
    for page in &pages {
        let page_id = objects.len() + 1;
        let content_id = page_id + 1;
        page_ids.push(page_id);
        let content = serialize_ops(&page.ops);
        let font_resources = Font::ALL
            .iter()
            .enumerate()
            .map(|(i, (_, res, _))| format!("/{} {} 0 R", res, 4 + i))
            .collect::<Vec<_>>()
            .join(" ");
        let page_obj = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {} {}] /Resources << /Font << {} >> >> /Contents {} 0 R >>",
            fmt_num(PAGE_W),
            fmt_num(PAGE_H),
            font_resources,
            content_id
        );
        objects.push(page_obj.into_bytes());
        let mut stream = format!("<< /Length {} >>\nstream\n", content.len()).into_bytes();
        stream.extend_from_slice(&content);
        stream.extend_from_slice(b"\nendstream");
        objects.push(stream);
    }
    let kids = page_ids
        .iter()
        .map(|id| format!("{} 0 R", id))
        .collect::<Vec<_>>()
        .join(" ");
    objects[0] = b"<< /Type /Catalog /Pages 2 0 R >>".to_vec();
    objects[1] = format!(
        "<< /Type /Pages /Kids [{}] /Count {} >>",
        kids,
        pages.len()
    )
    .into_bytes();
    objects[2] = format!(
        "<< /Title <{}> /Producer (Toolbox) >>",
        hex_utf16be(if title.is_empty() { "Document" } else { title })
    )
    .into_bytes();

    let mut out: Vec<u8> = Vec::new();
    out.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets = Vec::with_capacity(objects.len());
    for (idx, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", idx + 1).as_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref_offset = out.len();
    let count = objects.len() + 1;
    out.extend_from_slice(format!("xref\n0 {}\n", count).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n");
    for offset in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", offset).as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R /Info 3 0 R >>\nstartxref\n{}\n%%EOF\n",
            count, xref_offset
        )
        .as_bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(pdf: &[u8]) -> String {
        String::from_utf8_lossy(pdf).to_string()
    }

    #[test]
    fn markdown_pdf_has_valid_structure() {
        let md = "# Title\n\nHello **world** and `code`.\n\n- one\n- two\n\n1. first\n2. second\n\n> quote\n\n---\n\n```\nfn main() {}\n```\n\n| A | B |\n|---|---|\n| 1 | 2 |\n";
        let bytes = markdown_to_pdf_bytes(md, "Test Doc");
        assert!(bytes.starts_with(b"%PDF-"));
        let s = text_of(&bytes);
        assert!(s.contains("xref"));
        assert!(s.contains("trailer"));
        assert!(s.contains("%%EOF"));
        assert!(s.contains("/Type /Catalog"));
        assert!(s.contains("Page 1 of 1"));
        assert!(s.contains("(Title)"));
        assert!(s.contains("(Hello )"));
        assert!(s.contains("world"));
        assert!(s.contains("Page 1 of 1"));
    }

    #[test]
    fn html_to_pdf_decodes_entities_and_strips_tags() {
        let html = "<html><head><title>x</title><style>body{color:red}</style></head><body><h1>Hello &amp; World</h1><p>Some <b>bold</b> &mdash; text &lt;ok&gt;</p><ul><li>item</li></ul></body></html>";
        let bytes = html_to_pdf_bytes(html, "HTML");
        let s = text_of(&bytes);
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(s.contains("Hello & World"));
        assert!(s.contains("bold"));
        assert!(s.contains("text <ok>"));
        assert!(!s.contains("color:red"));
        assert!(s.contains("item"));
    }

    #[test]
    fn plain_text_pdf_wraps_and_escapes() {
        let long = "word ".repeat(200);
        let text = format!("Line (one) \\ with specials\n\n{}", long);
        let bytes = text_to_pdf_bytes(&text, "Plain");
        let s = text_of(&bytes);
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(s.contains("(Line)"));
        assert!(s.contains("\\(one\\)"));
        assert!(s.contains("\\\\"));
        assert!(s.contains("Page 2 of "));
    }

    #[test]
    fn non_winansi_characters_are_sanitized() {
        let bytes = markdown_to_pdf_bytes("# Héllo — 世界 ✓ €\n\nText → more", "Ünïcode");
        let s = text_of(&bytes);
        assert!(bytes.starts_with(b"%PDF-"));
        assert!(!s.contains("世界"));
        assert!(s.contains("H"));
        assert!(s.contains("->"));
        // Title is stored as UTF-16BE hex.
        assert!(s.contains("/Title <FEFF"));
    }

    #[test]
    fn writes_pdf_file() {
        let dir = tempfile::tempdir().unwrap();
        let dst = dir.path().join("out.pdf");
        render_pdf("<p>hi</p>", dst.to_str().unwrap(), None, "t").unwrap();
        let bytes = fs::read(&dst).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        let txt_dst = dir.path().join("plain.pdf");
        render_pdf("", txt_dst.to_str().unwrap(), Some("hello"), "t").unwrap();
        assert!(fs::read(&txt_dst).unwrap().starts_with(b"%PDF-"));
    }
}
