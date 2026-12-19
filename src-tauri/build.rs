fn main() {
    // Explicit allowlist of custom commands. Tauri generates `allow-*`
    // permissions from this manifest; the main-window capability references
    // the specific `allow-library-list` and `allow-job-cancel` entries.
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["library_list", "job_cancel"]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
