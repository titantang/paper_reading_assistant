//! Redacted structured logging and `tauri-plugin-log` configuration.
//!
//! Logs are written under the OS log directory for the app identifier
//! (`~/Library/Logs/com.paperreading.assistant/` on macOS). Rotation keeps five
//! files of up to 5 MB each. Structured helpers drop content-bearing fields and
//! redact credentials before anything reaches a log target.

use log::LevelFilter;

pub const LOG_FILE_NAME: &str = "paper-reading-assistant";
pub const LOG_MAX_FILE_SIZE_BYTES: u128 = 5 * 1024 * 1024;
/// Active log + archived logs kept on disk.
pub const LOG_TOTAL_FILES_KEPT: usize = 5;
/// `tauri-plugin-log` counts archived files separately from the active file.
pub const LOG_ROTATION_KEEP_ARCHIVED: usize = LOG_TOTAL_FILES_KEPT - 1;

const REDACTED: &str = "[REDACTED]";

/// Build the logging plugin with 5 MB × 5 rotation and an info default.
pub fn log_plugin<R: tauri::Runtime>() -> tauri::plugin::TauriPlugin<R> {
    let level = parse_level_filter(std::env::var("PRPA_LOG_LEVEL").ok().as_deref());
    let log_dir_target = tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
        file_name: Some(LOG_FILE_NAME.to_string()),
    });

    // Replace the plugin defaults so the log directory target is configured
    // exactly once. Development builds also mirror logs to stdout.
    #[cfg(debug_assertions)]
    let targets = vec![
        log_dir_target,
        tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
    ];
    #[cfg(not(debug_assertions))]
    let targets = vec![log_dir_target];

    tauri_plugin_log::Builder::new()
        .level(level)
        .max_file_size(LOG_MAX_FILE_SIZE_BYTES)
        .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepSome(
            LOG_ROTATION_KEEP_ARCHIVED,
        ))
        .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseUtc)
        .targets(targets)
        .build()
}

/// Clamp verbose log levels: release builds never emit debug/trace even when
/// `PRPA_LOG_LEVEL` requests them; debug builds may opt in.
pub fn clamp_level_filter(filter: LevelFilter, allow_verbose: bool) -> LevelFilter {
    if allow_verbose {
        return filter;
    }
    match filter {
        LevelFilter::Trace | LevelFilter::Debug => LevelFilter::Info,
        other => other,
    }
}

/// Parse `PRPA_LOG_LEVEL`, defaulting to `info`. Debug/trace are only honored
/// in debug builds; release builds clamp them to `info`.
pub fn parse_level_filter(raw: Option<&str>) -> LevelFilter {
    let parsed = match raw.unwrap_or("").trim().to_ascii_lowercase().as_str() {
        "trace" => LevelFilter::Trace,
        "debug" => LevelFilter::Debug,
        "warn" | "warning" => LevelFilter::Warn,
        "error" => LevelFilter::Error,
        "off" => LevelFilter::Off,
        "info" | "" => LevelFilter::Info,
        _ => LevelFilter::Info,
    };
    clamp_level_filter(parsed, cfg!(debug_assertions))
}

/// Emit a structured, redacted log line at the requested level.
pub fn log_event(level: log::Level, event: &str, fields: &[(&str, &str)]) {
    let line = format_log_event(event, fields);
    log::log!(target: "prpa", level, "{line}");
}

/// Format a structured event, dropping content fields and redacting values.
pub fn format_log_event(event: &str, fields: &[(&str, &str)]) -> String {
    let mut parts = Vec::with_capacity(fields.len() + 1);
    parts.push(format!("event={}", sanitize_key(event)));
    for (key, value) in fields {
        let safe_key = sanitize_key(key);
        let safe_value = if is_sensitive_field(key) {
            REDACTED.to_string()
        } else {
            redact_sensitive(value)
        };
        parts.push(format!("{safe_key}={safe_value}"));
    }
    parts.join(" ")
}

fn sanitize_key(key: &str) -> String {
    key.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.') {
                c
            } else {
                '_'
            }
        })
        .collect()
}

fn is_sensitive_field(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    const NEEDLES: &[&str] = &[
        "api_key",
        "apikey",
        "secret",
        "password",
        "authorization",
        "cookie",
        "header",
        "prompt",
        "paper_text",
        "note_content",
        "content",
        "text",
        "note",
        "body",
        "answer",
        "question",
        "quote",
        "token",
        "markdown",
    ];
    NEEDLES.iter().any(|needle| key.contains(needle))
}

/// Redact credentials, auth headers, API-key-like tokens, and sensitive query
/// parameters from arbitrary text before it can be logged.
pub fn redact_sensitive(input: &str) -> String {
    let redacted = redact_urls(input);
    let redacted = redact_header_lines(&redacted);
    let redacted = redact_auth_schemes(&redacted);
    redact_key_tokens(&redacted)
}

fn redact_header_lines(input: &str) -> String {
    const HEADER_NAMES: &[&str] = &[
        "proxy-authorization",
        "authorization",
        "x-goog-api-key",
        "x-api-key",
        "api-key",
        "set-cookie",
        "cookie",
    ];
    let mut output = String::with_capacity(input.len());
    for line in input.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(body) => (body, "\n"),
            None => (line, ""),
        };
        let lower = body.to_ascii_lowercase();
        let mut replacement = None;
        for header in HEADER_NAMES {
            if let Some(pos) = lower.find(header) {
                if let Some(colon_rel) = lower[pos..].find(':') {
                    let colon = pos + colon_rel;
                    let before_ok = body[..pos]
                        .chars()
                        .next_back()
                        .map(|c| !c.is_ascii_alphanumeric())
                        .unwrap_or(true);
                    if before_ok {
                        replacement = Some((colon, header.len()));
                        break;
                    }
                }
            }
        }
        if let Some((colon, _)) = replacement {
            output.push_str(&body[..=colon]);
            output.push(' ');
            output.push_str(REDACTED);
            output.push_str(newline);
        } else {
            output.push_str(line);
        }
    }
    output
}

fn redact_auth_schemes(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        let lower_rest: String = rest
            .chars()
            .take(8)
            .collect::<String>()
            .to_ascii_lowercase();
        let matched_scheme = if lower_rest.starts_with("bearer ") {
            Some(("Bearer", 7))
        } else if lower_rest.starts_with("basic ") {
            Some(("Basic", 6))
        } else {
            None
        };
        if let Some((scheme, prefix_len)) = matched_scheme {
            let boundary_ok =
                i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            if boundary_ok {
                let token_start = i + prefix_len;
                let mut token_end = token_start;
                while token_end < input.len() {
                    let b = bytes[token_end];
                    if b.is_ascii_whitespace()
                        || matches!(b, b'"' | b'\'' | b',' | b';' | b')' | b']')
                    {
                        break;
                    }
                    token_end += 1;
                }
                if token_end > token_start {
                    output.push_str(scheme);
                    output.push(' ');
                    output.push_str(REDACTED);
                    i = token_end;
                    continue;
                }
            }
        }
        let ch = input[i..].chars().next().expect("valid char boundary");
        output.push(ch);
        i += ch.len_utf8();
    }
    output
}

fn redact_key_tokens(input: &str) -> String {
    const PREFIXES: &[&str] = &[
        "sk-ant-",
        "sk-proj-",
        "github_pat_",
        "sk-",
        "AIza",
        "ghp_",
        "gho_",
        "xoxb-",
        "xoxp-",
        "gsk_",
        "hf_",
        "AKIA",
    ];
    let bytes = input.as_bytes();
    let mut output = String::with_capacity(input.len());
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        let mut matched = None;
        for prefix in PREFIXES {
            if rest.starts_with(prefix) {
                let boundary_ok =
                    i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
                if boundary_ok {
                    matched = Some(prefix);
                    break;
                }
            }
        }
        if let Some(prefix) = matched {
            let mut end = i + prefix.len();
            while end < bytes.len() {
                let b = bytes[end];
                if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.') {
                    end += 1;
                } else {
                    break;
                }
            }
            if end >= i + prefix.len() + 8 {
                output.push_str(REDACTED);
                i = end;
                continue;
            }
        }
        let ch = input[i..].chars().next().expect("valid char boundary");
        output.push(ch);
        i += ch.len_utf8();
    }
    output
}

fn redact_urls(input: &str) -> String {
    let mut output = String::with_capacity(input.len());
    let mut i = 0;
    let bytes = input.as_bytes();
    while i < input.len() {
        let rest = &input[i..];
        let lower_prefix: String = rest
            .chars()
            .take(8)
            .collect::<String>()
            .to_ascii_lowercase();
        let is_http = lower_prefix.starts_with("http://");
        let is_https = lower_prefix.starts_with("https://");
        if is_http || is_https {
            let scheme_len = if is_https { 8 } else { 7 };
            let mut end = i + scheme_len;
            while end < input.len() {
                let b = bytes[end];
                if b.is_ascii_whitespace() || matches!(b, b'"' | b'\'' | b'<' | b'>' | b'`') {
                    break;
                }
                end += 1;
            }
            let url = &input[i..end];
            output.push_str(&redact_single_url(url));
            i = end;
            continue;
        }
        let ch = input[i..].chars().next().expect("valid char boundary");
        output.push(ch);
        i += ch.len_utf8();
    }
    output
}

fn redact_single_url(url: &str) -> String {
    let scheme_end = match url.find("://") {
        Some(pos) => pos + 3,
        None => return url.to_string(),
    };
    let remainder = &url[scheme_end..];
    let authority_end = remainder.find(['/', '?', '#']).unwrap_or(remainder.len());
    let authority = &remainder[..authority_end];
    let after_authority = &remainder[authority_end..];

    let mut output = String::new();
    output.push_str(&url[..scheme_end]);
    if let Some(at) = authority.rfind('@') {
        output.push_str(REDACTED);
        output.push('@');
        output.push_str(&authority[at + 1..]);
    } else {
        output.push_str(authority);
    }

    let (path, query_fragment) = match after_authority.find('?') {
        Some(q) => (&after_authority[..q], Some(&after_authority[q + 1..])),
        None => (after_authority, None),
    };
    output.push_str(path);
    if let Some(query_fragment) = query_fragment {
        let (query, fragment) = match query_fragment.find('#') {
            Some(h) => (&query_fragment[..h], Some(&query_fragment[h..])),
            None => (query_fragment, None),
        };
        output.push('?');
        let redacted_query = query
            .split('&')
            .map(|pair| match pair.split_once('=') {
                Some((name, _value)) if is_sensitive_query_param(name) => {
                    format!("{name}={REDACTED}")
                }
                _ => pair.to_string(),
            })
            .collect::<Vec<_>>()
            .join("&");
        output.push_str(&redacted_query);
        if let Some(fragment) = fragment {
            output.push_str(fragment);
        }
    }
    output
}

fn is_sensitive_query_param(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        "api_key"
            | "api-key"
            | "apikey"
            | "key"
            | "token"
            | "access_token"
            | "auth"
            | "authorization"
            | "signature"
            | "sig"
            | "secret"
            | "password"
    )
}
