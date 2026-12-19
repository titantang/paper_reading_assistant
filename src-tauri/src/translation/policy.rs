//! Deterministic translation block policy, source-language detection, and
//! inline math/citation placeholder protection.
//!
//! This module is the Rust-side authority for AC-TRN-12 / AC-TXT-04: hard-skip
//! kinds never enter a Provider request, target-language blocks are skipped,
//! and protected inline markers are validated by token count before a
//! translation is accepted or cached.

use std::fmt;

/// Kinds that are sent to translation (target-language skip is separate).
pub const TRANSLATABLE_KINDS: [&str; 6] = [
    "title",
    "abstract",
    "body",
    "section_heading",
    "caption",
    "footnote",
];

/// Kinds that are always skipped and never sent to a Provider.
pub const HARD_SKIP_KINDS: [&str; 7] = [
    "formula",
    "figure_table_internal",
    "code",
    "reference_entry",
    "header",
    "footer",
    "numeric_citation",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockPolicy {
    pub translatable: bool,
    pub skip_reason: Option<&'static str>,
}

/// Policy for a known Text Block kind; `None` for an unknown kind.
pub fn policy_for_kind(kind: &str) -> Option<BlockPolicy> {
    if TRANSLATABLE_KINDS.contains(&kind) {
        return Some(BlockPolicy {
            translatable: true,
            skip_reason: None,
        });
    }
    let reason = match kind {
        "formula" => "公式不翻译",
        "figure_table_internal" => "图/表内部内容不翻译",
        "code" => "代码不翻译",
        "reference_entry" => "参考文献条目不翻译",
        "header" => "页眉不翻译",
        "footer" => "页脚不翻译",
        "numeric_citation" => "纯数字或引用标记不翻译",
        _ => return None,
    };
    Some(BlockPolicy {
        translatable: false,
        skip_reason: Some(reason),
    })
}

pub fn is_translatable_kind(kind: &str) -> bool {
    policy_for_kind(kind).map(|p| p.translatable).unwrap_or(false)
}

/// Deterministic source-language detection for the supported MVP language
/// pairs. Returns a base language tag (`en`, `zh`, `ja`, `ko`).
pub fn detect_language(text: &str) -> &'static str {
    let mut cjk = 0u32;
    let mut kana = 0u32;
    let mut hangul = 0u32;
    let mut latin = 0u32;

    for ch in text.chars() {
        let code = ch as u32;
        if (0x3040..=0x30FF).contains(&code) {
            kana += 1;
        } else if (0xAC00..=0xD7AF).contains(&code) {
            hangul += 1;
        } else if (0x3400..=0x4DBF).contains(&code) || (0x4E00..=0x9FFF).contains(&code) {
            cjk += 1;
        } else if ch.is_alphabetic() {
            latin += 1;
        }
    }

    if kana > 0 && (kana + cjk) > 0 {
        "ja"
    } else if hangul > 0 {
        "ko"
    } else if cjk > 0 && cjk * 2 >= latin {
        "zh"
    } else {
        "en"
    }
}

/// Base language subtag (`zh-CN` -> `zh`).
pub fn base_language_tag(tag: &str) -> String {
    tag.trim()
        .split(['-', '_'])
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Whether a Text Block is already in the effective target language and must
/// be skipped.
pub fn is_target_language_block(text: &str, target_language: &str) -> bool {
    let target = base_language_tag(target_language);
    if target.is_empty() {
        return false;
    }
    let detected = detect_language(text);
    detected == target
}

pub fn target_language_skip_reason(target_language: &str) -> String {
    format!("已是目标语言（{target_language}）")
}

/// Placeholder token for the 1-based `index`.
pub fn placeholder_token(index: usize) -> String {
    format!("⟦PH{index}⟧")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtectedText {
    /// Source text with inline math/citation spans replaced by placeholder
    /// tokens. This is the only text sent to a Provider.
    pub protected: String,
    /// Original inline spans, indexed by token index - 1.
    pub placeholders: Vec<String>,
}

impl ProtectedText {
    pub fn is_protected(&self) -> bool {
        !self.placeholders.is_empty()
    }
}

/// Protect inline math and citation markers with opaque placeholder tokens.
/// Returns the protected text and the ordered originals for restoration.
pub fn protect_inline_markers(text: &str) -> ProtectedText {
    let spans = find_protected_spans(text);
    let mut protected = String::with_capacity(text.len());
    let mut placeholders = Vec::with_capacity(spans.len());
    let mut cursor = 0usize;
    for (start, end) in spans {
        if start < cursor || end > text.len() || start >= end {
            continue;
        }
        protected.push_str(&text[cursor..start]);
        placeholders.push(text[start..end].to_string());
        protected.push_str(&placeholder_token(placeholders.len()));
        cursor = end;
    }
    protected.push_str(&text[cursor..]);
    ProtectedText {
        protected,
        placeholders,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlaceholderError {
    UnknownToken,
    CountMismatch {
        index: usize,
        expected: usize,
        actual: usize,
    },
}

impl fmt::Display for PlaceholderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            PlaceholderError::UnknownToken => {
                write!(f, "译文包含未知或损坏的占位符令牌")
            }
            PlaceholderError::CountMismatch {
                index,
                expected,
                actual,
            } => write!(
                f,
                "占位符令牌计数不一致：PH{index} 期望 {expected} 个，实际 {actual} 个"
            ),
        }
    }
}

/// Validate placeholder token counts in a translated block and restore the
/// original inline math/citation markers.
pub fn restore_placeholders(
    translated: &str,
    protected: &ProtectedText,
) -> Result<String, PlaceholderError> {
    let chars: Vec<char> = translated.chars().collect();
    let mut counts = vec![0usize; protected.placeholders.len()];
    let mut output = String::with_capacity(translated.len());
    let mut index = 0usize;
    while index < chars.len() {
        if chars[index] == '⟦' {
            let mut cursor = index + 1;
            if cursor >= chars.len() || chars[cursor] != 'P' {
                return Err(PlaceholderError::UnknownToken);
            }
            cursor += 1;
            if cursor >= chars.len() || chars[cursor] != 'H' {
                return Err(PlaceholderError::UnknownToken);
            }
            cursor += 1;
            let digits_start = cursor;
            let mut token_index = 0usize;
            while cursor < chars.len() && chars[cursor].is_ascii_digit() {
                token_index = token_index
                    .saturating_mul(10)
                    .saturating_add((chars[cursor] as u8 - b'0') as usize);
                cursor += 1;
            }
            if cursor == digits_start || cursor >= chars.len() || chars[cursor] != '⟧' {
                return Err(PlaceholderError::UnknownToken);
            }
            if token_index == 0 || token_index > protected.placeholders.len() {
                return Err(PlaceholderError::UnknownToken);
            }
            counts[token_index - 1] += 1;
            output.push_str(&protected.placeholders[token_index - 1]);
            index = cursor + 1;
        } else {
            output.push(chars[index]);
            index += 1;
        }
    }
    for (position, count) in counts.iter().enumerate() {
        if *count != 1 {
            return Err(PlaceholderError::CountMismatch {
                index: position + 1,
                expected: 1,
                actual: *count,
            });
        }
    }
    Ok(output)
}

fn find_protected_spans(text: &str) -> Vec<(usize, usize)> {
    let bytes = text.as_bytes();
    let mut spans = Vec::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let byte = bytes[i];
        let mut matched: Option<(usize, usize)> = None;
        if byte == b'$' {
            matched = match_dollar_span(text, i);
        } else if byte == b'\\' {
            matched = match_latex_span(text, i);
        } else if byte == b'[' {
            matched = match_bracket_citation(text, i);
        } else if byte == b'(' {
            matched = match_parenthetical_citation(text, i);
        }
        if let Some((start, end)) = matched {
            spans.push((start, end));
            i = end;
        } else {
            i += text[i..].chars().next().map(char::len_utf8).unwrap_or(1);
        }
    }
    spans
}

fn match_dollar_span(text: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    if bytes.get(start + 1) == Some(&b'$') {
        let close = find_delimiter_before_newline(text, start + 2, "$$")?;
        if close > start + 2 {
            return Some((start, close + 2));
        }
        return None;
    }
    let mut cursor = start + 1;
    while cursor < bytes.len() {
        match bytes[cursor] {
            b'\n' | b'\r' => return None,
            b'\\' => cursor += 2,
            b'$' => {
                if cursor == start + 1 || cursor - start > 240 {
                    return None;
                }
                return Some((start, cursor + 1));
            }
            _ => cursor += 1,
        }
    }
    None
}

fn find_delimiter_before_newline(text: &str, from: usize, delimiter: &str) -> Option<usize> {
    if from > text.len() {
        return None;
    }
    let rest = &text[from..];
    let newline = rest.find(['\n', '\r']).unwrap_or(rest.len());
    rest[..newline].find(delimiter).map(|offset| from + offset)
}

fn match_latex_span(text: &str, start: usize) -> Option<(usize, usize)> {
    let bytes = text.as_bytes();
    let next = *bytes.get(start + 1)?;
    if next == b'(' {
        let rest = &text[start + 2..];
        let newline = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let close = rest[..newline].find("\\)")?;
        return Some((start, start + 2 + close + 2));
    }
    if next == b'[' {
        let rest = &text[start + 2..];
        let newline = rest.find(['\n', '\r']).unwrap_or(rest.len());
        let close = rest[..newline].find("\\]")?;
        return Some((start, start + 2 + close + 2));
    }
    if !next.is_ascii_alphabetic() {
        return None;
    }
    let mut cursor = start + 1;
    while cursor < bytes.len()
        && (bytes[cursor].is_ascii_alphanumeric() || bytes[cursor] == b'*' || bytes[cursor] == b'@')
    {
        cursor += 1;
    }
    if cursor < bytes.len() && bytes[cursor] == b'{' {
        let mut depth = 0usize;
        let mut pos = cursor;
        while pos < bytes.len() {
            match bytes[pos] {
                b'{' => depth += 1,
                b'}' => {
                    depth = depth.saturating_sub(1);
                    if depth == 0 {
                        return Some((start, pos + 1));
                    }
                }
                b'\n' | b'\r' => return None,
                _ => {}
            }
            pos += 1;
        }
        return None;
    }
    Some((start, cursor))
}

fn match_bracket_citation(text: &str, start: usize) -> Option<(usize, usize)> {
    let chars = text[start + 1..].char_indices();
    let mut digit_count = 0usize;
    let mut end_offset = None;
    for (offset, ch) in chars {
        if offset > 48 {
            return None;
        }
        if ch == ']' {
            end_offset = Some(offset);
            break;
        }
        if ch.is_ascii_digit() {
            digit_count += 1;
        } else if !matches!(ch, ' ' | ',' | '-' | '–' | '—' | ';') {
            return None;
        }
    }
    let end_offset = end_offset?;
    if digit_count == 0 {
        return None;
    }
    let end = start + 1 + end_offset + 1;
    Some((start, end))
}

fn match_parenthetical_citation(text: &str, start: usize) -> Option<(usize, usize)> {
    let rest = &text[start + 1..];
    let newline = rest.find(['\n', '\r']).unwrap_or(rest.len());
    let close = rest[..newline].find(')')?;
    if close > 120 {
        return None;
    }
    let inner = &rest[..close];
    if !inner.chars().next().is_some_and(|ch| ch.is_uppercase()) {
        return None;
    }
    if !contains_four_digit_year(inner) {
        return None;
    }
    let has_author_hint = inner.contains(',')
        || inner.contains(" et al")
        || inner.contains(" and ")
        || inner.contains(';');
    if !has_author_hint {
        return None;
    }
    let end = start + 1 + close + 1;
    Some((start, end))
}

fn contains_four_digit_year(inner: &str) -> bool {
    let bytes = inner.as_bytes();
    if bytes.len() < 4 {
        return false;
    }
    for index in 0..=bytes.len() - 4 {
        let window = &bytes[index..index + 4];
        if !window.iter().all(u8::is_ascii_digit) {
            continue;
        }
        if index > 0 && bytes[index - 1].is_ascii_digit() {
            continue;
        }
        if bytes
            .get(index + 4)
            .is_some_and(u8::is_ascii_digit)
        {
            continue;
        }
        let year = std::str::from_utf8(window).ok().and_then(|s| s.parse::<u32>().ok());
        if matches!(year, Some(1900..=2099)) {
            return true;
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_matches_translatable_and_hard_skip_kinds() {
        for kind in TRANSLATABLE_KINDS {
            let policy = policy_for_kind(kind).unwrap();
            assert!(policy.translatable, "{kind}");
            assert!(policy.skip_reason.is_none(), "{kind}");
        }
        for kind in HARD_SKIP_KINDS {
            let policy = policy_for_kind(kind).unwrap();
            assert!(!policy.translatable, "{kind}");
            assert!(policy.skip_reason.is_some(), "{kind}");
        }
        assert!(policy_for_kind("unknown").is_none());
    }

    #[test]
    fn detects_languages_and_target_language_blocks() {
        assert_eq!(detect_language("Attention Is All You Need"), "en");
        assert_eq!(detect_language("Transformer 模型使用注意力机制。"), "zh");
        assert_eq!(detect_language("これは日本語の文です"), "ja");
        assert_eq!(detect_language("한국어 문장입니다"), "ko");
        assert!(is_target_language_block("这是中文段落。", "zh-CN"));
        assert!(!is_target_language_block("This is English.", "zh-CN"));
        assert!(is_target_language_block("This is English.", "en-US"));
    }

    #[test]
    fn protects_and_restores_inline_math_and_citations() {
        let source =
            "We use $x_i^2$ with [12, 3] and (Vaswani et al., 2017) plus \\cite{smith2020}.";
        let protected = protect_inline_markers(source);
        assert_eq!(protected.placeholders.len(), 4);
        assert!(protected.protected.contains("⟦PH1⟧"));
        assert!(!protected.protected.contains("$x_i^2$"));
        assert!(!protected.protected.contains("[12, 3]"));
        assert!(!protected.protected.contains("(Vaswani et al., 2017)"));
        assert!(!protected.protected.contains("\\cite{smith2020}"));

        let translated = protected
            .protected
            .replace("We use", "我们使用")
            .replace("with", "以及")
            .replace("and", "和")
            .replace("plus", "加上");
        let restored = restore_placeholders(&translated, &protected).unwrap();
        assert!(restored.contains("$x_i^2$"));
        assert!(restored.contains("[12, 3]"));
        assert!(restored.contains("(Vaswani et al., 2017)"));
        assert!(restored.contains("\\cite{smith2020}"));
        assert!(!restored.contains("⟦PH"));
    }

    #[test]
    fn rejects_missing_extra_or_unknown_placeholders() {
        let protected = protect_inline_markers("Value $x$ and [3].");
        let missing = protected.protected.replace("⟦PH2⟧", "");
        assert!(matches!(
            restore_placeholders(&missing, &protected),
            Err(PlaceholderError::CountMismatch { index: 2, .. })
        ));
        let duplicate = format!("{} {}", protected.protected, placeholder_token(1));
        assert!(matches!(
            restore_placeholders(&duplicate, &protected),
            Err(PlaceholderError::CountMismatch { index: 1, actual: 2, .. })
        ));
        let unknown = format!("{} {}", protected.protected, placeholder_token(9));
        assert!(matches!(
            restore_placeholders(&unknown, &protected),
            Err(PlaceholderError::UnknownToken)
        ));
        let broken = protected.protected.replace("⟦", "〈");
        assert!(matches!(
            restore_placeholders(&broken, &protected),
            Err(PlaceholderError::CountMismatch { .. })
        ));
        assert!(matches!(
            restore_placeholders("bad ⟦PHx⟧", &protected),
            Err(PlaceholderError::UnknownToken)
        ));
    }
}
