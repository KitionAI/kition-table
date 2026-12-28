//! The order of cell texts: a cell's text ([`display`]), its sort key ([`sort_key`]) and the
//! natural order of sort keys ([`natural_cmp`]). The arrangement (`kition-table-arrange`) orders a
//! view's records by them, and the index keeps each cell's key between reads
//! ([`crate::index::Index::record_cells`]).

use std::cmp::Ordering;

use serde_json::Value;

/// A cell's text: a link's or a person's label, a list joined with `, `, a number as JavaScript
/// writes it, nothing for an empty cell. Search, sorts and group labels read this text.
pub fn display(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.as_f64().map_or_else(|| number.to_string(), self::number),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(Value::Array(items)) => items.iter().map(|item| display(Some(item))).filter(|text| !text.is_empty()).collect::<Vec<_>>().join(", "),
        Some(Value::Object(map)) => ["name", "title", "display", "url", "href", "rowKey"]
            .iter()
            .find_map(|key| map.get(*key).and_then(Value::as_str).filter(|text| !text.is_empty()))
            .unwrap_or_default()
            .to_owned(),
    }
}

/// A number as JavaScript writes it (`String(n)`): integers without a fraction, others in their
/// shortest form.
pub fn number(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e15 {
        format!("{}", value as i64)
    } else {
        let text = format!("{value}");
        text.strip_suffix(".0").map_or(text.clone(), str::to_owned)
    }
}

/// A text as [`natural_cmp`] orders it: every character lower-cased, once, so a sort of 100,000
/// records compares keys instead of lower-casing them at every comparison.
pub fn sort_key(text: &str) -> Box<str> {
    text.chars().flat_map(char::to_lowercase).collect::<String>().into_boxed_str()
}

/// The order of two [`sort_key`]s: runs of ASCII digits compare as the numbers they write
/// (`2` before `10`, `01` the same as `1`), every other character by its code point. A total
/// order: a run of digits sits where the digits sit among the characters (after `/`, before `:`).
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut i, mut j) = (0, 0);
    loop {
        match (a.get(i), b.get(j)) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let start = (i, j);
                while a.get(i).is_some_and(u8::is_ascii_digit) {
                    i += 1;
                }
                while b.get(j).is_some_and(u8::is_ascii_digit) {
                    j += 1;
                }
                let trim = |digits: &[u8]| -> usize { digits.iter().take_while(|digit| **digit == b'0').count() };
                let (left, right) = (&a[start.0..i], &b[start.1..j]);
                let (left, right) = (&left[trim(left)..], &right[trim(right)..]);
                let order = left.len().cmp(&right.len()).then_with(|| left.cmp(right));
                if order != Ordering::Equal {
                    return order;
                }
            }
            (Some(_), Some(_)) => {
                // UTF-8 keeps the order of code points, byte by byte; a digit byte is never part of
                // another character.
                let order = a[i].cmp(&b[j]);
                if order != Ordering::Equal {
                    return order;
                }
                i += 1;
                j += 1;
            }
        }
    }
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
