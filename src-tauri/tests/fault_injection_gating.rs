fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

#[cfg(debug_assertions)]
#[test]
fn debug_build_contains_fault_injection_hooks() {
    let marker = paper_reading_assistant_lib::fault_injection::marker();
    assert_eq!(marker, "PRPA_FAULT_INJECTION_DEV_ONLY_MARKER");
    const REVERSED_MARKER: &str = "REKRAM_YLNO_VED_NOITCEJNI_TLUAF_APRP";
    let reversed_back: Vec<u8> = REVERSED_MARKER.bytes().rev().collect();
    assert_eq!(
        reversed_back,
        marker.as_bytes(),
        "release gating test needle must match the marker"
    );
    let exe = std::env::current_exe().unwrap();
    let bytes = std::fs::read(exe).unwrap();
    assert!(
        contains(&bytes, marker.as_bytes()),
        "debug test binary should include the fault-injection marker"
    );
}

#[cfg(not(debug_assertions))]
#[test]
fn release_build_compiles_out_fault_injection_hooks() {
    // Reverse of the marker so this test binary does not contain the literal.
    const REVERSED_MARKER: &str = "REKRAM_YLNO_VED_NOITCEJNI_TLUAF_APRP";
    let needle: Vec<u8> = REVERSED_MARKER.bytes().rev().collect();
    let exe = std::env::current_exe().unwrap();
    let bytes = std::fs::read(exe).unwrap();
    assert!(
        !contains(&bytes, &needle),
        "release test binary must not include fault-injection hooks"
    );
    // The fault-injection module is cfg'd out entirely in release builds;
    // referencing `paper_reading_assistant_lib::fault_injection` here would
    // fail to compile.
}
