//! Cell values as the arrangement reads them: their text, numbers, truth, dates, and the order
//! of their text.

use chrono::{DateTime, NaiveDate, NaiveDateTime};
use serde_json::Value;

pub use kition_table_file::collate::{display, number};

/// Whether a value counts as set: `false`, `0`, `""`, `"false"`, `[]` and nothing do not.
pub fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().is_some_and(|n| n != 0.0),
        Value::String(text) => !text.is_empty() && text != "false",
        Value::Array(items) => !items.is_empty(),
        Value::Object(_) => true,
    }
}

/// Unix milliseconds of a date (`2026-11-28`, a date-time with an offset, or one without, read as
/// UTC).
pub fn parse_time(text: &str) -> Option<i64> {
    let text = text.trim();
    if let Ok(date) = NaiveDate::parse_from_str(text, "%Y-%m-%d") {
        return date.and_hms_opt(0, 0, 0).map(|time| time.and_utc().timestamp_millis());
    }
    if let Ok(time) = DateTime::parse_from_rfc3339(text) {
        return Some(time.timestamp_millis());
    }
    for layout in ["%Y-%m-%dT%H:%M:%S", "%Y-%m-%dT%H:%M", "%Y-%m-%d %H:%M:%S", "%Y-%m-%d %H:%M"] {
        if let Ok(time) = NaiveDateTime::parse_from_str(text, layout) {
            return Some(time.and_utc().timestamp_millis());
        }
    }
    None
}

pub use kition_table_file::collate::{natural_cmp, sort_key};

/// The sort key of a number field's cell that holds a number, or text that reads as one (a text
/// field changed to a number field keeps its texts): it orders by value under [`natural_cmp`]
/// (`-10` before `-1`, `1.25` before `1.3`), after an empty cell and before any other text.
///
/// The key is a control character, then the bits of the number, highest first, as sixteen letters
/// (letters, since runs of digits would compare as numbers). The bits are flipped so that their
/// order is the numbers'.
pub(crate) fn number_key(value: &Value) -> Option<Box<str>> {
    let value = match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
    .filter(|number| number.is_finite())?;
    // `-0` is `0`.
    let bits = (value + 0.0).to_bits();
    let ordered = if bits >> 63 == 1 { !bits } else { bits | 1 << 63 };
    let letters = (0..16).rev().map(|at| char::from(b'a' + (ordered >> (at * 4) & 0xf) as u8));
    Some(std::iter::once('\u{1}').chain(letters).collect::<String>().into_boxed_str())
}

/// Whether two cells hold the same value for grouping: equal JSON, numbers by their value.
pub fn same_value(a: Option<&Value>, b: Option<&Value>) -> bool {
    match (a.unwrap_or(&Value::Null), b.unwrap_or(&Value::Null)) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| same_value(Some(x), Some(y))),
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|((xk, xv), (yk, yv))| xk == yk && same_value(Some(xv), Some(yv)))
        }
        (x, y) => x == y,
    }
}

/// A value as JavaScript's `JSON.stringify` writes it (numbers as `String(n)` writes them), for
/// group ids.
pub fn js_json(value: Option<&Value>) -> String {
    match value.unwrap_or(&Value::Null) {
        Value::Number(n) => n.as_f64().filter(|n| n.is_finite()).map_or_else(|| "null".to_owned(), number),
        Value::Array(items) => format!("[{}]", items.iter().map(|item| js_json(Some(item))).collect::<Vec<_>>().join(",")),
        Value::Object(map) => format!(
            "{{{}}}",
            map.iter().map(|(key, item)| format!("{}:{}", Value::String(key.clone()), js_json(Some(item)))).collect::<Vec<_>>().join(",")
        ),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use serde_json::json;
    use std::cmp::Ordering;

    fn cmp(a: &str, b: &str) -> Ordering {
        natural_cmp(&sort_key(a), &sort_key(b))
    }

    // The same values as web/src/editor/table/lib/tableEditorShared.spec.ts's displayValue tests:
    // link and person refs read as their labels, so filter, sort, search and group see them as text.
    #[test]
    fn a_link_or_a_person_reads_as_its_label() {
        assert_eq!(display(Some(&json!({ "rowKey": "r_1", "display": "Project Alpha" }))), "Project Alpha");
        assert_eq!(display(Some(&json!([{ "rowKey": "r_1", "display": "Alpha" }, { "rowKey": "r_2", "display": "Beta" }]))), "Alpha, Beta");
        assert_eq!(display(Some(&json!({ "rowKey": "r_999" }))), "r_999");
        assert_eq!(display(Some(&json!([{ "id": "u1", "name": "Alice" }, { "id": "u2", "name": "Bob" }]))), "Alice, Bob");
        assert_eq!(display(Some(&json!([]))), "");
    }

    // Ported from tableEditorShared.spec.ts: compareRecordValues (the multi-sort building block).
    #[test]
    fn text_orders_alphabetically_and_numbers_by_value() {
        assert_eq!(cmp("apple", "banana"), Ordering::Less);
        assert_eq!(cmp("banana", "apple"), Ordering::Greater);
        assert_eq!(cmp("apple", "apple"), Ordering::Equal);
        assert_eq!(cmp(&display(Some(&json!(2))), &display(Some(&json!(10)))), Ordering::Less);
        assert_eq!(cmp(&display(Some(&json!(10))), &display(Some(&json!(2)))), Ordering::Greater);
    }

    #[test]
    fn case_is_ignored_and_leading_zeros_do_not_count() {
        assert_eq!(cmp("Apple", "apple"), Ordering::Equal);
        assert_eq!(cmp("item 01", "item 1"), Ordering::Equal);
        assert_eq!(cmp("item 9", "item 10"), Ordering::Less);
        assert_eq!(cmp("", "a"), Ordering::Less);
        assert_eq!(cmp("a1", "ab"), Ordering::Less);
        assert_eq!(cmp("a/", "a1"), Ordering::Less);
        assert_eq!(cmp("a:", "a1"), Ordering::Greater);
    }

    #[test]
    fn the_order_is_total() {
        let texts = ["", "a", "A1", "a01", "a10", "a2", "a/", "a:", "é", "Zeta", "10", "9", "x9y", "x10", "x09z"];
        for a in texts {
            for b in texts {
                assert_eq!(cmp(a, b), cmp(b, a).reverse(), "{a} / {b}");
                for c in texts {
                    if cmp(a, b) != Ordering::Greater && cmp(b, c) != Ordering::Greater {
                        assert_ne!(cmp(a, c), Ordering::Greater, "{a} / {b} / {c}");
                    }
                }
            }
        }
    }

    #[test]
    fn group_ids_write_values_as_javascript_does() {
        assert_eq!(js_json(Some(&json!("Done"))), "\"Done\"");
        assert_eq!(js_json(None), "null");
        assert_eq!(js_json(Some(&json!(3.0))), "3");
        assert_eq!(js_json(Some(&json!(["a", 1.5]))), "[\"a\",1.5]");
        assert!(same_value(Some(&json!(1)), Some(&json!(1.0))));
        assert!(same_value(None, Some(&Value::Null)));
        assert!(!same_value(Some(&json!("1")), Some(&json!(1))));
    }
}
