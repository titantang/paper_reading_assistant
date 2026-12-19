fn main() {
    #[cfg(target_os = "macos")]
    {
        println!("cargo:rerun-if-changed=native/obsidian_macos.m");
        cc::Build::new()
            .file("native/obsidian_macos.m")
            .flag("-fobjc-arc")
            .compile("obsidian_macos");
        println!("cargo:rustc-link-lib=framework=Foundation");
        println!("cargo:rustc-link-lib=framework=AppKit");
    }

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
            "annotations_snapshot",
            "highlight_create",
            "highlight_update_color",
            "highlight_set_note",
            "highlight_delete",
            "annotations_undo",
            "annotations_redo",
            "ai_route_info",
            "ai_anchor_threads",
            "ai_thread_detail",
            "ai_create_thread",
            "ai_ask",
            "ai_regenerate",
            "ai_cancel",
            "ai_set_thread_model",
            "ai_preview_context",
            "ai_excerpts_list",
            "ai_excerpt_save",
            "ai_excerpt_update",
            "ai_excerpt_edit",
            "ai_excerpt_delete",
            "obsidian_settings_get",
            "obsidian_validate_settings",
            "obsidian_settings_update",
            "obsidian_pick_vault",
            "obsidian_sync_status",
            "obsidian_notify_change",
            "obsidian_flush",
            "obsidian_sync_now",
            "obsidian_recreate_note",
            "obsidian_open_note",
        ]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
