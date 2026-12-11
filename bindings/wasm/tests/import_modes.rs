//! `file.import {path, table, writeMode}` into a table that already holds records: `append` adds
//! the file's rows and changes none of the table's fields or records (also in a table still in
//! the starter shape, whose fields only `replace` may change); `replace` deletes the records first.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_kit::host::set_root;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

/// The first table as an agent reads it: its id, its fields (each whole) and its records.
fn table(doc: &TableDocument) -> (Value, Vec<Value>, Vec<Value>) {
    let table = doc.inspect().unwrap()["tables"][0].clone();
    (table["id"].clone(), table["fields"].as_array().unwrap().clone(), table["records"]["records"].as_array().unwrap().clone())
}

/// A new document's starter table (Title, Status, Notes) with two records, or (`own`) the same
/// table after a person changed its fields, so it is no longer in the starter shape.
fn document(own: bool) -> TableDocument {
    let mut doc = TableDocument::create("Team.ktable", 640, 420).unwrap();
    if own {
        doc.execute("field.add", json!({ "tableId": 1, "title": "Points", "kind": "number" })).unwrap();
    }
    for (title, status, notes) in [("Ada", "To do", "First"), ("Grace", "Done", "Second")] {
        doc.execute("record.add", json!({ "tableId": 1, "values": { "title": title, "status": status, "notes": notes } })).unwrap();
    }
    doc
}

#[test]
fn an_append_keeps_every_record_and_field_and_only_replace_changes_them() {
    let dir = std::env::temp_dir().join(format!("kition-table-import-modes-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("More.csv"), "Title,Owner\nLin,Kim\n").unwrap();
    set_root(Some(dir.clone()));
    for own in [false, true] {
        // append: every field and record as it was, the file's rows after them, a new field for
        // the column no field has.
        let mut doc = document(own);
        let (id, fields, records) = table(&doc);
        doc.execute("file.import", json!({ "path": "More.csv", "table": id, "writeMode": "append" })).unwrap();
        let (_, fields_after, records_after) = table(&doc);
        assert_eq!(fields_after[..fields.len()], fields[..], "own {own}: the table's fields stay as they were");
        assert_eq!(fields_after.len(), fields.len() + 1, "own {own}: {fields_after:?}");
        assert_eq!(fields_after.last().unwrap()["title"], "Owner");
        assert_eq!(records_after[..records.len()], records[..], "own {own}: the table's records stay as they were");
        assert_eq!(records_after.len(), records.len() + 1, "own {own}: {records_after:?}");
        assert!(records_after.last().unwrap()["values"].as_object().unwrap().values().any(|value| value == "Lin"), "{records_after:?}");

        // writeMode left out is append.
        let mut doc = document(own);
        let (id, fields, records) = table(&doc);
        doc.execute("file.import", json!({ "path": "More.csv", "table": id })).unwrap();
        let (_, fields_after, records_after) = table(&doc);
        assert_eq!(fields_after[..fields.len()], fields[..], "own {own}");
        assert_eq!(records_after[..records.len()], records[..], "own {own}");

        // replace: the records go; the fields stay unless the table is in the starter shape.
        let mut doc = document(own);
        let (id, fields, _) = table(&doc);
        doc.execute("file.import", json!({ "path": "More.csv", "table": id, "writeMode": "replace" })).unwrap();
        let (_, fields_after, records_after) = table(&doc);
        assert_eq!(records_after.len(), 1, "own {own}: {records_after:?}");
        if own {
            assert_eq!(fields_after[..fields.len()], fields[..], "a table out of the starter shape keeps its fields");
        } else {
            let titles: Vec<&str> = fields_after.iter().map(|field| field["title"].as_str().unwrap()).collect();
            assert_eq!(titles, ["Title", "Owner"], "the starter table takes the file's columns");
        }
    }
    set_root(None);
    let _ = std::fs::remove_dir_all(dir);
}
