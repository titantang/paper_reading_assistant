fn main() {
    // Explicit allowlist of custom commands. Tauri generates `allow-*`
    // permissions from this manifest; the main-window capability references
    // the specific `allow-*` entries for each command.
    let attributes =
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new().commands(&[
            "library_list",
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
        ]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
