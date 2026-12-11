//! The commands every kit answers with the same id and parameters (KitCommon 1.0, section 3) that
//! the table file adds: `file.inspect` reads the whole file, `file.properties` its facts (and no
//! metadata to change), `file.import` a CSV, TSV or XLSX file the host lends as a new table, and
//! `file.render` takes a table by its id, never by its position. Only the import changes the
//! document, as one undo step.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_kit::host::{HandleTable, set_handles, set_root};
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

/// A document of two tables, the first with two records.
fn two_tables() -> TableDocument {
    let mut doc = TableDocument::create("Team.ktable", 640, 420).unwrap();
    let first = doc.execute("file.get", json!({})).unwrap()["result"]["tables"][0].clone();
    let table = first["id"].as_i64().unwrap();
    let primary = first["fields"][0]["name"].as_str().unwrap().to_owned();
    for name in ["Ada", "Grace"] {
        doc.execute("record.add", json!({ "tableId": table, "values": { primary.clone(): name } })).unwrap();
    }
    doc.execute("table.add", json!({ "title": "Places" })).unwrap();
    doc.mark_saved();
    doc
}

fn fact<'a>(answer: &'a Value, label: &str) -> &'a str {
    answer["facts"].as_array().unwrap().iter().find(|fact| fact["label"] == label).unwrap_or_else(|| panic!("no fact {label}: {answer}"))["value"]
        .as_str()
        .unwrap()
}

#[test]
fn properties_answer_the_facts_and_no_metadata() {
    let mut doc = two_tables();
    let saved = doc.saved_bytes().unwrap();
    let answer = doc.execute("file.properties", json!({})).unwrap();
    assert_eq!((fact(&answer, "Tables"), fact(&answer, "Records"), fact(&answer, "Dashboards")), ("2", "2", "0"), "{answer}");
    assert!(fact(&answer, "Fields").parse::<usize>().unwrap() >= 2 && fact(&answer, "Views").parse::<usize>().unwrap() >= 2, "{answer}");
    assert_eq!(answer["metadata"], json!({}));
    assert_eq!(doc.execute("file.properties", json!({ "set": {} })).unwrap(), answer, "nothing to set");
    let error = doc.execute("file.properties", json!({ "set": { "title": "Other" } })).unwrap_err();
    assert!(error.contains("title"), "{error}");
    let command = doc.commands().into_iter().find(|command| command.id == "file.properties").unwrap();
    assert!(!command.mutates);
    assert_eq!((doc.dirty(), doc.saved_bytes().unwrap()), (false, saved));
}

#[test]
fn inspect_reads_the_whole_file() {
    let mut doc = two_tables();
    let answer = doc.execute("file.inspect", json!({})).unwrap();
    let titles: Vec<&str> = answer["tables"].as_array().unwrap().iter().map(|table| table["title"].as_str().unwrap()).collect();
    assert_eq!(titles.len(), 2);
    assert_eq!(titles[1], "Places");
    assert_eq!(answer["tables"][0]["recordCount"], 2);
    assert_eq!(answer, doc.inspect().unwrap(), "what the kit's inspect answers");
    assert!(!doc.dirty());
}

#[test]
fn render_takes_a_table_by_its_id_and_never_by_its_position() {
    let mut doc = two_tables();
    let places = doc.execute("file.get", json!({})).unwrap()["result"]["tables"][1]["toolId"].clone();
    let places = json!(format!("table:{}", places.as_str().unwrap()));
    let second = doc.execute("file.render", json!({ "target": { "objectId": places }, "maxSize": 200 })).unwrap();
    assert_eq!(second["table"], places);
    // A table's place among the tables names no table (one way per thing, decision P6).
    let error = doc.execute("file.render", json!({ "target": { "slide": 2 } })).unwrap_err();
    assert!(error.contains("`target.slide` is not taken") && error.contains("objectId"), "{error}");
    let error = doc.execute("file.render", json!({ "slide": 1 })).unwrap_err();
    assert!(error.contains("slide"), "the part is in target: {error}");
}

#[test]
fn import_brings_a_lent_file_in_as_a_new_table_in_one_step() {
    let dir = std::env::temp_dir().join(format!("kition-table-import-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("People.csv"), "Name,Points\nAda,10\nGrace,12\n").unwrap();
    std::fs::write(dir.join("notes.txt"), "Name\nAda\n").unwrap();

    // A granted file, by its handle (the editor's File ▸ Import…): the bytes say it is CSV.
    set_handles(Some(Box::new(HandleTable::default().grant("fh_1", dir.join("People.csv")))));
    let mut doc = two_tables();
    // `file.import {path}` alone (decision P4): a granted file names nothing, so the new table
    // takes the default title; table.set renames it.
    let answer = doc.execute("file.import", json!({ "path": "fh_1" })).unwrap();
    assert!(answer["result"]["tableId"].is_i64(), "{answer}");
    let tables = doc.execute("file.get", json!({})).unwrap()["result"]["tables"].clone();
    let people = tables.as_array().unwrap().iter().find(|table| table["title"] == "Imported table").unwrap_or_else(|| panic!("{tables}"));
    let records = doc.execute("record.list", json!({ "tableId": people["id"] })).unwrap()["result"].to_string();
    assert!(records.contains("Ada") && records.contains("Grace"), "{records}");
    assert!(doc.dirty());
    doc.execute("edit.undo", json!({})).unwrap();
    assert_eq!(doc.execute("file.get", json!({})).unwrap()["result"]["tables"].as_array().unwrap().len(), 2, "one undo step");
    set_handles(None);

    // A lent path (a headless host): its name gives the format and the title.
    set_root(Some(dir.clone()));
    let mut doc = two_tables();
    doc.execute("file.import", json!({ "path": "People.csv" })).unwrap();
    assert!(doc.execute("file.get", json!({})).unwrap()["result"]["tables"].to_string().contains("People"));
    let error = doc.execute("file.import", json!({ "path": "notes.txt" })).unwrap_err();
    assert!(error.contains("csv, tsv or xlsx"), "{error}");
    let error = doc.execute("file.import", json!({ "path": "missing.csv" })).unwrap_err();
    assert!(!error.is_empty());
    set_root(None);
    let _ = std::fs::remove_dir_all(dir);
}
