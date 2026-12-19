//! Checks shared by the index tests (plan 2026-12-06-table-no-sqlite, stage 8): what an index
//! applied write by write holds, against references that do not share its incremental path.
//!
//! - [`agrees_with_kdm_state`]: the whole KDM state applied again to a copy of the index changes
//!   nothing ([`index::dump`], line for line): every row, position, value (derived ones included),
//!   link and the field dependency graph are what the KDM state gives, with every id kept.
//! - [`ids_kept`]: an object keeps the id it had, deleted or not, and new objects take the next
//!   ids (plan D7).
//! - [`change_names_what_changed`]: the change a write reports names every table, field list,
//!   view and record whose row differs before and after it.
//! - [`history_follows`]: the record history a write adds is what changed in the records: each
//!   stored cell that changed in a record live before and after (field by field, with the values
//!   before and after), the stored cells of each record it created, and the values of each record
//!   it deleted.

#![allow(dead_code, reason = "each test file uses the checks it needs")]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use kition_kdm::KdmState;
use kition_table_file::index::{self, Index};
use kition_table_file::kdm::model::is_computed;
use kition_table_file::{HistoryEntry, TableChange};
use serde_json::{Map, Value};

fn first_difference(left: &str, right: &str) -> usize {
    left.lines().zip(right.lines()).position(|(a, b)| a != b).unwrap_or(left.lines().count().min(right.lines().count()))
}

/// Fails with the first line where `index` differs from a copy of it the whole `kdm_state` was
/// applied to again ([`Index::apply_all`]).
pub fn agrees_with_kdm_state(index: &Index, kdm_state: &KdmState, context: &str) {
    let mut again = index.clone();
    if let Err(err) = again.apply_all(kdm_state) {
        panic!("{context}: applying the whole KDM state again failed: {err}");
    }
    let indexed = index::dump(index);
    let reapplied = index::dump(&again);
    if indexed != reapplied {
        let at = first_difference(&indexed, &reapplied);
        panic!(
            "{context}: the index differs from the whole KDM state applied again at line {at}\n   index: {:?}\n again: {:?}\n\nindex dump:\n{indexed}\nagain dump:\n{reapplied}",
            indexed.lines().nth(at),
            reapplied.lines().nth(at),
        );
    }
}

/// Every id `before` gave out names the same object in `after`, and `after` gave out no id twice
/// (plan D7: a deleted object keeps its id, a new one takes the next).
pub fn ids_kept(before: &Index, after: &Index, context: &str) {
    for (kind, old, new) in [
        ("table", before.table_ids(), after.table_ids()),
        ("field", before.field_ids(), after.field_ids()),
        ("view", before.view_ids(), after.view_ids()),
        ("record", before.record_ids(), after.record_ids()),
    ] {
        assert!(new.len() >= old.len(), "{context}: {kind} ids went from {} to {}", old.len(), new.len());
        for id in 1..=i64::try_from(old.len()).unwrap_or(i64::MAX) {
            assert_eq!(old.object(id), new.object(id), "{context}: {kind} {id} names another object");
        }
        let mut seen = BTreeSet::new();
        for id in 1..=i64::try_from(new.len()).unwrap_or(i64::MAX) {
            let object = new.object(id).unwrap_or_else(|| panic!("{context}: {kind} {id} names no object"));
            assert!(seen.insert(object.clone()), "{context}: {kind} {object} has two ids");
            assert_eq!(new.id(object), Some(id), "{context}: {kind} {object}");
        }
    }
}

/// The lines of [`index::dump`] about each view: its own line, configuration and columns.
fn view_lines(index: &Index) -> BTreeMap<i64, Vec<String>> {
    let mut lines: BTreeMap<i64, Vec<String>> = BTreeMap::new();
    for line in index::dump(index).lines() {
        if let Some(rest) = line.strip_prefix("view ")
            && let Some(id) = rest.split(' ').next().and_then(|id| id.parse::<i64>().ok())
        {
            lines.entry(id).or_default().push(line.to_owned());
        }
    }
    lines
}

/// The change of a write from `before` to `after` names every table whose row differs, every
/// table whose fields differ (`schema`), every view whose row, configuration or columns differ
/// (but the views of a table deleted or brought back, which its table's report covers),
/// every record whose row differs but for its position (`recordsUpserted`), every record that
/// went (`recordsDeleted`), and every table where the records live on both sides changed their
/// order or positions (`recordsReordered`).
pub fn change_names_what_changed(before: &Index, after: &Index, change: &TableChange, context: &str) {
    let tables: BTreeSet<i64> = before.tables().chain(after.tables()).map(|row| row.id).collect();
    for table in tables {
        if before.table(table) != after.table(table) {
            assert!(change.tables.contains(&table), "{context}: table {table} changed and is not reported: {change:?}");
        }
        let fields = |index: &Index| index.fields(table).cloned().collect::<Vec<_>>();
        if after.table(table).is_some() && fields(before) != fields(after) {
            assert!(
                change.schema.contains(&table) || change.tables.contains(&table),
                "{context}: the fields of table {table} changed and are not reported: {change:?}"
            );
        }
        // The records live on both sides, in order with their positions: a record created is
        // reported upserted, one deleted deleted.
        let records = |index: &Index, other: &Index| {
            index
                .records(table)
                .filter(|row| other.record(row.id).is_some_and(|row| row.table == table))
                .map(|row| (row.id, row.position))
                .collect::<Vec<_>>()
        };
        if after.table(table).is_some() && before.table(table).is_some() && records(before, after) != records(after, before) {
            assert!(
                change.records_reordered.contains(&table) || change.tables.contains(&table),
                "{context}: the order of table {table}'s records changed and is not reported: {change:?}"
            );
        }
    }
    let (old_views, new_views) = (view_lines(before), view_lines(after));
    for view in old_views.keys().chain(new_views.keys()).collect::<BTreeSet<_>>() {
        // The views of a table deleted or brought back go and come with it: the change names the
        // table (as the relational projection reported it, stage 7).
        let table = before.view(*view).or_else(|| after.view(*view)).map(|row| row.table);
        let with_its_table =
            table.is_some_and(|table| change.tables.contains(&table) && (before.table(table).is_none() || after.table(table).is_none()));
        if old_views.get(view) != new_views.get(view) && !with_its_table {
            assert!(change.views.contains(view), "{context}: view {view} changed and is not reported: {change:?}");
        }
    }
    let upserted: BTreeSet<(i64, String)> = change.records_upserted.iter().cloned().collect();
    let deleted: BTreeSet<(i64, String)> = change.records_deleted.iter().cloned().collect();
    let ids: BTreeSet<i64> = before.live_records().chain(after.live_records()).map(|row| row.id).collect();
    for id in ids {
        match (before.record(id), after.record(id)) {
            (Some(old), None) => {
                assert!(
                    deleted.contains(&(old.table, old.key.to_string())) || after.table(old.table).is_none(),
                    "{context}: record {id} went and is not reported: {change:?}"
                );
            }
            (old, Some(new)) => {
                let same = old.is_some_and(|old| {
                    (old.table, &old.key, old.created_at, old.updated_at, &old.created_by, &old.values)
                        == (new.table, &new.key, new.created_at, new.updated_at, &new.created_by, &new.values)
                });
                if !same {
                    assert!(upserted.contains(&(new.table, new.key.to_string())), "{context}: record {id} changed and is not reported: {change:?}");
                }
            }
            (None, None) => {}
        }
    }
}

/// A table's stored fields by id: their names.
fn stored_fields(index: &Index, table: i64) -> HashMap<i64, String> {
    index.fields(table).filter(|row| !is_computed(&row.field.field_type)).map(|row| (row.id(), row.field.name.clone())).collect()
}

fn values_of(text: &str) -> Map<String, Value> {
    serde_json::from_str(text).unwrap_or_default()
}

/// The record history a write added (`added`, oldest first) against what changed from `before`
/// to `after`: every cell entry is one stored cell that changed, with its values before and
/// after; every stored cell that changed in a record live before and after, in a field of the
/// same name and stored type on both sides, has its entry; a creation names a record live after
/// it with its stored cells; a deletion names a record live before it with its values.
pub fn history_follows(before: &Index, after: &Index, added: &[HistoryEntry], context: &str) {
    let mut cells: BTreeSet<(i64, i64)> = BTreeSet::new();
    for entry in added {
        match entry.action.as_str() {
            "update" => {
                let field = entry.field_id.unwrap_or_else(|| panic!("{context}: an update without a field: {entry:?}"));
                cells.insert((entry.record_id, field));
                let name = after.field(field).or_else(|| before.field(field)).map(|row| row.field.name.clone());
                let name = name.unwrap_or_else(|| panic!("{context}: an update of no field: {entry:?}"));
                if let Some(old) = before.record(entry.record_id) {
                    assert_eq!(values_of(&old.values).get(&name).unwrap_or(&Value::Null), &entry.before, "{context}: the value before of {entry:?}");
                }
                if let Some(new) = after.record(entry.record_id) {
                    assert_eq!(values_of(&new.values).get(&name).unwrap_or(&Value::Null), &entry.after, "{context}: the value after of {entry:?}");
                }
            }
            "create" => {
                let new = after.record(entry.record_id);
                if let Some(new) = new {
                    let stored = stored_fields(after, new.table);
                    let values = values_of(&new.values);
                    let expected: Map<String, Value> =
                        stored.values().filter_map(|name| values.get(name).map(|value| (name.clone(), value.clone()))).collect();
                    assert_eq!(entry.after, Value::Object(expected), "{context}: the creation {entry:?}");
                }
                assert!(before.record(entry.record_id).is_none(), "{context}: a creation of a record that was live: {entry:?}");
            }
            "delete" => {
                let old = before.record(entry.record_id).unwrap_or_else(|| panic!("{context}: a deletion of no live record: {entry:?}"));
                assert_eq!(entry.before, Value::Object(values_of(&old.values)), "{context}: the deletion {entry:?}");
            }
            other => panic!("{context}: an entry of action {other}: {entry:?}"),
        }
    }
    let created: BTreeSet<i64> = added.iter().filter(|entry| entry.action == "create").map(|entry| entry.record_id).collect();
    for new in after.live_records() {
        let Some(old) = before.record(new.id) else { continue };
        if old.table != new.table || created.contains(&new.id) {
            continue;
        }
        let (was, now) = (stored_fields(before, old.table), stored_fields(after, new.table));
        let (old_values, new_values) = (values_of(&old.values), values_of(&new.values));
        for (field, name) in &now {
            if was.get(field) != Some(name) {
                continue;
            }
            let (a, b) = (old_values.get(name).unwrap_or(&Value::Null), new_values.get(name).unwrap_or(&Value::Null));
            if a != b {
                assert!(
                    cells.contains(&(new.id, *field)),
                    "{context}: cell {name} of record {} changed ({a} to {b}) and has no history entry",
                    new.id
                );
            }
        }
    }
}
