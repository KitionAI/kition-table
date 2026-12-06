//! Cells kept between reads: a record's cells are parsed from its JSON text (`values`) the first
//! time a read names their field, with each one's sort key ([`crate::collate::sort_key`] of its
//! [`crate::collate::display`] text), and kept until a write changes the record (every change of a
//! record row goes through the index's `record_mut`, `put_record` or `take_record`, which forget
//! its cells). Sorting a view again, unchanged or after one cell's edit, then parses nothing or
//! one record.

use std::collections::HashMap;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::Index;
use super::rows::RecordRow;
use crate::collate::{display, sort_key};

/// One cell of a record as a read answers it.
#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    /// The value the record holds under the field's name (`null` when it holds `null`); `None`
    /// when it holds none.
    pub value: Option<Value>,
    /// Its sort key: the empty key for no value.
    pub key: Arc<str>,
}

impl Cell {
    fn of(value: Option<&Value>) -> Self {
        Self { key: Arc::from(sort_key(&display(value))), value: value.cloned() }
    }
}

/// The cells read so far, by field name, then record id.
#[derive(Debug, Clone, Default)]
pub(super) struct CellCache {
    columns: HashMap<String, HashMap<i64, Cell>>,
}

impl CellCache {
    /// Forgets every cell of a record.
    pub(super) fn forget(&mut self, record: i64) {
        for column in self.columns.values_mut() {
            column.remove(&record);
        }
    }
}

impl Index {
    /// The live records of `table` in order that `keep` takes (handed each record's values as the
    /// JSON text the index holds; the records it refuses are not parsed), each with its cells of
    /// the fields `names`, in that order. A cell is parsed once and kept until a write changes
    /// its record.
    pub fn record_cells(&self, table: i64, names: &[String], mut keep: Option<&mut dyn FnMut(&str) -> bool>) -> Vec<(&RecordRow, Vec<Cell>)> {
        let mut cache = self.cells.borrow_mut();
        for name in names {
            if !cache.columns.contains_key(name) {
                cache.columns.insert(name.clone(), HashMap::new());
            }
        }
        let mut out = Vec::new();
        for record in self.records(table) {
            if let Some(keep) = keep.as_mut()
                && !keep(&record.values)
            {
                continue;
            }
            let known = names.iter().all(|name| cache.columns.get(name).is_some_and(|column| column.contains_key(&record.id)));
            if !known {
                let parsed: Map<String, Value> = serde_json::from_str(&record.values).unwrap_or_default();
                for name in names {
                    if let Some(column) = cache.columns.get_mut(name) {
                        column.entry(record.id).or_insert_with(|| Cell::of(parsed.get(name)));
                    }
                }
            }
            let cells = names
                .iter()
                .map(|name| cache.columns.get(name).and_then(|column| column.get(&record.id)).cloned().unwrap_or_else(|| Cell::of(None)))
                .collect();
            out.push((record, cells));
        }
        out
    }
}
