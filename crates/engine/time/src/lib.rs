//! Millisecond timestamps.
//!
//! Kition works with an instant as a Unix timestamp in milliseconds (`i64`), the form HTTP JSON
//! returns. A file stores an instant as RFC 3339 text ([`to_rfc3339`]), read back by
//! [`parse_rfc3339`], which reads that form only.
//!
//! This crate has no runtime dependencies, so table documents
//! (`kition-table-file`) build for `wasm32-unknown-unknown`.

use chrono::{DateTime, TimeZone, Utc};

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

/// `SOURCE_DATE_EPOCH` (seconds), when the process has it: a reproducible build (a showcase
/// sample, a gate case) then stores this time instead of the clock's. It never changes ids
/// (`kition-table-file`'s ids count only with their `reproducible-ids` feature and
/// `KITION_REPRODUCIBLE_IDS`). Read once.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn source_date_epoch() -> Option<i64> {
    static EPOCH: std::sync::OnceLock<Option<i64>> = std::sync::OnceLock::new();
    *EPOCH.get_or_init(|| std::env::var("SOURCE_DATE_EPOCH").ok().and_then(|value| value.trim().parse::<i64>().ok()))
}

/// The page has no environment: never reproducible.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn source_date_epoch() -> Option<i64> {
    None
}

/// The current time in Unix milliseconds ([`source_date_epoch`] when it is set).
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[allow(clippy::disallowed_methods, reason = "off wasm only; the page reads Date.now()")]
pub fn now_millis() -> Millis {
    if let Some(seconds) = source_date_epoch() {
        return seconds.saturating_mul(1000);
    }
    match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(elapsed) => Millis::try_from(elapsed.as_millis()).unwrap_or(Millis::MAX),
        Err(before) => Millis::try_from(before.duration().as_millis()).map(|millis| -millis).unwrap_or(Millis::MIN),
    }
}

/// The current time in Unix milliseconds, from the page's `Date.now()`.
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub fn now_millis() -> Millis {
    js_sys::Date::now() as Millis
}

/// Parses an RFC 3339 timestamp (date and time joined by `T`, with its offset) and returns Unix
/// milliseconds; any other text is `None`, a space for the `T` included.
pub fn parse_rfc3339(raw: &str) -> Option<Millis> {
    let raw = raw.trim();
    if raw.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    DateTime::parse_from_rfc3339(raw).ok().map(|parsed| parsed.timestamp_millis())
}

/// Formats milliseconds as RFC 3339 in UTC, for logs and external services
/// that require text.
pub fn to_rfc3339(millis: Millis) -> String {
    Utc.timestamp_millis_opt(millis).single().map(|time| time.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rfc3339_and_nothing_else() {
        let utc = 1_791_518_226_000_i64; // 2026-10-09T03:57:06Z
        assert_eq!(parse_rfc3339("2026-10-09T03:57:06.334Z"), Some(utc + 334));
        assert_eq!(parse_rfc3339("2026-10-09T11:57:06+08:00"), Some(utc));
        // Layouts without an offset, minute precision and dates are no stored time.
        for raw in ["2026-10-09 03:57:06.25", "2026-10-09 03:57:06", "2026-10-09T03:57:06", "2026-10-09 03:57", "2026-10-09", "not a time", ""] {
            assert_eq!(parse_rfc3339(raw), None, "{raw}");
        }
        // Nor is a time with a space for the `T`, even with its offset (a SQLite layout).
        for raw in ["2026-10-09 11:57:06.334767+08:00", "0001-01-01 00:00:00+00:00", "2026-10-09 03:57:06Z"] {
            assert_eq!(parse_rfc3339(raw), None, "{raw}");
        }
    }

    #[test]
    fn formats_rfc3339() {
        assert_eq!(to_rfc3339(1_791_518_226_334), "2026-10-09T03:57:06.334Z");
    }

    #[test]
    fn now_is_milliseconds() {
        let now = now_millis();
        assert!(now > 1_700_000_000_000 && now < 10_000_000_000_000);
    }
}
