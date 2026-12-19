//! Deterministic Paper Note renderer (spec §7.2–§7.4).
//!
//! Frontmatter fixed properties are rendered with stable types, YAML special
//! values are double-quoted, user extra properties are preserved, and only the
//! managed region between `%% paper-assistant:start %%` and
//! `%% paper-assistant:end %%` is regenerated.

use crate::error::AppError;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use time::format_description::FormatItem;
use time::macros::format_description;
use time::{OffsetDateTime, UtcOffset};

pub const REGION_START: &str = "%% paper-assistant:start %%";
pub const REGION_END: &str = "%% paper-assistant:end %%";

const DATE_FORMAT: &[FormatItem<'static>] = format_description!("[year]-[month]-[day]");
const DATETIME_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second]");
const CONFLICT_TIMESTAMP_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day] [hour][minute]");

const FIXED_PROPERTIES: &[&str] = &[
    "paper_id", "title", "authors", "year", "tags", "source", "venue", "doi", "arxiv", "created",
    "updated",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TitleLanguage {
    #[default]
    Zh,
    En,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RenderOptions {
    pub title_language: TitleLanguage,
    pub include_translation_snapshot: bool,
    pub extra_tags: Vec<String>,
}

impl Default for RenderOptions {
    fn default() -> Self {
        Self {
            title_language: TitleLanguage::Zh,
            include_translation_snapshot: true,
            extra_tags: Vec::new(),
        }
    }
}

/// Safe, persisted template options exposed to the Settings UI. The template
/// body itself is fixed in Rust; no arbitrary user template files exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TemplateOptions {
    pub title_language: TitleLanguage,
    pub include_translation_snapshot: bool,
    pub extra_tags: Vec<String>,
}

impl Default for TemplateOptions {
    fn default() -> Self {
        Self {
            title_language: TitleLanguage::Zh,
            include_translation_snapshot: true,
            extra_tags: vec![crate::obsidian::settings::DEFAULT_TEMPLATE_TAG.to_string()],
        }
    }
}

impl TemplateOptions {
    pub fn render_options(&self) -> RenderOptions {
        RenderOptions {
            title_language: self.title_language,
            include_translation_snapshot: self.include_translation_snapshot,
            extra_tags: self.extra_tags.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderPaper {
    pub id: String,
    pub title: String,
    pub authors: Vec<String>,
    pub year: Option<i64>,
    pub venue: Option<String>,
    pub doi: Option<String>,
    pub arxiv: Option<String>,
    pub tags: Vec<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderHighlight {
    pub id: String,
    pub page_index: i64,
    pub quote_exact: String,
    pub translation_snapshot: Option<String>,
    pub note_body: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderExcerpt {
    pub id: String,
    pub highlight_id: Option<String>,
    pub page_index: Option<i64>,
    pub model_id: String,
    pub answer_markdown: String,
    pub created_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderInput {
    pub paper: RenderPaper,
    pub highlights: Vec<RenderHighlight>,
    pub excerpts: Vec<RenderExcerpt>,
}

/// Stable Obsidian-safe short id derived from the Highlight id.
pub fn short_highlight_id(id: &str) -> String {
    let digest = Sha256::digest(id.as_bytes());
    let mut out = String::with_capacity(8);
    for byte in digest.iter().take(4) {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub fn yaml_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    out.push('"');
    for ch in value.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn parse_local_offset(ts: &str, offset: UtcOffset) -> Option<OffsetDateTime> {
    OffsetDateTime::parse(ts, &time::format_description::well_known::Rfc3339)
        .ok()
        .map(|parsed| parsed.to_offset(offset))
}

pub fn format_local_datetime_from_utc(ts: &str, offset: UtcOffset) -> Option<String> {
    let local = parse_local_offset(ts, offset)?;
    local.format(DATETIME_FORMAT).ok()
}

pub fn format_local_date_from_utc(ts: &str, offset: UtcOffset) -> String {
    if let Some(local) = parse_local_offset(ts, offset) {
        if let Ok(formatted) = local.format(DATE_FORMAT) {
            return formatted;
        }
    }
    ts.get(..10).unwrap_or(ts).to_string()
}

pub fn format_local_datetime(now_utc: OffsetDateTime, offset: UtcOffset) -> String {
    now_utc
        .to_offset(offset)
        .format(DATETIME_FORMAT)
        .unwrap_or_else(|_| "1970-01-01T00:00:00".to_string())
}

/// Local `YYYY-MM-DD HHmm` stamp used for conflict-copy filenames.
pub fn format_conflict_timestamp(now_utc: OffsetDateTime, offset: UtcOffset) -> String {
    now_utc
        .to_offset(offset)
        .format(CONFLICT_TIMESTAMP_FORMAT)
        .unwrap_or_else(|_| "1970-01-01 0000".to_string())
}

struct FmBlock {
    key: Option<String>,
    lines: Vec<String>,
}

fn top_level_key(line: &str) -> Option<String> {
    if line.starts_with(' ')
        || line.starts_with('\t')
        || line.trim().is_empty()
        || line.trim_start().starts_with('#')
        || line.trim_start().starts_with("- ")
    {
        return None;
    }
    let (key, _) = if line.starts_with('"') || line.starts_with('\'') {
        let quote = line.chars().next()?;
        let mut escaped = false;
        let mut closing = None;
        for (index, ch) in line.char_indices().skip(1) {
            if quote == '"' && ch == '\\' && !escaped {
                escaped = true;
                continue;
            }
            if ch == quote && !escaped {
                closing = Some(index);
                break;
            }
            escaped = false;
        }
        let closing = closing?;
        let after = line[closing + quote.len_utf8()..].trim_start();
        after.strip_prefix(':')?;
        let key_raw = &line[..closing + quote.len_utf8()];
        (parse_yaml_scalar(key_raw), "")
    } else {
        let (key, rest) = line.split_once(':')?;
        (key.trim().to_string(), rest)
    };
    if key.is_empty() {
        return None;
    }
    Some(key)
}

fn parse_fm_blocks(lines: &[String]) -> Vec<FmBlock> {
    let mut blocks: Vec<FmBlock> = Vec::new();
    for line in lines {
        if let Some(key) = top_level_key(line) {
            blocks.push(FmBlock {
                key: Some(key),
                lines: vec![line.clone()],
            });
        } else if let Some(last) = blocks.last_mut() {
            last.lines.push(line.clone());
        } else {
            blocks.push(FmBlock {
                key: None,
                lines: vec![line.clone()],
            });
        }
    }
    blocks
}

fn split_frontmatter(content: &str) -> (Option<Vec<String>>, &str) {
    // Accept UTF-8 BOM and either LF or CRLF frontmatter delimiters.
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let rest = match content.strip_prefix("---\r\n") {
        Some(rest) => rest,
        None => match content.strip_prefix("---\n") {
            Some(rest) => rest,
            None => return (None, content),
        },
    };
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let without_newline = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = without_newline
            .strip_suffix('\r')
            .unwrap_or(without_newline);
        if trimmed == "---" || trimmed == "..." {
            let fm_text = &rest[..offset];
            let fm_text = fm_text.strip_suffix('\n').unwrap_or(fm_text);
            let fm_text = fm_text.strip_suffix('\r').unwrap_or(fm_text);
            let lines: Vec<String> = if fm_text.is_empty() {
                Vec::new()
            } else {
                fm_text
                    .split('\n')
                    .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
                    .collect()
            };
            let body = &rest[offset + line.len()..];
            return (Some(lines), body);
        }
        offset += line.len();
    }
    (None, content)
}

fn parse_yaml_scalar(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.starts_with('"') && trimmed.ends_with('"') && trimmed.len() >= 2 {
        let inner = &trimmed[1..trimmed.len() - 1];
        let mut out = String::new();
        let mut chars = inner.chars();
        while let Some(ch) = chars.next() {
            if ch == '\\' {
                match chars.next() {
                    Some('n') => out.push('\n'),
                    Some('r') => out.push('\r'),
                    Some('t') => out.push('\t'),
                    Some('"') => out.push('"'),
                    Some('\\') => out.push('\\'),
                    Some(other) => {
                        out.push('\\');
                        out.push(other);
                    }
                    None => out.push('\\'),
                }
            } else {
                out.push(ch);
            }
        }
        out
    } else if trimmed.starts_with('\'') && trimmed.ends_with('\'') && trimmed.len() >= 2 {
        trimmed[1..trimmed.len() - 1].replace("''", "'")
    } else {
        trimmed.to_string()
    }
}

fn field_value_in_frontmatter(frontmatter: &[String], key: &str) -> Option<String> {
    for block in parse_fm_blocks(frontmatter) {
        if block.key.as_deref() == Some(key) {
            let first = block.lines.first()?;
            let (_, raw) = first.split_once(':')?;
            let value = parse_yaml_scalar(raw);
            if value.is_empty() {
                return None;
            }
            return Some(value);
        }
    }
    None
}

fn extract_frontmatter_field(content: &str, key: &str) -> Option<String> {
    let (frontmatter, _) = split_frontmatter(content);
    let frontmatter = frontmatter?;
    field_value_in_frontmatter(&frontmatter, key)
}

/// Frontmatter `paper_id` of an existing note, if present.
pub fn extract_paper_id(content: &str) -> Option<String> {
    extract_frontmatter_field(content, "paper_id")
}

/// Existing frontmatter `updated` value, if present.
pub fn existing_updated(content: &str) -> Option<String> {
    extract_frontmatter_field(content, "updated")
}

fn push_list_item(out: &mut String, value: &str) {
    out.push_str("  - ");
    out.push_str(&yaml_quote(value));
    out.push('\n');
}

fn render_frontmatter(
    paper: &RenderPaper,
    extra_blocks: &[FmBlock],
    created_local: &str,
    updated_local: &str,
    options: &RenderOptions,
) -> String {
    let mut out = String::from("---\n");
    out.push_str(&format!("paper_id: {}\n", yaml_quote(&paper.id)));
    out.push_str(&format!("title: {}\n", yaml_quote(&paper.title)));
    if paper.authors.is_empty() {
        out.push_str("authors: []\n");
    } else {
        out.push_str("authors:\n");
        for author in &paper.authors {
            push_list_item(&mut out, author);
        }
    }
    match paper.year {
        Some(year) => out.push_str(&format!("year: {year}\n")),
        None => out.push_str("year: null\n"),
    }
    let mut tags: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();
    for tag in std::iter::once("paper-reading".to_string())
        .chain(paper.tags.iter().cloned())
        .chain(options.extra_tags.iter().cloned())
    {
        let cleaned = tag.trim().trim_start_matches('#').trim();
        if cleaned.is_empty() {
            continue;
        }
        let key = cleaned.to_lowercase();
        if seen.insert(key) {
            tags.push(cleaned.to_string());
        }
    }
    out.push_str("tags:\n");
    for tag in &tags {
        push_list_item(&mut out, tag);
    }
    out.push_str(&format!(
        "source: {}\n",
        yaml_quote(&format!("library/pdfs/{}.pdf", paper.id))
    ));
    for (key, value) in [
        ("venue", paper.venue.as_deref()),
        ("doi", paper.doi.as_deref()),
        ("arxiv", paper.arxiv.as_deref()),
    ] {
        if let Some(value) = value.map(str::trim).filter(|value| !value.is_empty()) {
            out.push_str(&format!("{key}: {}\n", yaml_quote(value)));
        }
    }
    // Obsidian datetime format is unquoted local `YYYY-MM-DDTHH:mm:ss`.
    out.push_str(&format!("created: {created_local}\n"));
    out.push_str(&format!("updated: {updated_local}\n"));
    for block in extra_blocks {
        if block
            .key
            .as_deref()
            .is_some_and(|key| FIXED_PROPERTIES.contains(&key))
        {
            continue;
        }
        out.push_str(&block.lines.join("\n"));
        out.push('\n');
    }
    out.push_str("---\n");
    out
}

fn blockquote_line(raw: &str) -> String {
    if raw.is_empty() {
        ">".to_string()
    } else {
        format!("> {raw}")
    }
}

fn excerpt_callout_lines(excerpt: &RenderExcerpt, offset: UtcOffset) -> Vec<String> {
    let date = format_local_date_from_utc(&excerpt.created_at, offset);
    let mut lines: Vec<String> = vec![format!(
        "> [!note] AI Excerpt — {}, {}",
        excerpt.model_id, date
    )];
    let answer = excerpt.answer_markdown.trim_end_matches(['\r', '\n']);
    for line in answer.split('\n') {
        if line.is_empty() {
            lines.push(">".to_string());
        } else {
            lines.push(format!("> {line}"));
        }
    }
    lines
}

fn render_highlight_entry(
    highlight: &RenderHighlight,
    excerpts: &[&RenderExcerpt],
    offset: UtcOffset,
    options: &RenderOptions,
) -> String {
    let (translation_label, note_label) = match options.title_language {
        TitleLanguage::Zh => ("**译文：**", "**笔记：**"),
        TitleLanguage::En => ("**Translation:**", "**Note:**"),
    };
    let mut raw_outer: Vec<String> = vec!["[!quote]".to_string()];
    let quote = highlight.quote_exact.trim_end_matches(['\r', '\n']);
    for line in quote.split('\n') {
        raw_outer.push(line.to_string());
    }
    if options.include_translation_snapshot {
        if let Some(snapshot) = highlight
            .translation_snapshot
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            let snapshot = snapshot.trim_end_matches(['\r', '\n']);
            for (index, line) in snapshot.split('\n').enumerate() {
                if index == 0 {
                    raw_outer.push(format!("{translation_label} {line}"));
                } else if line.is_empty() {
                    raw_outer.push(String::new());
                } else {
                    raw_outer.push(line.to_string());
                }
            }
        }
    }
    if let Some(note) = highlight
        .note_body
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        let note = note.trim_end_matches(['\r', '\n']);
        for (index, line) in note.split('\n').enumerate() {
            if index == 0 {
                raw_outer.push(format!("{note_label} {line}"));
            } else if line.is_empty() {
                raw_outer.push(String::new());
            } else {
                raw_outer.push(line.to_string());
            }
        }
    }
    if !excerpts.is_empty() {
        raw_outer.push(String::new());
        for (index, excerpt) in excerpts.iter().enumerate() {
            if index > 0 {
                raw_outer.push(String::new());
            }
            raw_outer.extend(excerpt_callout_lines(excerpt, offset));
        }
    }
    let mut out_lines: Vec<String> = raw_outer.iter().map(|line| blockquote_line(line)).collect();
    let date = format_local_date_from_utc(&highlight.created_at, offset);
    out_lines.push(String::new());
    out_lines.push(format!("p. {} · added {date}", highlight.page_index + 1));
    out_lines.push(format!("^hl-{}", short_highlight_id(&highlight.id)));
    out_lines.join("\n")
}

fn render_managed_region(
    input: &RenderInput,
    offset: UtcOffset,
    options: &RenderOptions,
) -> String {
    let (highlights_heading, explanations_heading, page_prefix, page_suffix) =
        match options.title_language {
            TitleLanguage::Zh => ("## 高亮", "## AI 解释", "### 第 ", " 页"),
            TitleLanguage::En => ("## Highlights", "## AI Explanations", "### Page ", ""),
        };

    let mut highlights: Vec<&RenderHighlight> = input.highlights.iter().collect();
    highlights.sort_by(|a, b| {
        a.page_index
            .cmp(&b.page_index)
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });

    let mut sections: Vec<String> = Vec::new();
    let mut highlight_section = highlights_heading.to_string();
    let mut current_page: Option<i64> = None;
    for highlight in highlights {
        let mut excerpts: Vec<&RenderExcerpt> = input
            .excerpts
            .iter()
            .filter(|excerpt| excerpt.highlight_id.as_deref() == Some(highlight.id.as_str()))
            .collect();
        excerpts.sort_by(|a, b| {
            a.created_at
                .cmp(&b.created_at)
                .then_with(|| a.id.cmp(&b.id))
        });
        if current_page != Some(highlight.page_index) {
            current_page = Some(highlight.page_index);
            highlight_section.push_str(&format!(
                "\n\n{page_prefix}{}{page_suffix}",
                highlight.page_index + 1
            ));
        }
        highlight_section.push_str("\n\n");
        highlight_section.push_str(&render_highlight_entry(
            highlight, &excerpts, offset, options,
        ));
    }
    sections.push(highlight_section);

    let mut standalone: Vec<&RenderExcerpt> = input
        .excerpts
        .iter()
        .filter(|excerpt| excerpt.highlight_id.is_none())
        .collect();
    standalone.sort_by(|a, b| {
        let page_order = |value: Option<i64>| match value {
            Some(page) => (0i64, page),
            None => (1i64, 0),
        };
        page_order(a.page_index)
            .cmp(&page_order(b.page_index))
            .then_with(|| a.created_at.cmp(&b.created_at))
            .then_with(|| a.id.cmp(&b.id))
    });
    if !standalone.is_empty() {
        let mut ai_section = explanations_heading.to_string();
        let mut current_page: Option<Option<i64>> = None;
        for excerpt in standalone {
            if current_page != Some(excerpt.page_index) {
                current_page = Some(excerpt.page_index);
                match excerpt.page_index {
                    Some(page) => {
                        ai_section.push_str(&format!("\n\n{page_prefix}{}{page_suffix}", page + 1))
                    }
                    None => {
                        let label = match options.title_language {
                            TitleLanguage::Zh => "### 未指定页",
                            TitleLanguage::En => "### Unassigned page",
                        };
                        ai_section.push_str("\n\n");
                        ai_section.push_str(label);
                    }
                }
            }
            ai_section.push_str("\n\n");
            ai_section.push_str(&excerpt_callout_lines(excerpt, offset).join("\n"));
        }
        sections.push(ai_section);
    }

    format!("{REGION_START}\n{}\n{REGION_END}\n", sections.join("\n\n"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ManagedRegionSpan {
    start_line_start: usize,
    end_line_end: usize,
}

fn find_managed_region(body: &str) -> Result<Option<ManagedRegionSpan>, AppError> {
    let mut start: Option<(usize, usize)> = None;
    let mut end: Option<(usize, usize)> = None;
    let mut offset = 0usize;
    for line in body.split_inclusive('\n') {
        let without_newline = line.strip_suffix('\n').unwrap_or(line);
        let trimmed = without_newline
            .strip_suffix('\r')
            .unwrap_or(without_newline);
        let trimmed = trimmed.trim();
        if trimmed == REGION_START && start.is_none() {
            start = Some((offset, offset + line.len()));
        } else if trimmed == REGION_END {
            if let Some((start_offset, _)) = start {
                if offset >= start_offset {
                    end = Some((offset, offset + line.len()));
                    break;
                }
            }
        }
        offset += line.len();
    }
    match (start, end) {
        (None, None) => Ok(None),
        (Some(_), Some((_, end_end))) => {
            let start_line_start = start.unwrap().0;
            Ok(Some(ManagedRegionSpan {
                start_line_start,
                end_line_end: end_end,
            }))
        }
        _ => Err(AppError::conflict(
            "笔记中的 Obsidian 托管区标记不完整，已暂停同步以保护用户内容",
        )),
    }
}

fn replace_managed_region(body: &str, managed: &str) -> Result<String, AppError> {
    match find_managed_region(body)? {
        Some(span) => {
            let prefix = &body[..span.start_line_start];
            let suffix = &body[span.end_line_end..];
            Ok(format!("{prefix}{managed}{suffix}"))
        }
        None => {
            if body.trim().is_empty() {
                return Ok(managed.to_string());
            }
            let mut out = body.to_string();
            if !out.ends_with('\n') {
                out.push_str("\n\n");
            } else if !out.ends_with("\n\n") {
                out.push('\n');
            }
            out.push_str(managed);
            Ok(out)
        }
    }
}

/// Render a complete Paper Note. `updated_local` is the local Obsidian
/// datetime (`YYYY-MM-DDTHH:mm:ss`); `existing` preserves user properties and
/// content outside the managed region.
pub fn render_note(
    input: &RenderInput,
    existing: Option<&str>,
    updated_local: &str,
    offset: UtcOffset,
    options: &RenderOptions,
) -> Result<String, AppError> {
    let (existing_frontmatter, existing_body) = match existing {
        Some(content) => split_frontmatter(content),
        None => (None, ""),
    };
    let created_local = existing_frontmatter
        .as_ref()
        .and_then(|lines| field_value_in_frontmatter(lines, "created"))
        .or_else(|| format_local_datetime_from_utc(&input.paper.created_at, offset))
        .unwrap_or_else(|| updated_local.to_string());
    let extra_blocks = existing_frontmatter
        .as_ref()
        .map(|lines| parse_fm_blocks(lines))
        .unwrap_or_default();
    let frontmatter = render_frontmatter(
        &input.paper,
        &extra_blocks,
        &created_local,
        updated_local,
        options,
    );
    let managed = render_managed_region(input, offset, options);
    let body = match existing {
        Some(_) => replace_managed_region(existing_body, &managed)?,
        None => format!("\n# {}\n\n{}", input.paper.title, managed),
    };
    Ok(format!("{frontmatter}{body}"))
}

/// Deterministic read-only sample Paper Note used by the Settings template
/// preview. Never writes to the vault.
pub fn render_sample_preview(options: &RenderOptions) -> Result<String, AppError> {
    let input = RenderInput {
        paper: RenderPaper {
            id: "0193b1a0-0000-7000-8000-000000000001".to_string(),
            title: "Sparse Mixture Routing".to_string(),
            authors: vec!["Wei Chen".to_string(), "Ada Lovelace".to_string()],
            year: Some(2026),
            venue: Some("NeurIPS".to_string()),
            doi: None,
            arxiv: None,
            tags: vec!["ml".to_string()],
            created_at: "2026-01-15T02:00:00.000Z".to_string(),
        },
        highlights: vec![RenderHighlight {
            id: "0193b1a0-0000-7000-8000-000000000101".to_string(),
            page_index: 0,
            quote_exact: "The sample quote from the paper.".to_string(),
            translation_snapshot: Some("示例译文快照".to_string()),
            note_body: Some("示例高亮笔记".to_string()),
            created_at: "2026-01-15T03:00:00.000Z".to_string(),
        }],
        excerpts: vec![
            RenderExcerpt {
                id: "0193b1a0-0000-7000-8000-000000000501".to_string(),
                highlight_id: Some("0193b1a0-0000-7000-8000-000000000101".to_string()),
                page_index: Some(0),
                model_id: "sample-model".to_string(),
                answer_markdown: "Sample nested AI excerpt.".to_string(),
                created_at: "2026-01-15T04:00:00.000Z".to_string(),
            },
            RenderExcerpt {
                id: "0193b1a0-0000-7000-8000-000000000502".to_string(),
                highlight_id: None,
                page_index: Some(1),
                model_id: "sample-model".to_string(),
                answer_markdown: "Sample standalone AI excerpt.".to_string(),
                created_at: "2026-01-15T05:00:00.000Z".to_string(),
            },
        ],
    };
    render_note(
        &input,
        None,
        "2026-01-15T10:30:00",
        UtcOffset::UTC,
        options,
    )
}
