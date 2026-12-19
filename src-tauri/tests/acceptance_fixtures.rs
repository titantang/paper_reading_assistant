//! Deterministic acceptance fixture verification (ticket 18 / §9.2).
//!
//! Fixture generation uses isolated temporary directories only; the user's
//! real app data, Keychain, and Obsidian vault are never touched.

#[path = "support/acceptance_fixture.rs"]
mod acceptance_fixture;

use acceptance_fixture::{
    seed_fixture_in_data_dir, seed_fixture_library, FIXTURE_HIGHLIGHTS_PER_PAPER,
    FIXTURE_HIGHLIGHT_COUNT, FIXTURE_PAPER_COUNT,
};
use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::library;
use paper_reading_assistant_lib::platform::paths::AppPaths;
use sha2::{Digest, Sha256};
use tempfile::TempDir;

fn snapshot_rows(paths: &AppPaths) -> String {
    let db = Database::open_at(&paths.db_path(), &paths.backups_dir()).unwrap();
    db.with_conn(|conn| {
        let mut out = String::new();
        let mut stmt = conn.prepare(
            "SELECT id, title, authors_json, year, venue, doi, arxiv, tags_json, created_at, updated_at
             FROM papers ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(format!(
                "{}|{}|{}|{:?}|{:?}|{:?}|{:?}|{}|{}|{}\n",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<i64>>(3)?,
                row.get::<_, Option<String>>(4)?,
                row.get::<_, Option<String>>(5)?,
                row.get::<_, Option<String>>(6)?,
                row.get::<_, String>(7)?,
                row.get::<_, String>(8)?,
                row.get::<_, String>(9)?,
            ))
        })?;
        for row in rows {
            out.push_str(&row?);
        }
        let mut stmt = conn.prepare(
            "SELECT id, paper_id, page_index, text_start, text_end, quote_exact, rects_json, color_key
             FROM highlights ORDER BY id ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok(format!(
                "{}|{}|{}|{}|{}|{}|{}|{}\n",
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, i64>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, i64>(4)?,
                row.get::<_, String>(5)?,
                row.get::<_, String>(6)?,
                row.get::<_, String>(7)?,
            ))
        })?;
        for row in rows {
            out.push_str(&row?);
        }
        Ok(out)
    })
    .unwrap()
}

#[test]
fn fixture_library_is_deterministic_100_papers_and_1000_highlights() {
    let first_dir = TempDir::new().unwrap();
    let second_dir = TempDir::new().unwrap();
    let (first_paths, first) = seed_fixture_in_data_dir(first_dir.path()).unwrap();
    let (second_paths, second) = seed_fixture_in_data_dir(second_dir.path()).unwrap();

    assert_eq!(first.papers, FIXTURE_PAPER_COUNT);
    assert_eq!(first.highlights, FIXTURE_HIGHLIGHT_COUNT);
    assert_eq!(first.highlight_notes, FIXTURE_HIGHLIGHT_COUNT / 2);
    assert_eq!(first.pdf_files, FIXTURE_PAPER_COUNT);
    assert_eq!(first, second);
    assert_eq!(snapshot_rows(&first_paths), snapshot_rows(&second_paths));
    assert_ne!(
        std::fs::read(
            first_paths
                .pdfs_dir()
                .join(format!("{}.pdf", first.first_paper_id))
        )
        .unwrap(),
        std::fs::read(
            first_paths
                .pdfs_dir()
                .join(format!("{}.pdf", first.last_paper_id))
        )
        .unwrap()
    );

    let db = Database::open_at(&first_paths.db_path(), &first_paths.backups_dir()).unwrap();
    let (papers, highlights, notes, files): (i64, i64, i64, i64) = db
        .with_conn(|conn| {
            Ok((
                conn.query_row("SELECT COUNT(*) FROM papers", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM highlights", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM highlight_notes", [], |r| r.get(0))?,
                conn.query_row("SELECT COUNT(*) FROM paper_files", [], |r| r.get(0))?,
            ))
        })
        .unwrap();
    assert_eq!(papers, 100);
    assert_eq!(highlights, 1000);
    assert_eq!(notes, 500);
    assert_eq!(files, 100);

    let pdf_entries = std::fs::read_dir(first_paths.pdfs_dir()).unwrap().count();
    assert_eq!(pdf_entries, 100);
    let first_pdf = std::fs::read(
        first_paths
            .pdfs_dir()
            .join(format!("{}.pdf", first.first_paper_id)),
    )
    .unwrap();
    assert!(first_pdf.starts_with(b"%PDF-"));

    let listed = db.with_conn(|conn| library::list_papers(conn)).unwrap();
    assert_eq!(listed.len(), 100);
    let per_paper_counts: Vec<i64> = db
        .with_conn(|conn| {
            let mut stmt = conn
                .prepare("SELECT COUNT(*) FROM highlights GROUP BY paper_id ORDER BY paper_id")?;
            let rows = stmt.query_map([], |row| row.get(0))?;
            let mut counts = Vec::new();
            for row in rows {
                counts.push(row?);
            }
            Ok(counts)
        })
        .unwrap();
    assert_eq!(per_paper_counts.len(), 100);
    assert!(per_paper_counts
        .iter()
        .all(|count| *count as usize == FIXTURE_HIGHLIGHTS_PER_PAPER));
}

#[test]
fn fixture_library_seeds_valid_pdfs_and_highlight_notes() {
    let dir = TempDir::new().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    paths.ensure_dirs().unwrap();
    let db = Database::open_at(&paths.db_path(), &paths.backups_dir()).unwrap();
    let summary = seed_fixture_library(&db, &paths).unwrap();
    assert_eq!(summary.papers, 100);
    assert_eq!(summary.highlights, 1000);

    let note_count: i64 = db
        .with_conn(|conn| {
            let count = conn.query_row(
                "SELECT COUNT(*) FROM highlight_notes n JOIN highlights h ON h.id = n.highlight_id",
                [],
                |row| row.get(0),
            )?;
            Ok(count)
        })
        .unwrap();
    assert_eq!(note_count, 500);

    let invalid_quotes: i64 = db
        .with_conn(|conn| {
            let count = conn.query_row(
                "SELECT COUNT(*) FROM highlights WHERE quote_exact = '' OR rects_json NOT LIKE '[[%'",
                [],
                |row| row.get(0),
            )?;
            Ok(count)
        })
        .unwrap();
    assert_eq!(invalid_quotes, 0);

    // Every Paper has a matching PDF file path and hash.
    let mismatches: i64 = db
        .with_conn(|conn| {
            let mut stmt =
                conn.prepare("SELECT relative_path, sha256 FROM paper_files ORDER BY paper_id")?;
            let rows = stmt.query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?;
            let mut mismatches = 0;
            for row in rows {
                let (relative, sha) = row?;
                let path = paths.data_dir.join(&relative);
                if !path.is_file() {
                    mismatches += 1;
                } else {
                    let bytes = std::fs::read(&path).unwrap();
                    let digest = Sha256::digest(&bytes);
                    let actual: String = digest.iter().map(|byte| format!("{byte:02x}")).collect();
                    if actual != sha {
                        mismatches += 1;
                    }
                }
            }
            Ok(mismatches)
        })
        .unwrap();
    assert_eq!(mismatches, 0);
}
