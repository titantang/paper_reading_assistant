use paper_reading_assistant_lib::clock::format_utc_millis;
use paper_reading_assistant_lib::ids::new_uuid_v7;
use time::{macros::format_description, OffsetDateTime};

#[test]
fn ids_are_lowercase_hyphenated_uuid_v7() {
    let id = new_uuid_v7();
    assert_eq!(id.len(), 36);
    assert_eq!(id, id.to_lowercase());
    assert_eq!(&id[14..15], "7", "UUID version nibble must be 7");
    assert!(matches!(&id[19..20], "8" | "9" | "a" | "b"));
    let parsed = uuid::Uuid::parse_str(&id).unwrap();
    assert_eq!(parsed.get_version_num(), 7);
    assert_eq!(parsed.hyphenated().to_string(), id);
}

#[test]
fn ids_are_unique_and_sortable_by_time() {
    let first = new_uuid_v7();
    std::thread::sleep(std::time::Duration::from_millis(2));
    let second = new_uuid_v7();
    assert_ne!(first, second);
    assert!(
        first < second,
        "UUIDv7 values should sort in creation order"
    );
}

#[test]
fn utc_timestamps_have_millisecond_precision() {
    let dt = OffsetDateTime::from_unix_timestamp_nanos(1_735_000_000_123_000_000).unwrap();
    assert_eq!(format_utc_millis(dt), "2024-12-24T00:26:40.123Z");
}

#[test]
fn formatted_timestamp_round_trips() {
    let dt = OffsetDateTime::from_unix_timestamp_nanos(1_735_000_000_123_456_789).unwrap();
    let formatted = format_utc_millis(dt);
    assert_eq!(formatted.len(), 24);
    assert!(formatted.ends_with('Z'));
    let parsed =
        OffsetDateTime::parse(&formatted, &time::format_description::well_known::Rfc3339).unwrap();
    assert_eq!(parsed.nanosecond(), 123_000_000);
    assert_eq!(parsed.offset(), time::UtcOffset::UTC);
    let _format =
        format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
}
