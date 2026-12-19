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
            "reader_open_paper",
            "reader_save_progress",
            "reader_pdf_bytes",
            "job_cancel",
        ]));
    tauri_build::try_build(attributes).expect("failed to run tauri-build");
}
