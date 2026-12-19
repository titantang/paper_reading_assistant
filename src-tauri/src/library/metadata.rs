//! Prefill metadata extraction from embedded PDF Info/XMP plus a sanitized
//! filename fallback. No first-page heuristics and no AI extraction.

use super::PaperMetadata;
use lopdf::{decode_text_string, Document, Object};
use roxmltree::{Document as XmlDocument, Node};
use std::path::Path;

const MAX_XMP_BYTES: usize = 8 * 1024 * 1024;

#[derive(Debug, Default)]
struct ExtractedFields {
    title: Option<String>,
    authors: Vec<String>,
    year: Option<i64>,
    venue: Option<String>,
    doi: Option<String>,
    arxiv: Option<String>,
}

/// Extract editable metadata from embedded PDF Info/XMP dictionaries and fall
/// back to the sanitized filename for missing title/year values.
pub(crate) fn extract_document_metadata(doc: &Document, source_path: &Path) -> PaperMetadata {
    let xmp = extract_xmp_bytes(doc)
        .as_deref()
        .and_then(parse_xmp)
        .unwrap_or_default();
    let info = extract_info(doc);
    let (filename_title, filename_year) = filename_metadata(source_path);

    let title = xmp
        .title
        .or(info.title)
        .and_then(|value| clean_optional(&value))
        .unwrap_or(filename_title);

    let authors = if !xmp.authors.is_empty() {
        xmp.authors
    } else {
        info.authors
    };

    let year = xmp.year.or(info.year).or(filename_year);
    let venue = xmp
        .venue
        .or(info.venue)
        .and_then(|value| clean_optional(&value));
    let doi = xmp
        .doi
        .or(info.doi)
        .and_then(|value| clean_optional(&value));
    let arxiv = xmp
        .arxiv
        .or(info.arxiv)
        .and_then(|value| clean_optional(&value));

    PaperMetadata {
        title,
        authors,
        year,
        venue,
        doi,
        arxiv,
    }
}

fn extract_xmp_bytes(doc: &Document) -> Option<Vec<u8>> {
    let catalog = doc.catalog().ok()?;
    let metadata_obj = catalog.get(b"Metadata").ok()?;
    let resolved = resolve_object(doc, metadata_obj)?;
    match resolved {
        Object::Stream(stream) => stream.decompressed_content_with_limit(MAX_XMP_BYTES).ok(),
        _ => None,
    }
}

fn resolve_object<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    match obj {
        Object::Reference(id) => doc.get_object(*id).ok(),
        other => Some(other),
    }
}

fn extract_info(doc: &Document) -> ExtractedFields {
    let mut out = ExtractedFields::default();
    let Some(info_obj) = doc
        .trailer
        .get(b"Info")
        .ok()
        .and_then(|obj| resolve_object(doc, obj))
    else {
        return out;
    };
    let dict = match info_obj {
        Object::Dictionary(dict) => dict,
        Object::Stream(stream) => &stream.dict,
        _ => return out,
    };

    let get_string = |key: &[u8]| {
        dict.get(key)
            .ok()
            .and_then(decode_pdf_string)
            .and_then(|value| clean_optional(&value))
    };

    out.title = get_string(b"Title");
    if let Some(author) = get_string(b"Author") {
        out.authors = parse_author_list(&author);
    }
    if let Some(date) = get_string(b"CreationDate") {
        out.year = extract_year(&date);
    }

    for (key, value) in dict.iter() {
        let key_lower = String::from_utf8_lossy(key).to_ascii_lowercase();
        let Some(raw) = decode_pdf_string(value) else {
            continue;
        };
        match key_lower.as_str() {
            "doi" => {
                if out.doi.is_none() {
                    out.doi = extract_doi(&raw);
                }
            }
            "arxiv" | "arxiv id" | "arxiv_id" => {
                if out.arxiv.is_none() {
                    out.arxiv = normalize_arxiv_value(&raw);
                }
            }
            "journal" | "venue" | "publication" | "publicationname" if out.venue.is_none() => {
                out.venue = clean_optional(&raw);
            }
            _ => {}
        }
    }

    out
}

fn decode_pdf_string(obj: &Object) -> Option<String> {
    match obj {
        Object::String(_, _) => decode_text_string(obj).ok(),
        Object::Name(bytes) => String::from_utf8(bytes.clone()).ok(),
        _ => None,
    }
}

fn parse_xmp(bytes: &[u8]) -> Option<ExtractedFields> {
    let text = std::str::from_utf8(bytes).ok()?;
    let text = text.trim_start_matches('\u{feff}');
    let doc = XmlDocument::parse(text).ok()?;

    let mut out = ExtractedFields::default();
    let mut primary_year: Option<i64> = None;
    let mut secondary_year: Option<i64> = None;

    for node in doc.descendants().filter(|node| node.is_element()) {
        let local = node.tag_name().name().to_ascii_lowercase();
        let values = element_values(node);
        if !values.is_empty() {
            apply_xmp_value(
                &mut out,
                &local,
                &values,
                &mut primary_year,
                &mut secondary_year,
            );
        }
        for attr in node.attributes() {
            let attr_local = attr.name().to_ascii_lowercase();
            let value = collapse_whitespace(attr.value());
            if !value.is_empty() {
                apply_xmp_value(
                    &mut out,
                    &attr_local,
                    &[value],
                    &mut primary_year,
                    &mut secondary_year,
                );
            }
        }
    }

    out.year = primary_year.or(secondary_year);
    Some(out)
}

fn element_values(node: Node<'_, '_>) -> Vec<String> {
    let mut li_values = Vec::new();
    for descendant in node.descendants().filter(|candidate| {
        candidate.is_element()
            && *candidate != node
            && candidate.tag_name().name().eq_ignore_ascii_case("li")
    }) {
        if let Some(text) = node_text(descendant) {
            li_values.push(text);
        }
    }
    if !li_values.is_empty() {
        return li_values;
    }
    node_text(node).into_iter().collect()
}

fn node_text(node: Node<'_, '_>) -> Option<String> {
    let combined = node
        .descendants()
        .filter(|candidate| candidate.is_text())
        .filter_map(|candidate| candidate.text())
        .collect::<String>();
    clean_optional(&combined)
}

fn apply_xmp_value(
    out: &mut ExtractedFields,
    local: &str,
    values: &[String],
    primary_year: &mut Option<i64>,
    secondary_year: &mut Option<i64>,
) {
    match local {
        "title" => {
            if out.title.is_none() {
                out.title = values.iter().find_map(|value| clean_optional(value));
            }
        }
        "creator" | "author" => {
            for value in values {
                for author in parse_author_list(value) {
                    if !out.authors.contains(&author) {
                        out.authors.push(author);
                    }
                }
            }
        }
        "publicationdate" | "coverdate" | "date" | "publicationyear" | "year" => {
            if primary_year.is_none() {
                *primary_year = values.iter().find_map(|value| extract_year(value));
            }
        }
        "createdate" | "moddate" | "metadatadate" => {
            if secondary_year.is_none() {
                *secondary_year = values.iter().find_map(|value| extract_year(value));
            }
        }
        "publicationname" | "journal" | "venue" | "containertitle" | "container-title" => {
            if out.venue.is_none() {
                out.venue = values.iter().find_map(|value| clean_optional(value));
            }
        }
        "doi" => {
            if out.doi.is_none() {
                out.doi = values.iter().find_map(|value| extract_doi(value));
            }
        }
        "arxiv" => {
            if out.arxiv.is_none() {
                out.arxiv = values.iter().find_map(|value| normalize_arxiv_value(value));
            }
        }
        "identifier" => {
            for value in values {
                if out.doi.is_none() {
                    out.doi = extract_doi(value);
                }
                if out.arxiv.is_none() {
                    out.arxiv = extract_arxiv(value);
                }
            }
        }
        _ => {}
    }
}

fn filename_metadata(source_path: &Path) -> (String, Option<i64>) {
    let file_name = source_path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem =
        if file_name.len() >= 4 && file_name[file_name.len() - 4..].eq_ignore_ascii_case(".pdf") {
            &file_name[..file_name.len() - 4]
        } else {
            file_name.as_str()
        };

    let cleaned = sanitize_filename(stem);
    let year = extract_year(&cleaned);
    let title_without_year = remove_filename_year_token(&cleaned, year);
    let title = if title_without_year.is_empty() {
        cleaned
    } else {
        title_without_year
    };
    let title = if title.is_empty() {
        "未命名论文".to_string()
    } else {
        title
    };
    (title, year)
}

fn sanitize_filename(raw: &str) -> String {
    let replaced: String = raw
        .chars()
        .map(|c| {
            if c == '_' || c == '\t' || c == '\n' || c == '\r' || c.is_control() {
                ' '
            } else {
                c
            }
        })
        .collect();
    collapse_whitespace(&replaced)
}

fn remove_filename_year_token(cleaned: &str, year: Option<i64>) -> String {
    let Some(year) = year else {
        return cleaned.to_string();
    };
    let year_token = year.to_string();
    let tokens: Vec<&str> = cleaned.split_whitespace().collect();
    if tokens.len() <= 1 {
        return cleaned.to_string();
    }
    let trim_token = |token: &str| {
        token
            .trim_matches(|c: char| !c.is_ascii_alphanumeric())
            .to_string()
    };

    let first_is_year = trim_token(tokens[0]) == year_token;
    let last_is_year = trim_token(tokens[tokens.len() - 1]) == year_token;
    let remaining = if first_is_year {
        tokens[1..].join(" ")
    } else if last_is_year {
        tokens[..tokens.len() - 1].join(" ")
    } else {
        return cleaned.to_string();
    };

    remaining
        .trim_matches(|c: char| {
            c.is_whitespace() || matches!(c, '-' | '_' | '.' | ':' | '(' | ')' | '[' | ']')
        })
        .to_string()
}

fn parse_author_list(raw: &str) -> Vec<String> {
    let normalized = raw.replace('\r', "\n");
    let mut chunks: Vec<String> = normalized
        .split([';', '\n'])
        .map(str::trim)
        .filter(|chunk| !chunk.is_empty())
        .map(str::to_string)
        .collect();
    if chunks.len() == 1 {
        if let Some((left, right)) = split_case_insensitive_and(&chunks[0]) {
            chunks = vec![left, right];
        }
    }
    chunks
        .into_iter()
        .filter_map(|chunk| clean_optional(&chunk))
        .collect()
}

fn split_case_insensitive_and(value: &str) -> Option<(String, String)> {
    let lower = value.to_ascii_lowercase();
    if let Some(pos) = lower.find(" and ") {
        let left = value[..pos].trim();
        let right = value[pos + 5..].trim();
        if !left.is_empty() && !right.is_empty() {
            return Some((left.to_string(), right.to_string()));
        }
    }
    None
}

fn extract_year(raw: &str) -> Option<i64> {
    let bytes = raw.as_bytes();
    if bytes.len() < 4 {
        return None;
    }
    let mut index = 0;
    while index < bytes.len() {
        if !bytes[index].is_ascii_digit() {
            index += 1;
            continue;
        }
        let start = index;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
        }
        let run_len = index - start;
        // Accept standalone 4-digit years and compact PDF/ISO-like date runs
        // such as `20170612` or `20170612120000`.
        if run_len == 4 || run_len >= 8 {
            let year = std::str::from_utf8(&bytes[start..start + 4])
                .ok()
                .and_then(|text| text.parse::<i64>().ok())?;
            if (1000..=2999).contains(&year) {
                return Some(year);
            }
        }
    }
    None
}

fn extract_doi(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let candidate = if let Some(pos) = lower.find("doi.org/") {
        &trimmed[pos + "doi.org/".len()..]
    } else if let Some(pos) = lower.find("doi:") {
        &trimmed[pos + "doi:".len()..]
    } else {
        trimmed
    };

    let start = find_doi_start(candidate)?;
    let bytes = candidate.as_bytes();
    let mut end = start;
    while end < bytes.len() {
        let byte = bytes[end];
        if byte.is_ascii_whitespace()
            || matches!(
                byte,
                b'"' | b'\'' | b'<' | b'>' | b')' | b']' | b'}' | b',' | b';'
            )
        {
            break;
        }
        end += 1;
    }
    let doi = candidate[start..end]
        .trim_end_matches(|c: char| {
            matches!(c, '.' | ',' | ';' | ':' | ')' | ']' | '}' | '"' | '\'')
        })
        .to_string();
    if doi.starts_with("10.") && doi.contains('/') && doi.len() > 4 {
        Some(doi)
    } else {
        None
    }
}

fn find_doi_start(candidate: &str) -> Option<usize> {
    let bytes = candidate.as_bytes();
    if bytes.len() < 5 {
        return None;
    }
    for index in 0..=bytes.len() - 4 {
        if &bytes[index..index + 3] != b"10." || !bytes[index + 3].is_ascii_digit() {
            continue;
        }
        if index > 0 && bytes[index - 1].is_ascii_alphanumeric() {
            continue;
        }
        let rest = &candidate[index..];
        let token_end = rest
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        if rest[..token_end].contains('/') {
            return Some(index);
        }
    }
    None
}

fn normalize_arxiv_value(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    let after_prefix = if let Some(pos) = lower.find("arxiv.org/abs/") {
        &trimmed[pos + "arxiv.org/abs/".len()..]
    } else if let Some(pos) = lower.find("arxiv.org/pdf/") {
        &trimmed[pos + "arxiv.org/pdf/".len()..]
    } else if let Some(pos) = lower.find("arxiv:") {
        &trimmed[pos + "arxiv:".len()..]
    } else if let Some(pos) = lower.find("arxiv ") {
        &trimmed[pos + "arxiv ".len()..]
    } else {
        trimmed
    };

    let cleaned = after_prefix
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '_' | '/'))
        .trim_end_matches(|c: char| {
            matches!(c, '.' | ',' | ';' | ':' | ')' | ']' | '}' | '"' | '\'')
        });
    let token = cleaned.split_whitespace().next().unwrap_or(cleaned);
    let token = token.trim_end_matches(['.', ',', ';', ')', ']', '}']);
    if token.len() >= 4
        && token.chars().any(|c| c.is_ascii_digit())
        && (token.contains('.')
            || token.contains('/')
            || token.to_ascii_lowercase().starts_with("hep-th"))
    {
        Some(token.to_string())
    } else {
        None
    }
}

fn extract_arxiv(raw: &str) -> Option<String> {
    let lower = raw.to_ascii_lowercase();
    if !lower.contains("arxiv") {
        return None;
    }
    normalize_arxiv_value(raw)
}

fn collapse_whitespace(value: &str) -> String {
    value
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn clean_optional(value: &str) -> Option<String> {
    let cleaned = collapse_whitespace(value);
    if cleaned.is_empty() {
        None
    } else {
        Some(cleaned)
    }
}
