//! The dates a cell may hold, read and written in one place: the grid shows as a date what a filter
//! compares as one and the check accepts, and the search looks in the text the grid shows.

use chrono::{DateTime, Utc};
use kition_time::{Millis, Zone};
use serde_json::Value;

use crate::Field;
use crate::collate::display;

/// Whether a field of type `kind` holds dates.
pub fn is_date_type(kind: &str) -> bool {
    matches!(kind, "date" | "datetime" | "createdTime" | "lastModifiedTime")
}

/// The wall time the date `value` shows in `zone`, and the offset it is read with: a number is an
/// instant in Unix milliseconds ([`Zone::wall_of_number`]), a text as [`Zone::wall_of`] reads it.
/// `None` for a value that is no date, which the grid shows as it is stored.
pub fn date_wall(value: &Value, zone: &Zone) -> Option<(Millis, i32)> {
    match value {
        Value::Number(number) => zone.wall_of_number(number.as_f64()?),
        Value::String(text) => zone.wall_of(text),
        _ => None,
    }
}

/// `GMT+8`, `GMT-3:30`, `GMT+0`: the label of an offset, as the editor writes it.
fn zone_label(minutes: i32) -> String {
    let sign = if minutes >= 0 { '+' } else { '-' };
    let (hours, rest) = (minutes.unsigned_abs() / 60, minutes.unsigned_abs() % 60);
    if rest == 0 { format!("GMT{sign}{hours}") } else { format!("GMT{sign}{hours}:{rest:02}") }
}

/// A date field's value in its `dateFormat`, read in `zone`: an instant (a number, or text with
/// its offset) shows its wall time there; a calendar day and a date-time without an offset show as
/// they are written.
pub fn date_in(field: &Field, value: Option<&Value>, zone: &Zone) -> String {
    let wall = value.and_then(|value| date_wall(value, zone));
    let Some((time, offset)) = wall.and_then(|(millis, offset)| Some((DateTime::<Utc>::from_timestamp_millis(millis)?, offset))) else {
        return display(value);
    };
    let default = if field.field_type == "date" { "yearMonthDaySlash" } else { "yearMonthDayTimeSlash" };
    let format = field.options.get("dateFormat").and_then(Value::as_str).unwrap_or(default);
    let pattern = match format {
        "yearMonthDayTimeSlash" => "%Y/%m/%d %H:%M",
        "yearMonthDayTimeZoneSlash" => "%Y/%m/%d %H:%M (ZONE)",
        "yearMonthDayDash" => "%Y-%m-%d",
        "yearMonthDayTimeDash" => "%Y-%m-%d %H:%M",
        "yearMonthDayTimeZoneDash" => "%Y-%m-%d %H:%M (ZONE)",
        "monthDayDash" => "%m-%d",
        "monthDayYearSlash" => "%m/%d/%Y",
        "dayMonthYearSlash" => "%d/%m/%Y",
        _ => "%Y/%m/%d",
    };
    time.format(pattern).to_string().replace("ZONE", &zone_label(offset))
}

/// The text a cell of `field` shows, for cells drawn as text, its dates read in `zone`.
pub fn cell_text_in(field: &Field, value: Option<&Value>, zone: &Zone) -> String {
    if is_date_type(&field.field_type) { date_in(field, value, zone) } else { display(value) }
}
