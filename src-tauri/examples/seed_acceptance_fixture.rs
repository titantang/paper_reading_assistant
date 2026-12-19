//! Deterministic 100 Paper / 1000 Highlight fixture-library CLI.
//!
//! Usage:
//!   cargo run --release --example seed_acceptance_fixture -- <data-dir>
//!
//! Writes `library.db`, `library/pdfs/*.pdf`, `cache/`, and `logs/` under
//! `<data-dir>`. Never touches the real application data directory, Keychain,
//! or Obsidian vault unless you explicitly pass that directory.

#[path = "../tests/support/acceptance_fixture.rs"]
mod acceptance_fixture;

fn main() {
    let Some(data_dir) = std::env::args().nth(1) else {
        eprintln!("usage: seed_acceptance_fixture <data-dir>");
        std::process::exit(2);
    };
    let data_dir = std::path::PathBuf::from(data_dir);
    match acceptance_fixture::seed_fixture_in_data_dir(&data_dir) {
        Ok((paths, summary)) => {
            println!(
                "Seeded deterministic acceptance fixture: {} Papers, {} Highlights ({} notes), {} PDFs",
                summary.papers, summary.highlights, summary.highlight_notes, summary.pdf_files
            );
            println!("data_dir={}", paths.data_dir.display());
            println!("database={}", paths.db_path().display());
            println!(
                "paper_ids={}..={}",
                summary.first_paper_id, summary.last_paper_id
            );
        }
        Err(error) => {
            eprintln!("failed to seed fixture: {error}");
            std::process::exit(1);
        }
    }
}
