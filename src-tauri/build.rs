fn main() {
    // Explicit allowlist of custom commands. Tauri generates `allow-*`
    // permissions from this manifest; the main-window capability references
    // the specific command permissions.
    let attributes =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "library_list",
            "library_pick_pdf",
            "library_prepare_import",
            "import_paper",
            "library_update_metadata",
            "library_update_paper_info",
            "reader_open_paper",
            "reader_save_progress",
            "reader_pdf_bytes",
            "reader_text_model_load",
            "reader_text_model_save",
            "reader_thumbnail_save",
            "job_cancel",
            "providers_snapshot",
            "provider_save_config",
            "provider_save_key",
            "provider_delete_key",
            "provider_delete",
            "provider_test_connection",
            "provider_refresh_models",
            "provider_ollama_probe",
            "settings_set_task_default",
            "settings_privacy_acknowledge",
            "settings_privacy_revoke",
            "settings_get_general",
            "settings_update_general",
            "translation_route",
            "translation_cached_page",
            "translation_translate_page",
            "translation_cancel",
            "translation_pause",
            "translation_whole_paper_plan",
            "translation_translate_whole_paper",
            "translation_translate_selection",
            "translation_switch_to_local_ollama",
        ]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
