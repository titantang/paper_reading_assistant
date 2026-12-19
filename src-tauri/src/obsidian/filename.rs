//! Deterministic Paper Note filename generation and sanitization.
//!
//! Convention: `{year} - {FirstAuthor} - {ShortTitle}.md`, preserving Unicode,
//! cleaning Obsidian link-breaking characters, leading dots, and trailing
//! spaces/dots. Collisions append ` (2)`, ` (3)`, ...

pub const MAX_FILENAME_BYTES: usize = 255;
const MAX_SHORT_TITLE_CHARS: usize = 80;
const MAX_SHORT_TITLE_BYTES: usize = 180;

/// Remove characters that break Obsidian links or macOS filenames, collapse
/// whitespace, strip leading dots, and trim trailing spaces/dots.
pub fn sanitize_component(input: &str) -> String {
    // Replace multi-character forbidden tokens first.
    let mut cleaned = input
        .replace("[[", " ")
        .replace("]]", " ")
        .replace("%%", " ");

    // Replace forbidden single characters / control / NUL with spaces.
    cleaned = cleaned
        .chars()
        .map(|ch| match ch {
            '#' | '|' | '^' | ':' | '/' | '\\' | '\u{0}' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();

    // Collapse whitespace (including newlines/tabs) into single spaces.
    let mut collapsed = String::with_capacity(cleaned.len());
    let mut last_space = false;
    for ch in cleaned.chars() {
        if ch.is_whitespace() {
            if !last_space && !collapsed.is_empty() {
                collapsed.push(' ');
            }
            last_space = true;
        } else {
            collapsed.push(ch);
            last_space = false;
        }
    }

    // Remove leading dots, then trim trailing spaces and dots repeatedly.
    let mut result = collapsed.trim_start_matches('.').to_string();
    loop {
        let trimmed = result.trim_end_matches([' ', '.']);
        if trimmed.len() == result.len() {
            break;
        }
        result = trimmed.to_string();
    }
    if result.is_empty() {
        "Untitled".to_string()
    } else {
        result
    }
}

fn truncate_chars_bytes(input: &str, max_chars: usize, max_bytes: usize) -> String {
    let mut out = String::new();
    for (idx, ch) in input.chars().enumerate() {
        if idx >= max_chars || out.len() + ch.len_utf8() > max_bytes {
            break;
        }
        out.push(ch);
    }
    // Avoid ending on a trailing space after truncation.
    out.trim_end_matches(' ').to_string()
}

fn short_title(title: &str) -> String {
    let collapsed: String = title.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return "Untitled".to_string();
    }
    let sanitized = sanitize_component(&collapsed);
    let mut words = sanitized.split(' ');
    let mut selected: Vec<&str> = Vec::new();
    let mut char_count = 0usize;
    let mut byte_count = 0usize;
    for word in words.by_ref() {
        let extra = if selected.is_empty() { 0 } else { 1 };
        if char_count + extra + word.chars().count() > MAX_SHORT_TITLE_CHARS
            || byte_count + extra + word.len() > MAX_SHORT_TITLE_BYTES
        {
            break;
        }
        selected.push(word);
        char_count += extra + word.chars().count();
        byte_count += extra + word.len();
    }
    if selected.is_empty() {
        truncate_chars_bytes(
            sanitized.split(' ').next().unwrap_or("Untitled"),
            MAX_SHORT_TITLE_CHARS,
            MAX_SHORT_TITLE_BYTES,
        )
    } else {
        selected.join(" ")
    }
}

/// Build the preferred (unsuffixed) note filename including `.md`.
pub fn build_note_filename(year: Option<i64>, authors: &[String], title: &str) -> String {
    let year_part = year
        .map(|value| value.to_string())
        .unwrap_or_else(|| "Unknown".to_string());
    let author_part = authors
        .iter()
        .map(|value| value.trim())
        .find(|value| !value.is_empty())
        .map(sanitize_component)
        .unwrap_or_else(|| "Unknown".to_string());
    let title_part = short_title(title);

    let mut name = format!("{year_part} - {author_part} - {title_part}");
    let max_without_ext = MAX_FILENAME_BYTES.saturating_sub(".md".len());
    if name.len() > max_without_ext {
        // Truncate title part by bytes/chars while preserving year/author.
        let prefix = format!("{year_part} - {author_part} - ");
        let available = max_without_ext.saturating_sub(prefix.len());
        let truncated = truncate_chars_bytes(&title_part, MAX_SHORT_TITLE_CHARS, available);
        let truncated = if truncated.is_empty() {
            "Untitled".to_string()
        } else {
            truncated
        };
        name = format!("{prefix}{truncated}");
    }
    format!("{name}.md")
}

/// Append a collision suffix before `.md`: n<=1 returns base unchanged.
pub fn with_collision_suffix(base: &str, n: u32) -> String {
    if n <= 1 {
        return base.to_string();
    }
    let (stem, ext) = match base.strip_suffix(".md") {
        Some(stem) => (stem, ".md"),
        None => (base, ""),
    };
    format!("{stem} ({n}){ext}")
}

/// Sibling conflict-copy filename:
/// `{stem} (conflict YYYY-MM-DD HHmm).md`, with a collision suffix
/// ` ({n})` when a copy for the same minute already exists (n >= 2).
pub fn conflict_copy_filename(note_file_name: &str, timestamp: &str, n: u32) -> String {
    let stem = note_file_name.strip_suffix(".md").unwrap_or(note_file_name);
    let base = format!("{stem} (conflict {timestamp})");
    if n <= 1 {
        format!("{base}.md")
    } else {
        format!("{base} ({n}).md")
    }
}

/// Conflict copies are deliberately excluded from Paper Note matching so they
/// never enter sync even though they keep the source frontmatter.
pub fn is_conflict_copy_filename(name: &str) -> bool {
    name.ends_with(".md") && name.contains(" (conflict ")
}
