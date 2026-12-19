//! Documents held in memory: `create_in_memory` makes a new one, `content_bytes` answers its
//! `.ktable` file, and `open_bytes` reads that file back, edits included.

use kition_kdm::Origin;
use kition_table_file::{CreateOptions, FieldSpec, TableFile, TableSpec};
use serde_json::{Map, Value, json};

fn ok<T, E: std::fmt::Display>(result: Result<T, E>) -> T {
    result.unwrap_or_else(|err| panic!("unexpected error: {err}"))
}

fn values(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// A table "Tasks" (Title, Status) with `rows` records; answers the table id and the two
/// fields' names.
fn tasks(file: &mut TableFile, rows: usize) -> (i64, String, String) {
    let field = |title: &str, primary: bool| FieldSpec { title: title.into(), field_type: "text".into(), primary, ..FieldSpec::default() };
    let table = ok(file.create_table(&TableSpec {
        title: "Tasks".into(),
        fields: vec![field("Title", true), field("Status", false)],
        ..TableSpec::default()
    }));
    let title = table.fields[0].name.clone();
    let status = table.fields[1].name.clone();
    let batch: Vec<Map<String, Value>> = (0..rows).map(|index| values(json!({ &title: format!("Task {index}"), &status: "open" }))).collect();
    ok(file.create_records(table.id, &batch));
    (table.id, title, status)
}

/// Every record's values of the table, in order.
fn rows(file: &TableFile, table_id: i64) -> Vec<Map<String, Value>> {
    ok(file.list_records(table_id)).into_iter().map(|record| record.values).collect()
}

#[test]
fn a_saved_file_opens_in_memory_and_its_edits_open_again() {
    let mut file = ok(TableFile::create_in_memory(&CreateOptions::default()));
    let (table_id, title, status) = tasks(&mut file, 50);
    let doc_id = file.kdm_state().doc_id();
    let before = rows(&file, table_id);
    let on_disk = ok(file.content_bytes());

    let mut memory = ok(TableFile::open_bytes(&on_disk));
    memory.set_origin(Origin::person("user:test"));
    assert_eq!(memory.read_only(), None);
    assert_eq!(memory.kdm_state().doc_id(), doc_id);
    assert_eq!(rows(&memory, table_id), before);

    // Edit in memory: a new record, a changed one, and an undone change.
    ok(memory.create_record(table_id, &values(json!({ &title: "Added", &status: "new" }))));
    let first = ok(memory.list_records(table_id)).remove(0);
    ok(memory.update_record(table_id, first.id, &values(json!({ &status: "done" })), None));
    ok(memory.create_record(table_id, &values(json!({ &title: "Undone" }))));
    let (undone, _) = ok(memory.undo());
    assert!(undone);
    let edited = rows(&memory, table_id);
    assert_eq!(edited.len(), 51);
    assert_eq!(edited[0].get(&status), Some(&json!("done")));
    assert!(edited.iter().any(|row| row.get(&title) == Some(&json!("Added"))));
    assert!(!edited.iter().any(|row| row.get(&title) == Some(&json!("Undone"))));

    // The first file's bytes are untouched; the saved bytes open with the edits, writable.
    assert_eq!(ok(file.content_bytes()), on_disk);
    let saved = ok(memory.content_bytes());
    let mut native = ok(TableFile::open_bytes(&saved));
    assert_eq!(native.read_only(), None);
    assert_eq!(native.kdm_state().doc_id(), doc_id);
    assert_eq!(rows(&native, table_id), edited);
    ok(native.create_record(table_id, &values(json!({ &title: "Native" }))));
    assert_eq!(ok(native.count_records(table_id)), 52);

    // And saved and opened once more.
    let again = ok(TableFile::open_bytes(&ok(native.content_bytes())));
    assert_eq!(ok(again.count_records(table_id)), 52);
}

#[test]
fn a_document_created_in_memory_saves_as_a_ktable_file() {
    let mut memory = ok(TableFile::create_in_memory(&CreateOptions { title: "Plan".into(), ..CreateOptions::default() }));
    let (table_id, _, _) = tasks(&mut memory, 3);
    let info = ok(memory.info());
    let tables = ok(memory.list_tables());

    let bytes = ok(memory.content_bytes());
    assert!(kition_table_file::container::sniff(&bytes), "a Kition document file");
    let native = ok(TableFile::open_bytes(&bytes));
    assert_eq!(native.read_only(), None);
    assert_eq!(ok(native.info()).document_id, info.document_id);
    assert_eq!(ok(native.info()).title, "Plan");
    assert_eq!(ok(native.list_tables()), tables);
    assert_eq!(rows(&native, table_id), rows(&memory, table_id));
    assert_eq!(native.kdm_state().doc_id(), memory.kdm_state().doc_id());
}

#[test]
fn bytes_that_are_no_ktable_file_are_refused() {
    assert!(TableFile::open_bytes(&[]).is_err());
    assert!(TableFile::open_bytes(b"not a database at all, just text").is_err());
}
