//! A blank table a person creates starts with `BLANK_TABLE_RECORDS` (10) empty records to type
//! into: the person's new document (`create_blank`, the page module's `createBlankDocument`, Kition
//! Desktop's New table) and the editor's Add table, Blank table (`table.add` with `blank`), which
//! one undo takes back whole. The plain `create` (the headless `new`, agents, scripts) and a table
//! made by command start with none. A file imported into a blank table, still in the default
//! shape, replaces those records instead of following them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use base64::Engine as _;
use kition_kit::KitDocument;
use kition_table_api::tables::BLANK_TABLE_RECORDS;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

fn call(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|err| panic!("{command} {params}: {err}"))["result"].clone()
}

fn records(doc: &mut TableDocument, table: i64) -> Vec<Value> {
    call(doc, "record.list", json!({ "tableId": table, "limit": 1000 }))["items"].as_array().unwrap().clone()
}

/// Whether every value of `record` is empty (none set, or null).
fn empty(record: &Value) -> bool {
    record["values"].as_object().is_none_or(|values| values.values().all(Value::is_null))
}

fn tables(doc: &mut TableDocument) -> Vec<i64> {
    call(doc, "table.list", json!({}))["items"].as_array().unwrap().iter().map(|table| table["id"].as_i64().unwrap()).collect()
}

/// Each field's title, type and whether it is required.
fn shape(doc: &mut TableDocument, table: i64) -> Vec<(String, String, bool)> {
    let fields = call(doc, "field.list", json!({ "tableId": table }))["items"].as_array().unwrap().clone();
    fields
        .iter()
        .map(|field| (field["title"].as_str().unwrap().to_owned(), field["type"].as_str().unwrap().to_owned(), field["required"].as_bool().unwrap()))
        .collect()
}

/// The fields the editor's Add table, Blank table sends (`BLANK_TABLE_FIELDS`,
/// web/src/templates/addTemplate.ts).
fn editor_blank_fields() -> Value {
    json!([
        { "title": "Title", "type": "text", "primary": true, "required": false },
        { "title": "Status", "type": "single_select", "required": false, "options": { "choices": ["Not started", "In progress", "Done"] } },
        { "title": "Notes", "type": "long_text", "required": false },
    ])
}

#[test]
fn a_persons_new_document_starts_with_ten_empty_records() {
    assert_eq!(BLANK_TABLE_RECORDS, 10);
    let mut doc = TableDocument::create_blank("Untitled table.ktable").unwrap();
    let table = tables(&mut doc)[0];
    let rows = records(&mut doc, table);
    assert_eq!(rows.len(), BLANK_TABLE_RECORDS);
    assert!(rows.iter().all(empty), "{rows:?}");
    // Real records: each its own id and row key, in the order they were created.
    let ids: Vec<i64> = rows.iter().map(|row| row["id"].as_i64().unwrap()).collect();
    assert!(ids.windows(2).all(|pair| pair[0] < pair[1]), "{ids:?}");
    let keys: std::collections::BTreeSet<&str> = rows.iter().map(|row| row["row_key"].as_str().unwrap()).collect();
    assert_eq!(keys.len(), BLANK_TABLE_RECORDS);
    // The starter table's fields, none required, so its empty records check clean (also after a
    // save); the document is saved and the person's Undo has nothing to take back.
    let expected: Vec<(String, String, bool)> = [("Title", "text"), ("Status", "single_select"), ("Notes", "long_text")]
        .iter()
        .map(|(title, kind)| ((*title).to_owned(), (*kind).to_owned(), false))
        .collect();
    assert_eq!(shape(&mut doc, table), expected);
    assert!(!doc.dirty());
    assert!(!doc.can_undo());
    assert!(doc.check().is_empty(), "{:?}", doc.check());
    let reopened = TableDocument::open("Untitled table.ktable", &doc.saved_bytes().unwrap()).unwrap();
    assert!(reopened.check().is_empty(), "{:?}", reopened.check());
}

#[test]
fn the_plain_new_document_has_its_starter_table_without_records() {
    let mut doc = TableDocument::create("Untitled table.ktable", 640, 420).unwrap();
    let table = tables(&mut doc)[0];
    assert!(records(&mut doc, table).is_empty());
    assert_eq!(shape(&mut doc, table)[0], ("Title".to_owned(), "text".to_owned(), true));
}

#[test]
fn a_table_made_by_command_starts_with_no_records() {
    let mut doc = TableDocument::create("Table.ktable", 0, 0).unwrap();
    let plain = call(&mut doc, "table.add", json!({ "title": "People" }))["id"].as_i64().unwrap();
    assert!(records(&mut doc, plain).is_empty());
    let shaped = call(&mut doc, "table.add", json!({ "title": "Tasks", "fields": [{ "title": "Name", "type": "text", "primary": true }] }))["id"]
        .as_i64()
        .unwrap();
    assert!(records(&mut doc, shaped).is_empty());
}

#[test]
fn a_blank_table_from_the_editor_starts_with_ten_empty_records_in_one_step() {
    let mut doc = TableDocument::create("Table.ktable", 0, 0).unwrap();
    let before = tables(&mut doc);
    let params = json!({ "title": "Table 2", "fields": editor_blank_fields(), "views": [{ "title": "Grid view", "type": "grid" }], "blank": true });
    let blank = call(&mut doc, "table.add", params)["id"].as_i64().unwrap();
    let rows = records(&mut doc, blank);
    assert_eq!(rows.len(), BLANK_TABLE_RECORDS);
    assert!(rows.iter().all(empty), "{rows:?}");
    assert!(doc.check().is_empty(), "{:?}", doc.check());
    // One undo takes the table and its records back.
    let (done, _) = doc.undo().unwrap();
    assert!(done);
    assert_eq!(tables(&mut doc), before);
}

/// Imports two rows into `table`, a blank table in the default shape (`schema_mode: auto`).
fn import_replaces_the_empty_records(doc: &mut TableDocument, table: i64) {
    assert_eq!(records(doc, table).len(), BLANK_TABLE_RECORDS);
    let content = base64::engine::general_purpose::STANDARD.encode("Name,Points\nAda,10\nGrace,12\n");
    let answer = call(
        doc,
        "file.runImport",
        json!({ "fileName": "people.csv", "content": content, "write_mode": "append", "schema_mode": "auto", "target": { "kind": "existing_table", "table_id": table } }),
    );
    assert_eq!(answer["rows_created"], json!(2), "{answer}");
    // The default shape was recognised: its fields were retitled to the file's columns.
    assert_eq!(answer["fields_updated"], json!(2), "{answer}");
    let rows = records(doc, table);
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert!(rows.iter().all(|row| !empty(row)), "{rows:?}");
}

#[test]
fn an_import_into_a_blank_table_replaces_its_empty_records() {
    let mut doc = TableDocument::create_blank("Table.ktable").unwrap();
    let table = tables(&mut doc)[0];
    import_replaces_the_empty_records(&mut doc, table);
    let mut doc = TableDocument::create("Table.ktable", 0, 0).unwrap();
    let table = call(&mut doc, "table.add", json!({ "title": "Table 2", "fields": editor_blank_fields(), "blank": true }))["id"].as_i64().unwrap();
    import_replaces_the_empty_records(&mut doc, table);
}
