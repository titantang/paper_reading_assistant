//! UTC timestamp helpers with millisecond precision.

use time::{macros::format_description, OffsetDateTime};

const UTC_MILLIS_FORMAT: &[time::format_description::FormatItem<'static>] =
    format_description!("[year]-[month]-[day]T[hour]:[minute]:[second].[subsecond digits:3]Z");
const SNAPSHOT_TIMESTAMP_FORMAT: &[time::format_description::FormatItem<'static>] =
    format_description!("[year][month][day]T[hour][minute][second][subsecond digits:3]Z");

/// Format a UTC instant as `YYYY-MM-DDTHH:mm:ss.sssZ`.
pub fn format_utc_millis(dt: OffsetDateTime) -> String {
    dt.to_offset(time::UtcOffset::UTC)
        .format(UTC_MILLIS_FORMAT)
        .expect("UTC millisecond format is valid for representable years")
}

/// Current UTC time formatted with millisecond precision.
pub fn now_utc_millis() -> String {
    format_utc_millis(OffsetDateTime::now_utc())
}

/// Compact, lexicographically sortable UTC timestamp for backup filenames.
pub fn format_snapshot_timestamp(dt: OffsetDateTime) -> String {
    dt.to_offset(time::UtcOffset::UTC)
        .format(SNAPSHOT_TIMESTAMP_FORMAT)
        .expect("UTC snapshot format is valid for representable years")
}
