//! The order of a view's records: each record as a row with its sort keys, compared field by
//! field, ties broken by the table's order.

use std::cmp::Ordering;
use std::sync::Arc;

use kition_table_file::{Field, Record, date_wall, is_date_type};
use kition_time::Zone;
use serde_json::Value;

use crate::filter::NUMBER_TYPES;
use crate::value::{display, finite_number, js_json, natural_cmp, same_value, sort_key};

/// What a row's cell is ordered by.
#[derive(Clone, Debug, PartialEq)]
enum Key {
    /// Its text's sort key, shared with the file's cache of cells.
    Text(Arc<str>),
    /// A number field's value or a date's Unix milliseconds.
    Number(f64),
}

/// The order of two keys of one field: an empty cell, then the numbers by their value, then any
/// other text in its natural order.
fn key_cmp(a: &Key, b: &Key) -> Ordering {
    match (a, b) {
        (Key::Text(a), Key::Text(b)) => natural_cmp(a, b),
        (Key::Number(a), Key::Number(b)) => a.partial_cmp(b).unwrap_or(Ordering::Equal),
        (Key::Text(text), Key::Number(_)) => {
            if text.is_empty() {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        }
        (Key::Number(_), Key::Text(text)) => {
            if text.is_empty() {
                Ordering::Greater
            } else {
                Ordering::Less
            }
        }
    }
}

/// The order of two groups whose values sort alike (`2` and `"2.0"` in a number field, `Apple` and
/// `apple`): by the text they show, then as JSON. So each group's records stay together, whatever
/// the sorts after it say, and two groups that show one text are next to each other.
fn group_cmp(a: &Value, b: &Value) -> Ordering {
    if same_value(Some(a), Some(b)) {
        return Ordering::Equal;
    }
    display(Some(a)).cmp(&display(Some(b))).then_with(|| js_json(Some(a)).cmp(&js_json(Some(b))))
}

/// A shown record as the arrangement keeps it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: i64,
    /// Its position in the table (the order without sorts).
    pub position: i64,
    /// Its sort key for each field of the [`Order`].
    keys: Vec<Key>,
    /// Its values of the fields the view groups by, outermost first.
    pub groups: Vec<Value>,
}

/// The fields records are ordered by (groups first, then sorts), each with whether it runs
/// descending. Two rows equal on every field keep the table's order: position, then id. So the
/// order is total, and placing one row among the others gives what sorting them all gives.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Order {
    fields: Vec<OrderField>,
    /// How many of the fields, from the first, are the view's groups.
    groups: usize,
}

#[derive(Clone, Debug, PartialEq)]
struct OrderField {
    name: String,
    descending: bool,
    kind: OrderKind,
}

#[derive(Clone, Debug, PartialEq)]
enum OrderKind {
    Text,
    Number,
    Date,
}

impl Order {
    /// The order of a view that groups by `groups`, outermost first, and sorts by `sorts`; each
    /// field with whether it runs descending.
    pub fn new(groups: &[(Field, bool)], sorts: &[(Field, bool)]) -> Self {
        let fields = groups.iter().chain(sorts).map(|(field, descending)| OrderField {
            name: field.name.clone(),
            descending: *descending,
            kind: if is_date_type(&field.field_type) {
                OrderKind::Date
            } else if NUMBER_TYPES.contains(&field.field_type.as_str()) {
                OrderKind::Number
            } else {
                OrderKind::Text
            },
        });
        Self { fields: fields.collect(), groups: groups.len() }
    }

    /// The names of the fields it reads.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.fields.iter().map(|field| field.name.as_str())
    }

    /// `record` as a row: its keys and its values of the groups' fields.
    pub fn row(&self, record: &Record) -> Row {
        self.row_keyed(record, |_| None)
    }

    /// [`Order::row`] with the sort keys `known` answers for a field (by its place in the order),
    /// computed from `record` for the fields it does not: the same keys, read from the file's
    /// cache of cells instead of computed again. A number is its own key.
    pub fn row_keyed(&self, record: &Record, known: impl Fn(usize) -> Option<Arc<str>>) -> Row {
        let value = |field: &OrderField| record.values.get(&field.name);
        let key = |(at, field): (usize, &OrderField)| {
            let number = match field.kind {
                OrderKind::Text => None,
                OrderKind::Number => value(field).and_then(finite_number),
                // Compare instants in UTC, keeping days and offset-free times as written.
                OrderKind::Date => value(field).and_then(|v| date_wall(v, &Zone::default())).map(|(ms, _)| ms as f64),
            };
            number.map_or_else(|| Key::Text(known(at).unwrap_or_else(|| Arc::from(sort_key(&display(value(field)))))), Key::Number)
        };
        Row {
            id: record.id,
            position: record.order,
            keys: self.fields.iter().enumerate().map(key).collect(),
            groups: self.fields.iter().take(self.groups).map(|field| value(field).cloned().unwrap_or(Value::Null)).collect(),
        }
    }

    /// The order of two rows.
    pub fn cmp(&self, a: &Row, b: &Row) -> Ordering {
        for (at, (field, (x, y))) in self.fields.iter().zip(a.keys.iter().zip(&b.keys)).enumerate() {
            let order = key_cmp(x, y).then_with(|| match (a.groups.get(at), b.groups.get(at)) {
                (Some(x), Some(y)) => group_cmp(x, y),
                _ => Ordering::Equal,
            });
            let order = if field.descending { order.reverse() } else { order };
            if order != Ordering::Equal {
                return order;
            }
        }
        a.position.cmp(&b.position).then(a.id.cmp(&b.id))
    }
}
