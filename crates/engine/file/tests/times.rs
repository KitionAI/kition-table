//! The times the file keeps of its objects (`createdAt`, `updatedAt`, `kdm::times`): a local
//! write stamps what it changed, not the lists around it; undo takes the stamp back with the write
//! and redo brings it again; a write that records no undo step keeps redo; and stamping adds no
//! entry to the origin log or to a record's history.

use kition_kdm::{ObjectId, Origin};
use kition_table_file::kdm::times;
use kition_table_file::{CreateOptions, ObjectKind, TableFile, TablePatch, TableSpec, ViewFieldPatch};
use serde_json::{Map, Value, json};

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

/// A time no write of these tests stamps.
const LONG_AGO: &str = "2001-02-03T04:05:06.789Z";

fn file() -> TableFile {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions { title: "Doc".into(), ..CreateOptions::default() }));
    file.set_origin(Origin::person("user:test"));
    file
}

fn object(file: &TableFile, kind: ObjectKind, id: i64) -> ObjectId {
    ObjectId::from_string(file.tool_id(kind, id).unwrap_or_else(|| panic!("no object for {id}")))
}

fn member(file: &TableFile, object: &ObjectId, name: &str) -> Value {
    ok(file.kdm_state().get(object, name))
}

/// Writes `updatedAt` of `object` without stamping anything (a write that brings its own times).
fn set_updated(file: &mut TableFile, object: &ObjectId, value: &str) {
    ok(file.transact_as(&Origin::system("test"), |tx| Ok(tx.set(object, times::UPDATED_AT, json!(value))?)));
}

/// A table "Tasks" with one record; answers the table, its first field's name and the record.
fn tasks(file: &mut TableFile) -> (i64, String, i64) {
    let table = ok(file.create_table(&TableSpec { title: "Tasks".into(), ..TableSpec::default() }));
    let name = ok(file.list_fields(table.id))[0].name.clone();
    let mut values = Map::new();
    values.insert(name.clone(), json!("One"));
    let record = ok(file.create_record(table.id, &values));
    (table.id, name, record.id)
}

#[test]
fn a_write_stamps_what_it_changed_and_not_the_lists_around_it() {
    let mut file = file();
    let (table_id, name, record_id) = tasks(&mut file);
    let table = object(&file, ObjectKind::Table, table_id);
    let record = object(&file, ObjectKind::Record, record_id);
    // A new object's times: `updatedAt` is its `createdAt`; a record's `createdAt` is an ISO 8601
    // time too.
    for id in [&table, file.base_object().unwrap_or_else(|| panic!("no base"))] {
        let created = member(&file, id, times::CREATED_AT);
        assert!(created.as_str().is_some_and(|text| text.ends_with('Z') && times::millis(&created).is_some()), "{created}");
        assert_eq!(member(&file, id, times::UPDATED_AT), created);
    }
    let stored = member(&file, &record, times::CREATED_AT);
    let created = times::millis(&stored).unwrap_or_else(|| panic!("a record has a createdAt: {stored}"));
    assert_eq!(stored, json!(times::text(created)), "a record's createdAt is an ISO 8601 time");
    assert_eq!(member(&file, &record, times::UPDATED_AT), json!(times::text(created)));
    // The API answers the stored times.
    let row = ok(file.get_table(table_id));
    let stored = ok(times::of(file.kdm_state(), &table));
    assert_eq!((row.created_at, row.updated_at), (stored.created_at, stored.updated_at));

    // A record added changes the table's list, not the table.
    set_updated(&mut file, &table, LONG_AGO);
    let mut values = Map::new();
    values.insert(name, json!("Two"));
    ok(file.create_record(table_id, &values));
    assert_eq!(member(&file, &table, times::UPDATED_AT), json!(LONG_AGO));
    assert_eq!(ok(file.get_table(table_id)).updated_at, times::millis(&json!(LONG_AGO)).unwrap_or_default());

    // A table renamed is changed.
    ok(file.update_table(table_id, &TablePatch { title: Some("Work".into()), ..TablePatch::default() }));
    assert_ne!(member(&file, &table, times::UPDATED_AT), json!(LONG_AGO));
    assert_eq!(times::millis(&member(&file, &table, times::CREATED_AT)), Some(row.created_at), "a write keeps createdAt");
}

#[test]
fn undo_takes_the_stamp_back_with_the_write_and_redo_brings_it() {
    let mut file = file();
    let (table_id, name, record_id) = tasks(&mut file);
    let record = object(&file, ObjectKind::Record, record_id);
    set_updated(&mut file, &record, LONG_AGO);
    let mut values = Map::new();
    values.insert(name, json!("Two"));
    ok(file.update_record(table_id, record_id, &values, None));
    let stamped = member(&file, &record, times::UPDATED_AT);
    assert_ne!(stamped, json!(LONG_AGO), "the cell write stamps its record");
    assert_eq!(ok(file.get_record(table_id, record_id)).updated_at, times::millis(&stamped).unwrap_or_default());

    assert!(ok(file.undo()).0);
    assert_eq!(member(&file, &record, times::UPDATED_AT), json!(LONG_AGO), "one undo takes the cell and its time back");
    assert_eq!(ok(file.get_record(table_id, record_id)).updated_at, times::millis(&json!(LONG_AGO)).unwrap_or_default());
    assert!(ok(file.redo()).0);
    assert_eq!(member(&file, &record, times::UPDATED_AT), stamped, "redo brings both again");
    assert!(!file.can_redo());
}

#[test]
fn a_write_that_records_no_step_keeps_redo() {
    let mut file = file();
    let (table_id, _, _) = tasks(&mut file);
    let table = ok(file.get_table(table_id));
    let (view_id, field_id) = (table.views[0].id, table.fields[0].id);
    let view = object(&file, ObjectKind::View, view_id);
    ok(file.update_table(table_id, &TablePatch { title: Some("Work".into()), ..TablePatch::default() }));
    assert!(ok(file.undo()).0);
    assert!(file.can_redo());
    set_updated(&mut file, &view, LONG_AGO);
    // Resizing a column is no undo step; its time is stamped in a `system` change of its own.
    ok(file.upsert_view_field(view_id, field_id, &ViewFieldPatch { width: Some(240), ..ViewFieldPatch::default() }));
    assert_ne!(member(&file, &view, times::UPDATED_AT), json!(LONG_AGO), "the resize stamps its view");
    assert!(file.can_redo(), "the stamp keeps redo");
    assert!(ok(file.redo()).0);
    assert_eq!(ok(file.get_table(table_id)).title, "Work");
}

#[test]
fn stamping_adds_no_origin_log_entry_and_no_record_history() {
    let mut file = file();
    let (table_id, name, record_id) = tasks(&mut file);
    let logged = file.session().origin_log().count();
    let (history, total) = ok(file.list_record_history(table_id, record_id, 100, 0));
    let mut values = Map::new();
    values.insert(name, json!("Two"));
    ok(file.update_record(table_id, record_id, &values, None));
    assert_eq!(file.session().origin_log().count(), logged + 1, "one write, one entry");
    let (after, total_after) = ok(file.list_record_history(table_id, record_id, 100, 0));
    assert_eq!(total_after, total + 1, "{after:?}");
    assert_eq!(after.len(), history.len() + 1);
    let field = ok(file.list_fields(table_id))[0].id;
    assert!(after.iter().any(|entry| entry.field_id == Some(field) && entry.after == json!("Two")), "{after:?}");
    assert!(after.iter().all(|entry| entry.field_id.is_none() || entry.field_id == Some(field)), "{after:?}");
}

#[test]
fn a_time_is_read_only_in_the_stored_form() {
    assert_eq!(times::millis(&json!("2001-02-03T04:05:06.789Z")), Some(981_173_106_789));
    // A number of milliseconds and a text without an offset are no stored time.
    // Nor is a text with a space for the `T`, even with its offset.
    for earlier in [
        json!(981_173_106_789_i64),
        json!("2001-02-03 04:05:06"),
        json!("2001-02-03"),
        json!("2026-10-09 11:57:06.334767+08:00"),
        json!("0001-01-01 00:00:00+00:00"),
    ] {
        assert_eq!(times::millis(&earlier), None, "{earlier}");
    }
}
