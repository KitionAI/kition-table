//! Millisecond timestamps, and the time zone a person reads them in ([`Zone`]).
//!
//! Kition works with an instant as a Unix timestamp in milliseconds (`i64`), the form HTTP JSON
//! returns. A file stores an instant as RFC 3339 text ([`to_rfc3339`]), read back by
//! [`parse_rfc3339`], which reads that form only.
//!
//! This crate has no runtime dependencies, so table documents
//! (`kition-table-file`) build for `wasm32-unknown-unknown`.

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeZone, Utc};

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

/// Where dates are read: the UTC offset (minutes east) from each instant (Unix milliseconds) on,
/// oldest first, as the page's time zone has them; none is UTC (a picture, a read of the headless
/// kit: the same on every machine). An instant before the first change takes the first offset.
///
/// What a cell shows and which day a filter finds it on are both its wall time in the zone
/// ([`Zone::wall`], [`Zone::wall_of`]), so they agree.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Zone {
    pub changes: Vec<(Millis, i32)>,
}

/// The layouts of a date-time without an offset ([`Zone::wall_of`]).
const AS_WRITTEN: [&str; 4] = ["%Y-%m-%dT%H:%M:%S%.f", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%d %H:%M"];

/// The layouts of an instant RFC 3339 does not write: without seconds, or its offset as `+0800`.
const WITH_OFFSET: [&str; 4] = ["%Y-%m-%dT%H:%M:%S%.f%#z", "%Y-%m-%dT%H:%M%#z", "%Y-%m-%d %H:%M:%S%.f%#z", "%Y-%m-%d %H:%M%#z"];

impl Zone {
    /// The offset (minutes east of UTC) at `millis`.
    pub fn offset_at(&self, millis: Millis) -> i32 {
        let after = self.changes.partition_point(|(at, _)| *at <= millis);
        self.changes.get(after.saturating_sub(1)).map_or(0, |(_, minutes)| *minutes)
    }

    /// The wall time of the instant `millis`, as the Unix milliseconds of the same clock reading in
    /// UTC, and the offset it is read with.
    pub fn wall(&self, millis: Millis) -> (Millis, i32) {
        let offset = self.offset_at(millis);
        (millis.saturating_add(i64::from(offset) * 60_000), offset)
    }

    /// The wall time of an instant held as a number (Unix milliseconds); `None` for one past the
    /// calendar.
    pub fn wall_of_number(&self, millis: f64) -> Option<(Millis, i32)> {
        let wall = self.wall(millis as Millis);
        DateTime::<Utc>::from_timestamp_millis(wall.0).map(|_| wall)
    }

    /// The wall time of a date as a cell's text writes it (as [`Zone::wall`] answers it): ISO 8601,
    /// a space for the `T` too, the seconds and the offset left out or not. Text with its offset is
    /// an instant; a calendar day (`2026-11-28`) and a date-time without an offset are as they are
    /// written, in every zone. `None` for text that is no date.
    pub fn wall_of(&self, text: &str) -> Option<(Millis, i32)> {
        let text = text.trim();
        // A year is four digits; the layouts would read fewer (`26-11-28`).
        let (year, rest) = text.split_at_checked(4)?;
        if !rest.starts_with('-') || !year.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
            return date.and_hms_opt(0, 0, 0).map(|time| (time.and_utc().timestamp_millis(), 0));
        }
        if let Ok(time) = DateTime::parse_from_rfc3339(text) {
            return Some(self.wall(time.timestamp_millis()));
        }
        if let Some(time) = AS_WRITTEN.iter().find_map(|layout| NaiveDateTime::parse_from_str(text, layout).ok()) {
            return Some((time.and_utc().timestamp_millis(), 0));
        }
        WITH_OFFSET.iter().find_map(|layout| DateTime::parse_from_str(text, layout).ok()).map(|time| self.wall(time.timestamp_millis()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-06-13T18:30:00Z.
    const EVENING: Millis = 1_781_375_400_000;

    #[test]
    fn an_instant_is_read_in_the_zone_and_a_written_day_is_as_written() {
        let shanghai = Zone { changes: vec![(i64::MIN, 480)] };
        assert_eq!(shanghai.wall_of("2026-06-13T18:30:00Z"), Some((EVENING + 480 * 60_000, 480)));
        assert_eq!(shanghai.wall_of("2026-06-14T02:30:00+08:00"), Some((EVENING + 480 * 60_000, 480)), "the same instant");
        assert_eq!(shanghai.wall(EVENING), (EVENING + 480 * 60_000, 480));
        assert_eq!(Zone::default().wall_of("2026-06-13T18:30:00Z"), Some((EVENING, 0)));
        // No offset is written: the same in every zone.
        for (text, millis) in [("2026-06-13", EVENING - 66_600_000), ("2026-06-13T18:30", EVENING), ("2026-06-13 18:30:00", EVENING)] {
            assert_eq!(shanghai.wall_of(text), Some((millis, 0)), "{text}");
            assert_eq!(Zone::default().wall_of(text), Some((millis, 0)), "{text}");
        }
        assert_eq!(shanghai.wall_of("soon"), None);
    }

    #[test]
    fn a_zone_has_the_offset_of_each_instant() {
        // Daylight saving time ends at 1_793_512_800_000 (New York, 2026-11-01).
        let new_york = Zone { changes: vec![(i64::MIN, -300), (1_772_953_200_000, -240), (1_793_512_800_000, -300)] };
        assert_eq!(new_york.offset_at(EVENING), -240);
        assert_eq!(new_york.offset_at(1_793_512_800_000), -300);
        assert_eq!(new_york.offset_at(0), -300);
        assert_eq!(Zone { changes: vec![(0, 60)] }.offset_at(-1), 60, "before the first change, the first offset");
    }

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
