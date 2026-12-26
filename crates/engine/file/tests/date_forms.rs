//! The values a cell reads as a date, and the ones it does not: `date_forms.json`, which the
//! editor's own reading is tested by too (`web/src/editor/table/lib/dateFormatting.spec.ts`). A
//! form with `instant` (Unix milliseconds) is that instant, one with `written` that wall time (as
//! the milliseconds of the same clock reading in UTC) in every zone, and any other is no date. `day`
//! is the day the grid shows, when that is not 13 June 2026.
#![allow(clippy::unwrap_used)]

use kition_table_file::date_wall;
use kition_time::Zone;
use serde_json::Value;

#[test]
fn a_date_is_read_in_every_form_of_the_list_and_in_no_other() {
    let forms: Vec<Value> = serde_json::from_str(include_str!("date_forms.json")).unwrap();
    for form in &forms {
        for minutes in [0, 480] {
            let zone = Zone { changes: vec![(i64::MIN, minutes)] };
            let expected = match (form["instant"].as_i64(), form["written"].as_i64()) {
                (Some(instant), _) => Some((instant + i64::from(minutes) * 60_000, minutes)),
                (None, Some(written)) => Some((written, 0)),
                (None, None) => None,
            };
            assert_eq!(date_wall(&form["value"], &zone), expected, "{form} at {minutes}");
        }
    }
}
