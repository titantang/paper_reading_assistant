pub mod ai;
pub mod annotations;
pub mod backup;
pub mod cache_data;
pub mod clock;
pub mod commands;
pub mod db;
pub mod error;
#[cfg(debug_assertions)]
pub mod fault_injection;
pub mod ids;
pub mod jobs;
pub mod library;
pub mod logging;
pub mod obsidian;
pub mod platform;
pub mod providers;
pub mod reader;
pub mod settings;
pub mod state;
pub mod text_cache;
pub mod translation;

use crate::error::AppError;
use crate::platform::paths::AppPaths;
use crate::state::AppState;
use tauri::Manager;

fn startup_error(err: AppError) -> Box<dyn std::error::Error> {
    logging::log_event(
        log::Level::Error,
        "startup_failed",
        &[("error_kind", err.kind.as_str())],
    );
    Box::new(err)
}

/// Build and run the Paper Reading Assistant desktop application.
pub fn run() {
    tauri::Builder::default()
        // Only these two plugins are registered: dialog (native open/save) and
        // log (Rust-side file logging). No fs/http/sql/store/stronghold/updater.
        .plugin(tauri_plugin_dialog::init())
        .plugin(logging::log_plugin())
        .setup(|app| {
            let paths = AppPaths::from_app(app.handle()).map_err(startup_error)?;
            let state = AppState::initialize(paths).map_err(startup_error)?;
            logging::log_event(
                log::Level::Info,
                "app_started",
                &[("schema_version", &db::CURRENT_SCHEMA_VERSION.to_string())],
            );
            app.manage(state);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::library::library_list,
            commands::library::library_pick_pdf,
            commands::library::library_prepare_import,
            commands::library::import_paper,
            commands::library::library_update_metadata,
            commands::library::library_update_paper_info,
            commands::library::library_stage_pdf_replacement,
            commands::library::library_staged_pdf_bytes,
            commands::library::library_commit_pdf_replacement,
            commands::library::library_cancel_pdf_replacement,
            commands::library::library_delete_paper,
            commands::reader::reader_open_paper,
            commands::reader::reader_save_progress,
            commands::reader::reader_pdf_bytes,
            commands::reader::reader_text_model_load,
            commands::reader::reader_text_model_save,
            commands::reader::reader_thumbnail_save,
            commands::jobs::job_cancel,
            commands::providers::providers_snapshot,
            commands::providers::provider_save_config,
            commands::providers::provider_save_key,
            commands::providers::provider_delete_key,
            commands::providers::provider_delete,
            commands::providers::provider_test_connection,
            commands::providers::provider_refresh_models,
            commands::providers::provider_ollama_probe,
            commands::providers::settings_set_task_default,
            commands::providers::settings_privacy_acknowledge,
            commands::providers::settings_privacy_revoke,
            commands::settings::settings_get_general,
            commands::settings::settings_update_general,
            commands::settings::settings_get_onboarding,
            commands::settings::settings_update_onboarding,
            commands::cache::cache_usage,
            commands::cache::cache_clear_extraction,
            commands::cache::cache_clear_translation,
            commands::cache::cache_clear_ai_history,
            commands::backup::backup_pick_export_path,
            commands::backup::backup_export,
            commands::backup::backup_reveal_in_finder,
            commands::backup::backup_pick_restore_zip,
            commands::backup::backup_prepare_restore,
            commands::backup::backup_apply_restore,
            commands::backup::backup_cancel_restore,
            commands::translation::translation_route,
            commands::translation::translation_cached_page,
            commands::translation::translation_translate_page,
            commands::translation::translation_cancel,
            commands::translation::translation_pause,
            commands::translation::translation_whole_paper_plan,
            commands::translation::translation_translate_whole_paper,
            commands::translation::translation_translate_selection,
            commands::translation::translation_switch_to_local_ollama,
            commands::annotations::annotations_snapshot,
            commands::annotations::highlight_create,
            commands::annotations::highlight_update_color,
            commands::annotations::highlight_set_note,
            commands::annotations::highlight_delete,
            commands::annotations::annotations_undo,
            commands::annotations::annotations_redo,
            commands::ai::ai_route_info,
            commands::ai::ai_anchor_threads,
            commands::ai::ai_thread_detail,
            commands::ai::ai_create_thread,
            commands::ai::ai_ask,
            commands::ai::ai_regenerate,
            commands::ai::ai_cancel,
            commands::ai::ai_set_thread_model,
            commands::ai::ai_preview_context,
            commands::ai::ai_excerpts_list,
            commands::ai::ai_excerpt_save,
            commands::ai::ai_excerpt_update,
            commands::ai::ai_excerpt_edit,
            commands::ai::ai_excerpt_delete,
            commands::obsidian::obsidian_settings_get,
            commands::obsidian::obsidian_validate_settings,
            commands::obsidian::obsidian_settings_update,
            commands::obsidian::obsidian_pick_vault,
            commands::obsidian::obsidian_sync_status,
            commands::obsidian::obsidian_notify_change,
            commands::obsidian::obsidian_flush,
            commands::obsidian::obsidian_sync_now,
            commands::obsidian::obsidian_sync_all,
            commands::obsidian::obsidian_recreate_note,
            commands::obsidian::obsidian_template_preview,
            commands::obsidian::obsidian_template_options_update,
            commands::obsidian::obsidian_conflict_resolve,
            commands::obsidian::obsidian_conflict_recheck,
            commands::obsidian::obsidian_conflict_resume,
            commands::obsidian::obsidian_open_note,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Paper Reading Assistant")
        .run(|app_handle, event| {
            if matches!(
                event,
                tauri::RunEvent::ExitRequested { .. } | tauri::RunEvent::Exit
            ) {
                if let Some(state) = app_handle.try_state::<AppState>() {
                    state.obsidian.flush_all();
                }
            }
        });
}
