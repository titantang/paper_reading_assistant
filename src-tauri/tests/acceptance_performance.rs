//! Release-build acceptance performance checks (ticket 18 / §9.2 / AC-PERF-01..07).
//!
//! Every measurement uses isolated temporary directories and an in-memory
//! secret store; the user's real app data, Keychain, and Obsidian vault are
//! never touched. Run with `--release` for the authoritative numbers:
//!
//!   cargo test --release --test acceptance_performance -- --nocapture
//!   cargo test --test acceptance_performance -- --nocapture   # dev mock timing
//!
//! GUI-only measurements (cold start to interactive WebView, first-page PDF.js
//! render, 60 s scroll/highlight frame timing, full release WebView first
//! screen) are recorded as pending manual verification in the acceptance run.

#[path = "support/acceptance_fixture.rs"]
mod acceptance_fixture;

use acceptance_fixture::seed_fixture_in_data_dir;
use lopdf::{dictionary, Document, Object, Stream};
use paper_reading_assistant_lib::db::Database;
use paper_reading_assistant_lib::library::{
    self, ImportOutcome, ImportPaperRequest, ImportPreparation, PaperMetadata,
};
use paper_reading_assistant_lib::obsidian::settings::ObsidianSettingsInput;
use paper_reading_assistant_lib::obsidian::sync::{NoteSyncState, ObsidianService};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::MemorySecretStore;
use paper_reading_assistant_lib::providers::registry::ProviderRegistry;
use paper_reading_assistant_lib::reader;
use paper_reading_assistant_lib::state::AppState;
use paper_reading_assistant_lib::text_cache;
use rusqlite::params;
use serde_json::json;
use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

const TS: &str = "2026-12-19T00:00:00.000Z";

fn temp_state() -> (tempfile::TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        dir.path().join("data"),
        dir.path().join("cache"),
        dir.path().join("logs"),
    );
    let secrets = Arc::new(MemorySecretStore::new());
    let state =
        AppState::initialize_with(paths, secrets, Arc::new(ProviderRegistry::new())).unwrap();
    (dir, state)
}

fn median(values: &[f64]) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mid = sorted.len() / 2;
    if !sorted.len().is_multiple_of(2) {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) / 2.0
    }
}

fn percentile(values: &[f64], fraction: f64) -> f64 {
    let mut sorted = values.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap());
    if sorted.is_empty() {
        return 0.0;
    }
    let index = ((sorted.len() - 1) as f64 * fraction).round() as usize;
    sorted[index.clamp(0, sorted.len() - 1)]
}

fn report(name: &str, samples_ms: &[f64]) {
    let med = median(samples_ms);
    let p95 = percentile(samples_ms, 0.95);
    let max = samples_ms.iter().copied().fold(0.0_f64, f64::max);
    println!("PERF {name}: median={med:.2}ms p95={p95:.2}ms max={max:.2}ms samples={samples_ms:?}");
}

/// Build a valid 20-page PDF of roughly 10 MB using an unreferenced large
/// stream object (lopdf saves all objects; PDF.js/lopdf parse it as a valid
/// PDF with 20 pages).
fn write_20_page_10mb_pdf(path: &Path, seed: u8) {
    let mut doc = Document::with_version("1.7");
    let pages_id = doc.new_object_id();
    let mut kids = Vec::new();
    for _ in 0..20 {
        let page_id = doc.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        });
        kids.push(page_id.into());
    }
    doc.objects.insert(
        pages_id,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => 20,
        }),
    );
    let catalog_id = doc.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    doc.trailer.set("Root", catalog_id);
    let info_id = doc.add_object(dictionary! {
        "Title" => Object::string_literal(format!("Acceptance 10MB Paper {seed}")),
        "Author" => Object::string_literal("Ada Lovelace"),
    });
    doc.trailer.set("Info", info_id);
    // Just under 10 MiB of payload, plus PDF overhead, to target ~10 MB total.
    let payload_len = 10 * 1024 * 1024 - 2048;
    let mut payload = vec![seed.wrapping_add(b'a'); payload_len];
    // Avoid accidental token patterns causing compression/parsing surprises;
    // the stream is uncompressed raw bytes in the PDF.
    payload[0] = b'A';
    let stream_id = doc.add_object(Stream::new(dictionary! {}, payload));
    let _ = stream_id;
    doc.save(path).unwrap();
}

fn import_metadata(title: &str) -> PaperMetadata {
    PaperMetadata {
        title: title.to_string(),
        authors: vec!["Ada Lovelace".into()],
        year: Some(2026),
        venue: Some("Acceptance Fixture Conference".into()),
        doi: None,
        arxiv: None,
    }
}

#[cfg(debug_assertions)]
fn seed_small_paper_for_ai(state: &AppState, paper_id: &str) {
    let sha = "1111111111111111111111111111111111111111111111111111111111111111";
    state
        .db
        .with_conn(|conn| {
            conn.execute(
                "INSERT INTO papers
                   (id, title, authors_json, year, venue, doi, arxiv, target_language, tags_json, created_at, updated_at)
                 VALUES (?1, 'Performance Paper', '[\"Ada Lovelace\"]', 2026, NULL, NULL, NULL, NULL, '[]', ?2, ?2)",
                params![paper_id, TS],
            )?;
            conn.execute(
                "INSERT INTO paper_files
                   (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 'paper.pdf', 1024, 1, ?5, ?5)",
                params![
                    format!("file-{paper_id}"),
                    paper_id,
                    sha,
                    format!("library/pdfs/{paper_id}.pdf"),
                    TS
                ],
            )?;
            Ok(())
        })
        .unwrap();
    let blocks: Vec<serde_json::Value> = (0..10)
        .map(|index| {
            json!({
                "id": format!("p0-b{index}-{:016x}", index),
                "pageIndex": 0,
                "blockIndex": index,
                "kind": "body",
                "confidence": 0.95,
                "text": format!("Paragraph number {index} of the performance paper."),
                "bbox": [0.1, 0.1 + 0.05 * index as f64, 0.9, 0.14 + 0.05 * index as f64],
                "column": 0,
                "lineCount": 1,
                "translatable": true,
                "skipReason": null
            })
        })
        .collect();
    let model = json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": [],
        "pages": [{
            "pageIndex": 0,
            "isScanned": false,
            "width": 612.0,
            "height": 792.0,
            "blocks": blocks
        }]
    });
    text_cache::save_text_model(&state.db, &state.paths, paper_id, &model).unwrap();
}

// ---------------------------------------------------------------------------
// Release-safe backend measurements (also run in debug with debug assertions).
// ---------------------------------------------------------------------------

#[test]
fn app_state_initialization_backend_cold_start_meets_budget() {
    let mut samples = Vec::new();
    for _ in 0..5 {
        let dir = tempfile::tempdir().unwrap();
        let paths = AppPaths::from_roots(
            dir.path().join("data"),
            dir.path().join("cache"),
            dir.path().join("logs"),
        );
        let secrets = Arc::new(MemorySecretStore::new());
        let start = Instant::now();
        let state =
            AppState::initialize_with(paths, secrets, Arc::new(ProviderRegistry::new())).unwrap();
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        assert!(state.paths.db_path().exists());
        samples.push(elapsed);
    }
    report("cold_start_backend_init", &samples);
    assert!(
        median(&samples) <= 2000.0,
        "backend initialization median {:.2} ms > 2000 ms",
        median(&samples)
    );
}

#[test]
fn import_20_page_10mb_pdf_meets_budget() {
    let (dir, state) = temp_state();
    let mut samples = Vec::new();
    for index in 0..5 {
        let source = dir.path().join(format!("large-{index}.pdf"));
        write_20_page_10mb_pdf(&source, index as u8);
        let byte_size = fs::metadata(&source).unwrap().len();
        assert!(
            (9_500_000..=11_000_000).contains(&byte_size),
            "fixture PDF size {byte_size} not near 10 MB"
        );
        let start = Instant::now();
        let draft = match library::prepare_import(&state.db, &state.paths, &source).unwrap() {
            ImportPreparation::Draft { draft } => draft,
            ImportPreparation::Duplicate { .. } => panic!("expected fresh draft"),
        };
        assert_eq!(draft.page_count, 20);
        let outcome = library::import_paper(
            &state.db,
            &state.paths,
            &ImportPaperRequest {
                source_path: draft.source_path,
                expected_sha256: Some(draft.sha256),
                metadata: import_metadata(&format!("Large Acceptance Paper {index}")),
            },
        )
        .unwrap();
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        match outcome {
            ImportOutcome::Imported { paper } => {
                assert_eq!(paper.title, format!("Large Acceptance Paper {index}"));
            }
            ImportOutcome::Duplicate { .. } => panic!("expected import"),
        }
        samples.push(elapsed);
    }
    report("import_20p_10mb", &samples);
    assert!(
        median(&samples) <= 2000.0,
        "import median {:.2} ms > 2000 ms",
        median(&samples)
    );
}

#[test]
fn open_paper_backend_and_pdf_read_meets_budget() {
    let (dir, state) = temp_state();
    let source = dir.path().join("large-open.pdf");
    write_20_page_10mb_pdf(&source, 42);
    let draft = match library::prepare_import(&state.db, &state.paths, &source).unwrap() {
        ImportPreparation::Draft { draft } => draft,
        ImportPreparation::Duplicate { .. } => panic!("expected fresh draft"),
    };
    let paper_id = match library::import_paper(
        &state.db,
        &state.paths,
        &ImportPaperRequest {
            source_path: draft.source_path,
            expected_sha256: Some(draft.sha256),
            metadata: import_metadata("Open Performance Paper"),
        },
    )
    .unwrap()
    {
        ImportOutcome::Imported { paper } => paper.id,
        ImportOutcome::Duplicate { .. } => panic!("expected import"),
    };
    // Cache a Text Block model for the first page so open includes model load.
    let model = json!({
        "schemaVersion": 1,
        "pipelineVersion": "text-blocks-v1",
        "scannedPages": [],
        "pages": [{
            "pageIndex": 0,
            "isScanned": false,
            "width": 612.0,
            "height": 792.0,
            "blocks": [{
                "id": "p0-b0-0000000000000000",
                "pageIndex": 0,
                "blockIndex": 0,
                "kind": "body",
                "confidence": 0.9,
                "text": "Opening paragraph of the paper.",
                "bbox": [0.1, 0.2, 0.9, 0.3],
                "column": 0,
                "lineCount": 1,
                "translatable": true,
                "skipReason": null
            }]
        }]
    });
    text_cache::save_text_model(&state.db, &state.paths, &paper_id, &model).unwrap();

    let mut samples = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let opened = reader::open_paper(&state.db, &paper_id).unwrap();
        assert_eq!(opened.progress.page_index, 0);
        let bytes = reader::read_pdf_bytes(&state.db, &state.paths, &paper_id).unwrap();
        assert!(bytes.len() > 9_000_000);
        let loaded = text_cache::load_text_model(&state.db, &state.paths, &paper_id).unwrap();
        assert!(loaded.is_some());
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    report("open_paper_backend_pdf_and_text_model", &samples);
    assert!(
        median(&samples) <= 1500.0,
        "open paper backend median {:.2} ms > 1500 ms",
        median(&samples)
    );
}

#[test]
fn fixture_100_papers_1000_highlights_library_load_meets_budget() {
    let dir = tempfile::tempdir().unwrap();
    let (paths, summary) = seed_fixture_in_data_dir(dir.path()).unwrap();
    assert_eq!(summary.papers, 100);
    assert_eq!(summary.highlights, 1000);
    let db = Database::open_at(&paths.db_path(), &paths.backups_dir()).unwrap();
    let mut samples = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let papers = db.with_conn(|conn| library::list_papers(conn)).unwrap();
        let serialized = serde_json::to_vec(&papers).unwrap();
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(papers.len(), 100);
        assert!(serialized.len() > 10_000);
        samples.push(elapsed);
    }
    report("library_100_papers_list_and_serialize", &samples);
    assert!(
        median(&samples) <= 2000.0,
        "100-paper library load median {:.2} ms > 2000 ms",
        median(&samples)
    );
}

fn seed_obsidian_paper(db: &Database, paper_id: &str) {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO papers
               (id, title, authors_json, year, venue, doi, arxiv, tags_json, created_at, updated_at)
             VALUES (?1, 'Obsidian Performance Paper', '[\"Ada Lovelace\"]', 2026, NULL, NULL, NULL, '[\"paper-reading\"]', ?2, ?2)",
            params![paper_id, TS],
        )?;
        conn.execute(
            "INSERT INTO paper_files
               (id, paper_id, sha256, relative_path, original_filename, byte_size, page_count, imported_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'paper.pdf', 1024, 1, ?5, ?5)",
            params![
                format!("file-{paper_id}"),
                paper_id,
                "3333333333333333333333333333333333333333333333333333333333333333",
                format!("library/pdfs/{paper_id}.pdf"),
                TS
            ],
        )?;
        Ok(())
    })
    .unwrap();
}

fn seed_obsidian_highlight(db: &Database, paper_id: &str, id: &str, text_start: i64, quote: &str) {
    db.with_conn(|conn| {
        conn.execute(
            "INSERT INTO highlights
               (id, paper_id, page_index, text_start, text_end, quote_exact, rects_json,
                color_key, anchor_status, created_at, updated_at)
             VALUES (?1, ?2, 0, ?3, ?4, ?5, '[[0.1,0.2,0.9,0.3]]', 'yellow', 'valid', ?6, ?6)",
            params![
                id,
                paper_id,
                text_start,
                text_start + quote.len() as i64,
                quote,
                TS
            ],
        )?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn obsidian_debounce_and_flush_with_native_temp_vault_meet_budget() {
    let dir = tempfile::tempdir().unwrap();
    let vault = dir.path().join("vault");
    fs::create_dir_all(vault.join(".obsidian")).unwrap();
    let home = dir.path().join("home");
    fs::create_dir_all(&home).unwrap();
    let data = dir.path().join("data");
    fs::create_dir_all(&data).unwrap();
    let db = Arc::new(Database::open_at(&data.join("library.db"), &data.join("backups")).unwrap());
    let service = Arc::new(ObsidianService::new_default(Arc::clone(&db), home));
    let paper_id = "0193b1a0-0000-7000-8000-000000000001";
    seed_obsidian_paper(&db, paper_id);
    seed_obsidian_highlight(
        &db,
        paper_id,
        "0193b1a0-0000-7000-8000-000000000401",
        0,
        "Initial Obsidian performance quote",
    );
    service
        .update_settings(ObsidianSettingsInput {
            vault_root: vault.to_string_lossy().into_owned(),
            note_folder: "3.Resources/Papers".into(),
        })
        .unwrap();
    let first = service.sync_now(paper_id, true).unwrap();
    assert_eq!(first.status, NoteSyncState::Synced);
    let note_path = vault.join(first.note_relative_path.as_deref().unwrap());

    let mut debounce_samples = Vec::new();
    for index in 0..5 {
        let quote = format!("Debounced performance quote {index}");
        let highlight_id = format!("0193b1a0-0000-7000-8000-0000000005{index:02}");
        seed_obsidian_highlight(&db, paper_id, &highlight_id, 1000 + index * 100, &quote);
        let start = Instant::now();
        service.notify_change(paper_id).unwrap();
        loop {
            let synced = fs::read_to_string(&note_path)
                .map(|content| content.contains(&quote))
                .unwrap_or(false);
            if synced {
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(4),
                "debounced Obsidian write did not appear in time"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        debounce_samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    report("obsidian_debounce_write", &debounce_samples);
    assert!(
        median(&debounce_samples) <= 2000.0,
        "Obsidian debounce median {:.2} ms > 2000 ms",
        median(&debounce_samples)
    );

    let mut flush_samples = Vec::new();
    for index in 0..5 {
        let quote = format!("Flushed performance quote {index}");
        let highlight_id = format!("0193b1a0-0000-7000-8000-0000000006{index:02}");
        seed_obsidian_highlight(&db, paper_id, &highlight_id, 2000 + index * 100, &quote);
        service.notify_change(paper_id).unwrap();
        let start = Instant::now();
        let status = service.flush(paper_id, false).unwrap();
        assert_eq!(status.status, NoteSyncState::Synced);
        let content = fs::read_to_string(&note_path).unwrap();
        assert!(content.contains(&quote));
        flush_samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    report("obsidian_force_flush", &flush_samples);
    assert!(
        median(&flush_samples) <= 1000.0,
        "Obsidian flush median {:.2} ms > 1000 ms",
        median(&flush_samples)
    );
}

// ---------------------------------------------------------------------------
// Deterministic mock provider timing (mock compiled only in dev/test builds).
// ---------------------------------------------------------------------------

#[cfg(debug_assertions)]
#[tokio::test]
async fn dev_mock_translation_first_batch_meets_budget() {
    use paper_reading_assistant_lib::providers::service;
    use paper_reading_assistant_lib::providers::types::{
        ProviderConfig, ProviderKind, SetTaskDefaultInput, TaskDefault, TaskSlot,
    };
    use paper_reading_assistant_lib::translation::pipeline::{
        self, BatchTranslationExecutor, RegistryExecutor, TranslatePageRequest,
        TranslationBlockStatus, TranslationConcurrency, TranslationEvent,
    };
    use std::sync::Mutex;

    let (_dir, state) = temp_state();
    let paper_id = "0193b1a0-0000-7000-8000-000000000001";
    seed_small_paper_for_ai(&state, paper_id);
    let now = TS.to_string();
    let mock_config = ProviderConfig {
        id: "mock".into(),
        preset: None,
        kind: ProviderKind::Ollama,
        label: "Deterministic Mock".into(),
        base_url: "http://127.0.0.1:0".into(),
        models: vec!["mock-fast".into()],
        enabled: true,
        api_key_hint: None,
        created_at: now.clone(),
        updated_at: now,
    };
    state
        .db
        .with_conn(|conn| {
            service::save_stored_providers(conn, &[mock_config])?;
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Translation,
                    default: Some(TaskDefault {
                        provider_id: "mock".into(),
                        model: "mock-fast".into(),
                    }),
                },
            )?;
            Ok(())
        })
        .unwrap();

    let mut samples = Vec::new();
    for _ in 0..5 {
        // Clear success cache so each sample measures a fresh first batch.
        state
            .db
            .with_conn(|conn| {
                conn.execute("DELETE FROM translation_entries", [])?;
                Ok(())
            })
            .unwrap();
        let first_batch_elapsed: Arc<Mutex<Option<Duration>>> = Arc::new(Mutex::new(None));
        let captured = Arc::clone(&first_batch_elapsed);
        let start = Instant::now();
        let prepared = pipeline::prepare_translation(
            &state.db,
            &state.paths,
            state.secrets.as_ref(),
            state.providers.as_ref(),
            &TranslatePageRequest {
                paper_id: paper_id.into(),
                page_index: 0,
                priority: Default::default(),
                block_ids: None,
            },
        )
        .unwrap();
        let runtime = prepared.runtime.clone().unwrap();
        let executor: Arc<dyn BatchTranslationExecutor> = Arc::new(RegistryExecutor {
            registry: Arc::clone(&state.providers),
            runtime,
        });
        let sink = Arc::new(move |event: TranslationEvent| {
            if let TranslationEvent::Block {
                status: TranslationBlockStatus::Translated,
                ..
            } = event
            {
                let mut slot = captured
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if slot.is_none() {
                    *slot = Some(start.elapsed());
                }
            }
        });
        let summary = pipeline::execute_translation(
            prepared,
            Arc::clone(&state.jobs),
            Arc::clone(&state.db),
            Some(executor),
            Arc::new(TranslationConcurrency::default()),
            sink,
        )
        .await
        .unwrap();
        assert_eq!(summary.translated_count, 10);
        let elapsed = first_batch_elapsed
            .lock()
            .unwrap()
            .expect("first translated block event")
            .as_secs_f64()
            * 1000.0;
        samples.push(elapsed);
    }
    report("mock_translation_first_batch", &samples);
    assert!(
        median(&samples) <= 1000.0,
        "mock translation first batch median {:.2} ms > 1000 ms",
        median(&samples)
    );
}

#[cfg(debug_assertions)]
#[tokio::test]
async fn dev_mock_ai_first_token_meets_budget() {
    use paper_reading_assistant_lib::ai::context::{AiAnchorInput, AiAnchorKind};
    use paper_reading_assistant_lib::ai::service::{
        self as ai_service, AiAskRequest, AiEvent, RegistryAiExecutor,
    };
    use paper_reading_assistant_lib::providers::service;
    use paper_reading_assistant_lib::providers::types::{
        ProviderConfig, ProviderKind, SetTaskDefaultInput, TaskDefault, TaskSlot,
    };
    use std::sync::Mutex;

    let (_dir, state) = temp_state();
    let paper_id = "0193b1a0-0000-7000-8000-000000000001";
    seed_small_paper_for_ai(&state, paper_id);
    let now = TS.to_string();
    let mock_config = ProviderConfig {
        id: "mock".into(),
        preset: None,
        kind: ProviderKind::Ollama,
        label: "Deterministic Mock".into(),
        base_url: "http://127.0.0.1:0".into(),
        models: vec!["mock-fast".into()],
        enabled: true,
        api_key_hint: None,
        created_at: now.clone(),
        updated_at: now,
    };
    state
        .db
        .with_conn(|conn| {
            service::save_stored_providers(conn, &[mock_config])?;
            service::set_task_default(
                conn,
                SetTaskDefaultInput {
                    task: TaskSlot::Explanation,
                    default: Some(TaskDefault {
                        provider_id: "mock".into(),
                        model: "mock-fast".into(),
                    }),
                },
            )?;
            Ok(())
        })
        .unwrap();

    let mut samples = Vec::new();
    for _ in 0..5 {
        let first_delta_elapsed: Arc<Mutex<Option<Duration>>> = Arc::new(Mutex::new(None));
        let captured = Arc::clone(&first_delta_elapsed);
        let start = Instant::now();
        let prepared = ai_service::prepare_ask(
            &state.db,
            &state.paths,
            state.secrets.as_ref(),
            state.providers.as_ref(),
            &AiAskRequest {
                paper_id: paper_id.into(),
                thread_id: None,
                anchor: Some(AiAnchorInput {
                    kind: AiAnchorKind::TextBlock,
                    highlight_id: None,
                    page_index: Some(0),
                    block_id: Some("p0-b0-0000000000000000".into()),
                    quote: None,
                    text_start: None,
                    text_end: None,
                    quote_prefix: None,
                    quote_suffix: None,
                    rects: None,
                }),
                question: "Explain this paragraph briefly.".into(),
                provider_id: None,
                model: None,
            },
        )
        .unwrap();
        let executor: Arc<dyn ai_service::AiStreamExecutor> = Arc::new(RegistryAiExecutor {
            registry: Arc::clone(&state.providers),
            runtime: prepared.runtime.clone(),
        });
        let sink: ai_service::AiEventSink = Arc::new(move |event: AiEvent| {
            if matches!(event, AiEvent::Delta { .. }) {
                let mut slot = captured
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                if slot.is_none() {
                    *slot = Some(start.elapsed());
                }
            }
        });
        let result = ai_service::execute_ai_run(
            prepared,
            Arc::clone(&state.jobs),
            Arc::clone(&state.db),
            executor,
            sink,
        )
        .await
        .unwrap();
        assert_eq!(result.assistant_message.status, "complete");
        let elapsed = first_delta_elapsed
            .lock()
            .unwrap()
            .expect("first AI delta event")
            .as_secs_f64()
            * 1000.0;
        samples.push(elapsed);
    }
    report("mock_ai_first_token", &samples);
    assert!(
        median(&samples) <= 300.0,
        "mock AI first token median {:.2} ms > 300 ms",
        median(&samples)
    );
}
