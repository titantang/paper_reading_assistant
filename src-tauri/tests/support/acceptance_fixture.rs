//! Deterministic 100 Paper / 1000 Highlight acceptance fixture generator.
//!
//! Shared by `tests/acceptance_fixtures.rs`, `tests/acceptance_performance.rs`,
//! and the `examples/seed_acceptance_fixture.rs` CLI. It never reads or writes
//! the user's real app data, Keychain, or Obsidian vault; callers provide
//! isolated temp directories or an explicit output path.
#![allow(dead_code)]

use lopdf::{dictionary, Document, Object};
use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::error::AppError;
use paper_reading_assistant_lib::platform::paths::AppPaths;
use rusqlite::params;
use sha2::{Digest, Sha256};
use std::path::Path;

pub const FIXTURE_PAPER_COUNT: usize = 100;
pub const FIXTURE_HIGHLIGHTS_PER_PAPER: usize = 10;
pub const FIXTURE_HIGHLIGHT_COUNT: usize = FIXTURE_PAPER_COUNT * FIXTURE_HIGHLIGHTS_PER_PAPER;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FixtureSummary {
    pub papers: usize,
    pub highlights: usize,
    pub highlight_notes: usize,
    pub pdf_files: usize,
    pub first_paper_id: String,
    pub last_paper_id: String,
}

fn fixture_paper_id(index: usize) -> String {
    format!("0193b1a0-0000-7000-8000-{:012x}", index + 1)
}

fn fixture_highlight_id(counter: usize) -> String {
    format!("0193b1a0-2000-7000-8000-{:012x}", counter + 1)
}

fn fixture_note_id(counter: usize) -> String {
    format!("0193b1a0-3000-7000-8000-{:012x}", counter + 1)
}

fn timestamp_for_minute(minute: i64) -> String {
    let base = time::macros::datetime!(2026-12-01 00:00:00 UTC);
    let value = base + time::Duration::minutes(minute);
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.000Z",
        value.year(),
        u8::from(value.month()),
        value.day(),
        value.hour(),
        value.minute(),
        value.second()
    )
}

fn topic_for(index: usize) -> &'static str {
    const TOPICS: [&str; 10] = [
        "Sparse Mixture Routing",
        "Attention Scaling Laws",
        "Retrieval Augmented Reading",
        "Diffusion Language Models",
        "Graph Neural Pretraining",
        "Contrastive Representation Learning",
        "Efficient Transformer Kernels",
        "Multimodal Alignment",
        "Causal Inference Benchmarks",
        "Reinforcement Learning from Feedback",
    ];
    TOPICS[index % TOPICS.len()]
}

fn author_for(index: usize) -> &'static str {
    const AUTHORS: [&str; 8] = [
        "Ada Lovelace",
        "Grace Hopper",
        "Alan Turing",
        "Barbara Liskov",
        "Donald Knuth",
        "Edsger Dijkstra",
        "Margaret Hamilton",
        "Katherine Johnson",
    ];
    AUTHORS[index % AUTHORS.len()]
}

fn pdf_bytes_for(index: usize) -> Vec<u8> {
    let title = format!(
        "Deterministic Acceptance Paper {:03}: {}",
        index + 1,
        topic_for(index)
    );
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let page_id = doc.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => pages_id,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
    });
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => vec![page_id.into()],
            "Count" => 1,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let info_id = doc.add_object(dictionary! {
        "Title" => Object::string_literal(title),
        "Author" => Object::string_literal(author_for(index)),
    });
    doc.trailer.set("Info", info_id);
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).expect("serialize fixture PDF");
    bytes
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        write!(&mut out, "{byte:02x}").expect("format digest");
    }
    out
}

/// Seed exactly 100 Papers (with valid PDFs on disk) and 1000 Highlights into
/// the given database/app paths. Output is deterministic for a fresh database.
pub fn seed_fixture_library(db: &Database, paths: &AppPaths) -> Result<FixtureSummary, AppError> {
    paths.ensure_dirs()?;

    let mut pdf_hashes = Vec::with_capacity(FIXTURE_PAPER_COUNT);
    let mut pdf_sizes = Vec::with_capacity(FIXTURE_PAPER_COUNT);
    for index in 0..FIXTURE_PAPER_COUNT {
        let bytes = pdf_bytes_for(index);
        let paper_id = fixture_paper_id(index);
        let target = paths.pdfs_dir().join(format!("{paper_id}.pdf"));
        std::fs::write(&target, &bytes)
            .map_err(|err| AppError::from_io("failed to write fixture PDF", &err))?;
        pdf_hashes.push(sha256_hex(&bytes));
        pdf_sizes.push(bytes.len() as i64);
    }

    let mut highlight_notes = 0usize;
    let mut highlight_counter = 0usize;
    let mut note_counter = 0usize;
    db.with_conn(|conn| {
        let tx = conn.transaction()?;
        for index in 0..FIXTURE_PAPER_COUNT {
            let paper_id = fixture_paper_id(index);
            let title = format!(
                "Deterministic Paper {:03}: {}",
                index + 1,
                topic_for(index)
            );
            let authors_json = serde_json::to_string(&[
                author_for(index),
                "Paper Reading Fixture",
            ])
            .unwrap_or_else(|_| "[]".to_string());
            let year = 2010 + (index % 16) as i64;
            let imported_at = timestamp_for_minute(index as i64 * 60);
            let updated_at = imported_at.clone();
            let tags_json = r#"["paper-reading","acceptance-fixture"]"#;
            tx.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'Acceptance Fixture Conference', ?5, ?6, NULL, ?7, ?8, ?9)",
                params![
                    paper_id,
                    title,
                    authors_json,
                    year,
                    format!("10.5555/fixture.{}", index + 1),
                    format!("2612.{:05}", index + 1),
                    tags_json,
                    imported_at,
                    updated_at,
                ],
            )?;
            tx.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8)",
                params![
                    format!("0193b1a0-0001-7000-8000-{:012x}", index + 1),
                    paper_id,
                    pdf_hashes[index],
                    format!("library/pdfs/{paper_id}.pdf"),
                    format!("deterministic-paper-{:03}.pdf", index + 1),
                    pdf_sizes[index],
                    imported_at,
                    updated_at,
                ],
            )?;
            if index % 5 == 0 {
                let opened_at = timestamp_for_minute(5000 + index as i64 * 60);
                tx.execute(
                    "INSERT INTO reading_progress
                       (paper_id, page_index, page_offset, view_mode, zoom, last_opened_at, updated_at)
                     VALUES (?1, ?2, 0.25, 'bilingual', 1.0, ?3, ?3)",
                    params![paper_id, (index % 3) as i64, opened_at],
                )?;
            }
            for highlight_index in 0..FIXTURE_HIGHLIGHTS_PER_PAPER {
                let highlight_id = fixture_highlight_id(highlight_counter);
                highlight_counter += 1;
                let created_at = timestamp_for_minute(
                    index as i64 * 60 + highlight_index as i64,
                );
                let color = ["yellow", "green", "blue", "pink", "purple"]
                    [highlight_counter % 5];
                let quote = format!(
                    "Fixture quote {} on page {} of {}",
                    highlight_index + 1,
                    (highlight_index % 5) + 1,
                    title
                );
                tx.execute(
                    "INSERT INTO highlights
                       (id, paper_id, page_index, text_start, text_end, quote_exact,
                        quote_prefix, quote_suffix, rects_json, color_key,
                        translation_snapshot, anchor_status, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7, ?8, NULL, 'valid', ?9, ?9)",
                    params![
                        highlight_id,
                        paper_id,
                        (highlight_index % 5) as i64,
                        (highlight_index * 100) as i64,
                        (highlight_index * 100 + quote.len()) as i64,
                        quote,
                        format!(
                            "[[0.1,{:.4},0.9,{:.4}]]",
                            0.1 + 0.1 * (highlight_index % 5) as f64,
                            0.2 + 0.1 * (highlight_index % 5) as f64
                        ),
                        color,
                        created_at,
                    ],
                )?;
                if highlight_counter.is_multiple_of(2) {
                    let note_id = fixture_note_id(note_counter);
                    note_counter += 1;
                    highlight_notes += 1;
                    tx.execute(
                        "INSERT INTO highlight_notes
                           (highlight_id, body_markdown, created_at, updated_at)
                         VALUES (?1, ?2, ?3, ?3)",
                        params![
                            highlight_id,
                            format!("Fixture Highlight Note {}", note_counter),
                            created_at,
                        ],
                    )?;
                    let _ = note_id;
                }
            }
        }
        tx.commit()?;
        Ok(())
    })?;

    Ok(FixtureSummary {
        papers: FIXTURE_PAPER_COUNT,
        highlights: highlight_counter,
        highlight_notes,
        pdf_files: FIXTURE_PAPER_COUNT,
        first_paper_id: fixture_paper_id(0),
        last_paper_id: fixture_paper_id(FIXTURE_PAPER_COUNT - 1),
    })
}

/// Convenience helper for tests that only have a data directory.
pub fn seed_fixture_in_data_dir(data_dir: &Path) -> Result<(AppPaths, FixtureSummary), AppError> {
    let paths = AppPaths::from_roots(
        data_dir.to_path_buf(),
        data_dir.join("cache"),
        data_dir.join("logs"),
    );
    paths.ensure_dirs()?;
    let db = Database::open_at(&paths.db_path(), &paths.backups_dir())?;
    let summary = seed_fixture_library(&db, &paths)?;
    Ok((paths, summary))
}
