use serde_json::Value;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn repo_root() -> PathBuf {
    manifest_dir().parent().unwrap().to_path_buf()
}

fn read_json(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn parse_csp(csp: &str) -> BTreeMap<String, Vec<String>> {
    csp.split(';')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(|directive| {
            let mut parts = directive.split_whitespace();
            let name = parts.next().unwrap().to_string();
            let values = parts.map(String::from).collect();
            (name, values)
        })
        .collect()
}

#[test]
fn tauri_identifier_single_main_window_and_strict_csp() {
    let config = read_json(&manifest_dir().join("tauri.conf.json"));
    assert_eq!(config["identifier"], "com.paperreading.assistant");
    assert_eq!(config["productName"], "Paper Reading Assistant");
    assert_eq!(config["app"]["withGlobalTauri"], false);

    let windows = config["app"]["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0]["label"], "main");

    let capabilities = config["app"]["security"]["capabilities"]
        .as_array()
        .unwrap();
    assert_eq!(capabilities, &[Value::String("default".into())]);

    let csp = config["app"]["security"]["csp"].as_str().unwrap();
    assert!(!csp.contains("'unsafe-eval'"));
    assert!(!csp.contains(" asset:"));
    assert!(!csp.contains("asset.localhost"));
    assert!(!csp.contains('*'));
    let directives = parse_csp(csp);
    assert_eq!(directives["default-src"], vec!["'self'"]);
    assert_eq!(
        directives["script-src"],
        vec!["'self'", "'wasm-unsafe-eval'"]
    );
    assert_eq!(directives["style-src"], vec!["'self'", "'unsafe-inline'"]);
    assert_eq!(directives["worker-src"], vec!["'self'", "blob:"]);
    assert_eq!(
        directives["connect-src"],
        vec!["'self'", "ipc:", "http://ipc.localhost"]
    );
    assert_eq!(directives["img-src"], vec!["'self'", "data:", "blob:"]);
    assert_eq!(directives["font-src"], vec!["'self'", "data:"]);

    // No asset protocol configured.
    assert!(config["app"]["security"]
        .get("assetProtocol")
        .map(|v| v.is_null() || v == &serde_json::json!({ "enable": false }))
        .unwrap_or(true));
}

#[test]
fn capability_is_narrow_and_grants_only_core_dialog_and_allowlisted_commands() {
    let capabilities_dir = manifest_dir().join("capabilities");
    let mut files: Vec<String> = std::fs::read_dir(&capabilities_dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    files.sort();
    assert_eq!(files, vec!["default.json"]);

    let capability = read_json(&capabilities_dir.join("default.json"));
    assert_eq!(capability["identifier"], "default");
    assert_eq!(capability["windows"], serde_json::json!(["main"]));
    let permissions: Vec<&str> = capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert_eq!(
        permissions,
        vec![
            "core:default",
            "dialog:allow-open",
            "dialog:allow-save",
            "allow-library-list",
            "allow-library-pick-pdf",
            "allow-library-prepare-import",
            "allow-import-paper",
            "allow-library-update-metadata",
            "allow-library-update-paper-info",
            "allow-library-stage-pdf-replacement",
            "allow-library-staged-pdf-bytes",
            "allow-library-commit-pdf-replacement",
            "allow-library-cancel-pdf-replacement",
            "allow-library-delete-paper",
            "allow-reader-open-paper",
            "allow-reader-save-progress",
            "allow-reader-pdf-bytes",
            "allow-reader-text-model-load",
            "allow-reader-text-model-save",
            "allow-reader-thumbnail-save",
            "allow-job-cancel",
            "allow-providers-snapshot",
            "allow-provider-save-config",
            "allow-provider-save-key",
            "allow-provider-delete-key",
            "allow-provider-delete",
            "allow-provider-test-connection",
            "allow-provider-refresh-models",
            "allow-provider-ollama-probe",
            "allow-settings-set-task-default",
            "allow-settings-privacy-acknowledge",
            "allow-settings-privacy-revoke",
            "allow-settings-get-general",
            "allow-settings-update-general",
            "allow-settings-get-onboarding",
            "allow-settings-update-onboarding",
            "allow-cache-usage",
            "allow-cache-clear-extraction",
            "allow-cache-clear-translation",
            "allow-cache-clear-ai-history",
            "allow-backup-pick-export-path",
            "allow-backup-export",
            "allow-backup-reveal-in-finder",
            "allow-backup-pick-restore-zip",
            "allow-backup-prepare-restore",
            "allow-backup-apply-restore",
            "allow-backup-cancel-restore",
            "allow-translation-route",
            "allow-translation-cached-page",
            "allow-translation-translate-page",
            "allow-translation-cancel",
            "allow-translation-pause",
            "allow-translation-whole-paper-plan",
            "allow-translation-translate-whole-paper",
            "allow-translation-translate-selection",
            "allow-translation-switch-to-local-ollama",
            "allow-annotations-snapshot",
            "allow-highlight-create",
            "allow-highlight-update-color",
            "allow-highlight-set-note",
            "allow-highlight-delete",
            "allow-annotations-undo",
            "allow-annotations-redo",
            "allow-ai-route-info",
            "allow-ai-anchor-threads",
            "allow-ai-thread-detail",
            "allow-ai-create-thread",
            "allow-ai-ask",
            "allow-ai-regenerate",
            "allow-ai-cancel",
            "allow-ai-set-thread-model",
            "allow-ai-preview-context",
            "allow-ai-excerpts-list",
            "allow-ai-excerpt-save",
            "allow-ai-excerpt-update",
            "allow-ai-excerpt-edit",
            "allow-ai-excerpt-delete",
            "allow-obsidian-settings-get",
            "allow-obsidian-validate-settings",
            "allow-obsidian-settings-update",
            "allow-obsidian-pick-vault",
            "allow-obsidian-sync-status",
            "allow-obsidian-notify-change",
            "allow-obsidian-flush",
            "allow-obsidian-sync-now",
            "allow-obsidian-sync-all",
            "allow-obsidian-recreate-note",
            "allow-obsidian-template-preview",
            "allow-obsidian-template-options-update",
            "allow-obsidian-conflict-resolve",
            "allow-obsidian-conflict-recheck",
            "allow-obsidian-conflict-resume",
            "allow-obsidian-open-note",
        ]
    );
    let forbidden = [
        "fs:",
        "http:",
        "sql:",
        "store:",
        "stronghold:",
        "updater:",
        "opener:",
        "shell:",
        "process:",
        "dialog:allow-message",
        "path:",
        "asset:",
        "*",
    ];
    for permission in &permissions {
        for bad in forbidden {
            assert!(
                !permission.contains(bad),
                "capability must not grant {bad}: {permission}"
            );
        }
    }
}

#[test]
fn only_dialog_and_log_plugins_are_registered_and_custom_commands_are_allowlisted() {
    let cargo_toml = std::fs::read_to_string(manifest_dir().join("Cargo.toml")).unwrap();
    let forbidden_plugins = [
        "tauri-plugin-fs",
        "tauri-plugin-http",
        "tauri-plugin-sql",
        "tauri-plugin-store",
        "tauri-plugin-stronghold",
        "tauri-plugin-updater",
        "tauri-plugin-process",
        "tauri-plugin-opener",
        "tauri-plugin-shell",
    ];
    for plugin in forbidden_plugins {
        assert!(
            !cargo_toml.contains(plugin),
            "forbidden plugin dependency present: {plugin}"
        );
    }
    assert!(cargo_toml.contains("tauri-plugin-dialog = "));
    assert!(cargo_toml.contains("tauri-plugin-log = "));
    assert!(cargo_toml.contains("tauri = "));

    let build_rs = std::fs::read_to_string(manifest_dir().join("build.rs")).unwrap();
    let lib_rs = std::fs::read_to_string(manifest_dir().join("src/lib.rs")).unwrap();
    assert!(build_rs.contains("tauri_build::AppManifest::new().commands("));
    for command in [
        "library_list",
        "library_pick_pdf",
        "library_prepare_import",
        "import_paper",
        "library_update_metadata",
        "library_update_paper_info",
        "library_stage_pdf_replacement",
        "library_staged_pdf_bytes",
        "library_commit_pdf_replacement",
        "library_cancel_pdf_replacement",
        "library_delete_paper",
        "reader_open_paper",
        "reader_save_progress",
        "reader_pdf_bytes",
        "reader_text_model_load",
        "reader_text_model_save",
        "reader_thumbnail_save",
        "job_cancel",
        "cache_usage",
        "cache_clear_extraction",
        "cache_clear_translation",
        "cache_clear_ai_history",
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
        "obsidian_sync_all",
        "obsidian_recreate_note",
        "obsidian_template_preview",
        "obsidian_template_options_update",
        "obsidian_conflict_resolve",
        "obsidian_conflict_recheck",
        "obsidian_conflict_resume",
        "obsidian_open_note",
    ] {
        assert!(
            build_rs.contains(&format!("\"{command}\"")),
            "missing allowlisted command {command}"
        );
    }
    for command in [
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
    ] {
        assert!(
            build_rs.contains(&format!("\"{command}\"")),
            "missing allowlisted command {command}"
        );
        assert!(
            lib_rs.contains(&format!("commands::providers::{command}")),
            "missing invoke handler {command}"
        );
    }

    assert_eq!(lib_rs.matches(".plugin(").count(), 2);
    assert!(lib_rs.contains("tauri_plugin_dialog::init()"));
    assert!(lib_rs.contains("logging::log_plugin()"));
    assert!(lib_rs.contains("commands::library::library_list"));
    assert!(lib_rs.contains("commands::library::library_pick_pdf"));
    assert!(lib_rs.contains("commands::library::library_prepare_import"));
    assert!(lib_rs.contains("commands::library::import_paper"));
    assert!(lib_rs.contains("commands::library::library_update_metadata"));
    assert!(lib_rs.contains("commands::library::library_update_paper_info"));
    assert!(lib_rs.contains("commands::library::library_stage_pdf_replacement"));
    assert!(lib_rs.contains("commands::library::library_staged_pdf_bytes"));
    assert!(lib_rs.contains("commands::library::library_commit_pdf_replacement"));
    assert!(lib_rs.contains("commands::library::library_cancel_pdf_replacement"));
    assert!(lib_rs.contains("commands::library::library_delete_paper"));
    assert!(lib_rs.contains("commands::settings::settings_get_general"));
    assert!(lib_rs.contains("commands::settings::settings_update_general"));
    assert!(lib_rs.contains("commands::settings::settings_get_onboarding"));
    assert!(lib_rs.contains("commands::settings::settings_update_onboarding"));
    assert!(lib_rs.contains("commands::cache::cache_usage"));
    assert!(lib_rs.contains("commands::cache::cache_clear_extraction"));
    assert!(lib_rs.contains("commands::cache::cache_clear_translation"));
    assert!(lib_rs.contains("commands::cache::cache_clear_ai_history"));
    assert!(lib_rs.contains("commands::reader::reader_open_paper"));
    assert!(lib_rs.contains("commands::reader::reader_save_progress"));
    assert!(lib_rs.contains("commands::reader::reader_pdf_bytes"));
    assert!(lib_rs.contains("commands::reader::reader_text_model_load"));
    assert!(lib_rs.contains("commands::reader::reader_text_model_save"));
    assert!(lib_rs.contains("commands::reader::reader_thumbnail_save"));
    assert!(lib_rs.contains("commands::jobs::job_cancel"));
    assert!(lib_rs.contains("commands::translation::translation_route"));
    assert!(lib_rs.contains("commands::translation::translation_cached_page"));
    assert!(lib_rs.contains("commands::translation::translation_translate_page"));
    assert!(lib_rs.contains("commands::translation::translation_cancel"));
    assert!(lib_rs.contains("commands::translation::translation_pause"));
    assert!(lib_rs.contains("commands::translation::translation_whole_paper_plan"));
    assert!(lib_rs.contains("commands::translation::translation_translate_whole_paper"));
    assert!(lib_rs.contains("commands::translation::translation_translate_selection"));
    assert!(lib_rs.contains("commands::translation::translation_switch_to_local_ollama"));
    assert!(lib_rs.contains("commands::annotations::annotations_snapshot"));
    assert!(lib_rs.contains("commands::annotations::highlight_create"));
    assert!(lib_rs.contains("commands::annotations::highlight_update_color"));
    assert!(lib_rs.contains("commands::annotations::highlight_set_note"));
    assert!(lib_rs.contains("commands::annotations::highlight_delete"));
    assert!(lib_rs.contains("commands::annotations::annotations_undo"));
    assert!(lib_rs.contains("commands::annotations::annotations_redo"));
    assert!(lib_rs.contains("commands::ai::ai_route_info"));
    assert!(lib_rs.contains("commands::ai::ai_anchor_threads"));
    assert!(lib_rs.contains("commands::ai::ai_thread_detail"));
    assert!(lib_rs.contains("commands::ai::ai_create_thread"));
    assert!(lib_rs.contains("commands::ai::ai_ask"));
    assert!(lib_rs.contains("commands::ai::ai_regenerate"));
    assert!(lib_rs.contains("commands::ai::ai_cancel"));
    assert!(lib_rs.contains("commands::ai::ai_set_thread_model"));
    assert!(lib_rs.contains("commands::ai::ai_preview_context"));
    assert!(lib_rs.contains("commands::ai::ai_excerpts_list"));
    assert!(lib_rs.contains("commands::ai::ai_excerpt_save"));
    assert!(lib_rs.contains("commands::ai::ai_excerpt_update"));
    assert!(lib_rs.contains("commands::ai::ai_excerpt_edit"));
    assert!(lib_rs.contains("commands::ai::ai_excerpt_delete"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_settings_get"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_settings_update"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_sync_now"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_sync_all"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_template_preview"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_template_options_update"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_conflict_resolve"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_conflict_recheck"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_conflict_resume"));
    assert!(lib_rs.contains("commands::obsidian::obsidian_open_note"));
    for forbidden in [
        "tauri_plugin_fs",
        "tauri_plugin_http",
        "tauri_plugin_sql",
        "tauri_plugin_store",
        "tauri_plugin_stronghold",
        "tauri_plugin_updater",
    ] {
        assert!(!lib_rs.contains(forbidden));
    }

    let package_json = read_json(&repo_root().join("package.json"));
    let deps = package_json["dependencies"].as_object().unwrap();
    let dev_deps = package_json["devDependencies"].as_object().unwrap();
    for name in deps.keys().chain(dev_deps.keys()) {
        for forbidden in [
            "plugin-fs",
            "plugin-http",
            "plugin-sql",
            "plugin-store",
            "plugin-stronghold",
            "plugin-updater",
            "plugin-process",
            "plugin-opener",
            "plugin-shell",
        ] {
            assert!(
                !name.contains(forbidden),
                "webview dependency must not include {name}"
            );
        }
    }
    assert!(deps.contains_key("@tauri-apps/api"));
    assert!(dev_deps.contains_key("@tauri-apps/cli"));
}

#[test]
fn reader_pdf_bytes_uses_tauri_ipc_response_and_no_asset_protocol() {
    let source = std::fs::read_to_string(manifest_dir().join("src/commands/reader.rs")).unwrap();
    assert!(source.contains("tauri::ipc::Response"));
    assert!(source.contains("tauri::ipc::Response::new(bytes)"));
    assert!(!source.contains("asset://"));
    assert!(!source.contains("asset.localhost"));
    assert!(!source.contains("convertFileSrc"));
    let config = read_json(&manifest_dir().join("tauri.conf.json"));
    assert!(!config["app"]["security"]["csp"]
        .as_str()
        .unwrap()
        .contains("asset:"));
    assert!(!config["app"]["security"]["csp"]
        .as_str()
        .unwrap()
        .contains("http://asset.localhost"));
}

#[test]
fn webview_source_does_not_import_filesystem_network_or_sql_modules() {
    let src = repo_root().join("src");
    let mut files = Vec::new();
    collect_ts_files(&src, &mut files);
    assert!(!files.is_empty());
    for file in files {
        let name = file.file_name().unwrap().to_string_lossy();
        if name.ends_with(".test.ts") || name.ends_with(".test.tsx") {
            continue;
        }
        let content = std::fs::read_to_string(&file).unwrap();
        for forbidden in [
            "@tauri-apps/plugin-fs",
            "@tauri-apps/plugin-http",
            "@tauri-apps/plugin-sql",
            "@tauri-apps/plugin-store",
            "@tauri-apps/plugin-stronghold",
            "@tauri-apps/plugin-updater",
            "node:fs",
            "node:child_process",
            "fetch(",
            "XMLHttpRequest",
            "WebSocket(",
        ] {
            assert!(
                !content.contains(forbidden),
                "webview source {} contains forbidden capability {forbidden}",
                file.display()
            );
        }
    }
}

fn collect_ts_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_ts_files(&path, out);
        } else if path
            .extension()
            .map(|ext| ext == "ts" || ext == "tsx")
            .unwrap_or(false)
        {
            out.push(path);
        }
    }
}
