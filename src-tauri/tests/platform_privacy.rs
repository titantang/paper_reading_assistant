use paper_reading_assistant_lib::platform::fs::{copy_atomic, write_atomic};
use paper_reading_assistant_lib::platform::paths::AppPaths;
use paper_reading_assistant_lib::platform::secrets::SecretString;
use std::fs;

#[test]
fn app_paths_derive_all_required_locations_from_platform_roots() {
    let root = tempfile::tempdir().unwrap();
    let paths = AppPaths::from_roots(
        root.path().join("data"),
        root.path().join("cache"),
        root.path().join("logs"),
    );
    assert_eq!(paths.db_path(), paths.data_dir.join("library.db"));
    assert_eq!(paths.backups_dir(), paths.data_dir.join("backups"));
    assert_eq!(
        paths.pdfs_dir(),
        paths.data_dir.join("library").join("pdfs")
    );
    assert_eq!(paths.text_cache_dir(), paths.cache_dir.join("text"));
    assert_eq!(paths.thumbs_cache_dir(), paths.cache_dir.join("thumbs"));
    assert_eq!(paths.log_dir, root.path().join("logs"));

    paths.ensure_dirs().unwrap();
    assert!(paths.data_dir.is_dir());
    assert!(paths.backups_dir().is_dir());
    assert!(paths.pdfs_dir().is_dir());
    assert!(paths.text_cache_dir().is_dir());
    assert!(paths.thumbs_cache_dir().is_dir());

    // Paths are relative to the injected roots, never a hardcoded user path.
    assert!(paths.db_path().starts_with(root.path()));
}

#[test]
fn atomic_write_replaces_files_and_leaves_no_hidden_temp_files() {
    let dir = tempfile::tempdir().unwrap();
    let target = dir.path().join("note.md");
    write_atomic(&target, "first".as_bytes()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "first");
    write_atomic(&target, "second".as_bytes()).unwrap();
    assert_eq!(fs::read_to_string(&target).unwrap(), "second");
    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["note.md"]);
}

#[test]
fn atomic_write_failure_cleans_temp_file_and_keeps_existing_destination() {
    let dir = tempfile::tempdir().unwrap();
    // Destination is an existing non-empty directory, so atomic rename must fail.
    let target = dir.path().join("occupied");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("keep.txt"), b"keep").unwrap();

    let err = write_atomic(&target, b"payload").unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::Io);
    assert!(target.is_dir());
    assert_eq!(fs::read(target.join("keep.txt")).unwrap(), b"keep");

    let names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, vec!["occupied"], "hidden temp file must be removed");
}

#[test]
fn atomic_copy_copies_streams_and_cleans_temp_on_failure() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("source.pdf");
    let payload = vec![0xABu8; 200_000];
    fs::write(&source, &payload).unwrap();
    let target = dir.path().join("copied.pdf");
    assert_eq!(copy_atomic(&source, &target).unwrap(), payload.len() as u64);
    assert_eq!(fs::read(&target).unwrap(), payload);

    let occupied = dir.path().join("occupied.pdf");
    fs::create_dir(&occupied).unwrap();
    fs::write(occupied.join("keep.txt"), b"keep").unwrap();
    let err = copy_atomic(&source, &occupied).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::Io);
    assert_eq!(fs::read(occupied.join("keep.txt")).unwrap(), b"keep");

    let missing = dir.path().join("missing.pdf");
    let err = copy_atomic(&missing, &dir.path().join("never.pdf")).unwrap_err();
    assert_eq!(err.kind, paper_reading_assistant_lib::error::ErrorKind::Io);
    assert!(!dir.path().join("never.pdf").exists());

    let mut names: Vec<String> = fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    assert_eq!(names, vec!["copied.pdf", "occupied.pdf", "source.pdf"]);
}

#[test]
fn secret_string_never_exposes_plaintext_in_debug_display_or_serialization() {
    let secret = SecretString::new("sk-proj-super-secret-value-1234");
    assert_eq!(secret.expose_secret(), "sk-proj-super-secret-value-1234");
    assert_eq!(&secret.expose_secret()[..3], "sk-");
    let debug = format!("{secret:?}");
    let display = format!("{secret}");
    let json = serde_json::to_string(&secret).unwrap();
    for output in [debug, display, json] {
        assert!(!output.contains("super-secret"), "leaked in {output}");
        assert!(
            output.contains("[REDACTED]"),
            "expected redaction in {output}"
        );
    }
    let hint = secret.masked_hint();
    assert_eq!(hint, "…1234");
    assert!(!hint.contains("super-secret"));
}
