//! An import is one undo step of whoever runs it, however many writes it takes and whatever it deletes
//! or changes on the way (case regressions/issue-import-undo).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use base64::Engine as _;
use kition_kit::KitDocument;
use kition_kit::host::set_root;
use kition_table_kit::{Origin, TableDocument};
use serde_json::{Value, json};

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

/// The document as a person sees it: each table's id and title, its fields (id, title, kind, options) and its
/// records (id, values), in order.
fn shown(doc: &TableDocument) -> Value {
    let list = |value: &Value| value.as_array().unwrap().clone();
    let tables = list(&doc.inspect().unwrap()["tables"]).into_iter().map(|table| {
        let fields: Vec<Value> =
            list(&table["fields"]).iter().map(|field| json!([field["id"], field["title"], field["kind"], field["options"]])).collect();
        let records: Vec<Value> = list(&table["records"]["records"]).iter().map(|record| json!([record["id"], record["values"]])).collect();
        json!({ "id": table["id"], "title": table["title"], "fields": fields, "records": records })
    });
    Value::Array(tables.collect())
}

/// An import into a table that holds records deletes them (`replace`), changes them (`upsert`) or
/// changes its fields (the starter shape): one Undo brings everything back as it was, one Redo puts
/// the import back, and undone back to the saved state the document is saved (case
/// regressions/issue-import-undo).
#[test]
fn one_undo_takes_back_the_whole_import_and_one_redo_puts_it_back() {
    let content = base64::engine::general_purpose::STANDARD.encode("Title,Owner\nAda,Kim\nLin,Kim\n");
    let existing = json!({ "kind": "existingTable", "tableId": 1 });
    for (own, what, target, write_mode) in [
        (true, "a new table", json!({ "kind": "newTable", "tableTitle": "More" }), "append"),
        (true, "append", existing.clone(), "append"),
        (true, "replace", existing.clone(), "replace"),
        (true, "upsert", existing.clone(), "upsert"),
        (false, "replace in the starter shape, which takes the file's columns", existing.clone(), "replace"),
    ] {
        let bytes = document(own).saved_bytes().unwrap();
        let mut doc = TableDocument::open("Team.ktable", &bytes).unwrap();
        let before = shown(&doc);
        assert!(!doc.can_undo() && !doc.dirty());
        let params = json!({
            "fileName": "More.csv", "content": content, "target": target, "writeMode": write_mode, "schemaMode": "auto", "uniqueBy": ["Title"],
        });
        let answer = doc.execute("file.runImport", params).unwrap_or_else(|error| panic!("{what}: {error}"));
        assert_eq!(answer["change"]["origin"], "person:kit", "{what}: the import is the edit of whoever runs it");
        let after = shown(&doc);
        assert!(after != before && doc.can_undo() && doc.dirty(), "{what}");
        assert!(doc.undo().unwrap().0, "{what}: nothing to undo");
        assert_eq!(shown(&doc), before, "{what}: undone");
        assert!(!doc.can_undo(), "{what}: the import is one step");
        assert!(!doc.dirty(), "{what}: back at the saved state");
        assert!(doc.redo().unwrap().0, "{what}: nothing to redo");
        assert_eq!(shown(&doc), after, "{what}: put back");
    }
}

/// An import of the CSV text into the first table under the fields it has (`schemaMode: "preserve"`).
fn import(doc: &mut TableDocument, content: &str, write_mode: &str) -> Result<Value, String> {
    let params = json!({
        "fileName": "More.csv", "content": base64::engine::general_purpose::STANDARD.encode(content),
        "target": { "kind": "existingTable", "tableId": 1 }, "writeMode": write_mode, "schemaMode": "preserve",
    });
    doc.execute("file.runImport", params)
}

/// The editor appends under the table's own fields: in a table whose fields are still a new
/// document's, where the engine left to choose takes the file's columns, the records stay through the
/// import, its undo and its redo.
#[test]
fn an_append_to_a_new_documents_fields_keeps_the_records() {
    let mut doc = document(false);
    let before = shown(&doc);
    // A record's values are keyed by the field's id; the title is the table's first field.
    let titles = |doc: &TableDocument| -> Vec<Value> {
        let table = shown(doc)[0].clone();
        let title = table["fields"][0][0].as_str().unwrap();
        table["records"].as_array().unwrap().iter().map(|record| record[1][title].clone()).collect()
    };
    assert_eq!(titles(&doc), ["Ada", "Grace"]);
    import(&mut doc, "Title,Notes\nLin,Third\nMae,Fourth\n", "append").unwrap();
    let after = shown(&doc);
    assert_eq!(titles(&doc), ["Ada", "Grace", "Lin", "Mae"]);
    assert!(doc.undo().unwrap().0);
    assert_eq!(shown(&doc), before);
    assert!(doc.redo().unwrap().0);
    assert_eq!(shown(&doc), after);
}

/// An import that fails halfway (it makes the field `Extra`, then its rows lack the required `Title`)
/// leaves the import before it undoable: the records that one replaced come back.
#[test]
fn a_failed_import_keeps_the_import_before_it_undoable() {
    let mut doc = document(false);
    let before = shown(&doc);
    import(&mut doc, "Title,Notes\nLin,Third\n", "replace").unwrap();
    let replaced = shown(&doc);
    assert_eq!(replaced[0]["records"].as_array().unwrap().len(), 1);
    assert!(import(&mut doc, "Extra,Notes\na,b\n", "append").is_err());
    assert_eq!(shown(&doc), replaced, "the failed import left nothing");
    assert!(doc.undo().unwrap().0);
    assert_eq!(shown(&doc), before, "the records it replaced are back");
    assert!(doc.redo().unwrap().0);
    assert_eq!(shown(&doc), replaced);
}

/// An agent's `edit.undo` takes back its own import, which is no step of the person's; a person's
/// later edit stays (case regressions/issue-import-undo).
#[test]
fn an_agents_import_is_the_agents_step() {
    let dir = std::env::temp_dir().join(format!("kition-table-import-undo-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.csv"), "Title,Owner\nLin,Kim\n").unwrap();
    set_root(Some(dir.clone()));
    let agent = Origin::agent("ada");
    let mut doc = document(true);
    let before = shown(&doc);
    let table = doc.inspect().unwrap()["tables"][0]["id"].clone();
    doc.execute_as("file.import", json!({ "path": "a.csv" }), &agent).unwrap();
    assert_eq!(shown(&doc).as_array().unwrap().len(), 2, "a table more");
    let undo = |doc: &mut TableDocument| doc.execute_as("edit.undo", json!({}), &agent).unwrap()["done"].clone();
    assert_eq!(undo(&mut doc), json!(true));
    assert_eq!(shown(&doc), before);
    assert_eq!(undo(&mut doc), json!(false), "the import was its only step: the records are the person's");

    doc.execute_as("file.import", json!({ "path": "a.csv", "table": table, "writeMode": "replace" }), &agent).unwrap();
    doc.execute("table.add", json!({ "title": "Mine" })).unwrap();
    assert_eq!(undo(&mut doc), json!(true));
    let now = shown(&doc);
    assert_eq!(now[0], before[0], "the replaced records are back");
    assert_eq!(now[1]["title"], "Mine", "and the person's later table stays");
    set_root(None);
    let _ = std::fs::remove_dir_all(dir);
}
