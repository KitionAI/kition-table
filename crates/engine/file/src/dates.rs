//! The dates a cell may hold, read in one place: the grid shows as a date what a filter compares as
//! one and the check accepts.

use kition_time::{Millis, Zone};
use serde_json::Value;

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
