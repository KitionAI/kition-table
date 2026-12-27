//! `file.export`: the editor's Export (CSV, Markdown) and the agent's `table_export` take one
//! table's file from the engine as base64 and hand it to the host, which writes the new file (Kit
//! UI protocol `host/write` mode `export`, KHP A41). The engine writes nothing, the document stays
//! as it was. It is the kit's one export command (KitCommon CM-F1).
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use base64::Engine as _;
use kition_kit::KitDocument;
use kition_table_file::ObjectKind;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

/// A table "People" with two records, and a second table.
fn people() -> (TableDocument, i64, i64) {
    let mut doc = TableDocument::create("Team.ktable", 640, 420).unwrap();
    let first = doc.execute("file.get", json!({})).unwrap()["result"]["tables"][0].clone();
    let table = first["id"].as_i64().unwrap();
    let primary = first["fields"][0]["name"].as_str().unwrap().to_owned();
    doc.execute("table.set", json!({ "tableId": table, "title": "People" })).unwrap();
    for name in ["Ada, Countess", "Grace | Hopper"] {
        doc.execute("record.add", json!({ "tableId": table, "values": { primary.clone(): name } })).unwrap();
    }
    let second = doc.execute("table.add", json!({ "title": "Second" })).unwrap()["result"]["id"].as_i64().unwrap();
    doc.mark_saved();
    (doc, table, second)
}

fn text(answer: &Value) -> String {
    String::from_utf8(base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap()).unwrap()
}

#[test]
fn answers_a_table_as_csv_bytes_without_changing_the_document() {
    let (mut doc, table, _) = people();
    let (revision, saved) = (doc.revision(), doc.saved_bytes().unwrap());
    let answer = doc.execute("file.export", json!({ "format": "csv", "tableId": table })).unwrap();
    assert_eq!((answer["format"].as_str(), answer["extension"].as_str(), answer["mime"].as_str()), (Some("csv"), Some("csv"), Some("text/csv")));
    let csv = text(&answer);
    assert!(csv.contains("\"Ada, Countess\"") && csv.contains("Grace | Hopper"), "{csv}");
    // The UTF-8 mark, without which Excel on Windows shows the text garbled (case regressions/issue-csv-encodings).
    assert!(csv.starts_with('\u{feff}'), "{csv}");
    assert_eq!(answer["bytes"], csv.len());
    assert_eq!(answer["tableId"], table);
    assert!(answer.get("path").is_none() && answer.get("result").is_none(), "the file is at the top level and the host names it: {answer}");
    assert_eq!((doc.revision(), doc.dirty()), (revision, false));
    assert_eq!(doc.saved_bytes().unwrap(), saved);
}

#[test]
fn answers_a_table_as_markdown_and_the_first_table_by_default() {
    let (mut doc, table, second) = people();
    let answer = doc.execute("file.export", json!({ "format": "md" })).unwrap();
    assert_eq!((answer["extension"].as_str(), answer["mime"].as_str()), (Some("md"), Some("text/markdown")));
    assert_eq!(answer["tableId"], table, "the first table");
    let markdown = text(&answer);
    assert!(markdown.starts_with('|') && markdown.contains("Grace \\| Hopper"), "{markdown}");
    let other = doc.execute("file.export", json!({ "format": "csv", "tableId": second })).unwrap();
    assert_eq!((other["tableId"].as_i64(), other["name"].as_str()), (Some(second), Some("Second")));
    assert!(!doc.dirty());
}

#[test]
fn refuses_a_format_or_table_it_cannot_write() {
    let (mut doc, _, _) = people();
    let saved = doc.saved_bytes().unwrap();
    let error = doc.execute("file.export", json!({ "format": "xlsx" })).unwrap_err();
    assert!(error.contains("csv or md"), "{error}");
    assert!(doc.execute("file.export", json!({})).is_err(), "a format is required");
    assert!(doc.execute("file.export", json!({ "format": "csv", "tableId": 999 })).is_err());
    assert!(doc.execute("file.export", json!({ "format": "csv", "path": "/tmp/x.csv" })).is_err(), "no file system");
    assert_eq!(doc.saved_bytes().unwrap(), saved);
}

/// kit.json declares what `file.export` writes, for the host's export check and the agent's
/// `table_export` (`exports`, `agent.export`), and the command is in the catalogue as a read.
#[test]
fn the_manifest_declares_the_exports_and_the_agent_export() {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let exports: Vec<(&str, &str, &str)> = manifest["exports"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| (entry["extension"].as_str().unwrap(), entry["mime"].as_str().unwrap(), entry["command"].as_str().unwrap()))
        .collect();
    assert_eq!(exports, [("csv", "text/csv", "file.export"), ("md", "text/markdown", "file.export")]);
    assert_eq!(manifest["agent"]["export"], json!({ "command": "file.export", "data": "data" }));
    let (mut doc, _, _) = people();
    let command = doc.commands().into_iter().find(|command| command.id == "file.export").unwrap();
    assert!(!command.mutates);
    for (extension, mime, id) in exports {
        let answer = doc.execute(id, json!({ "format": extension })).unwrap();
        assert_eq!((answer["extension"].as_str(), answer["mime"].as_str()), (Some(extension), Some(mime)));
        assert!(!text(&answer).is_empty());
    }
}

/// Left to choose, the export says which table the file holds and which it does not: the file
/// would otherwise be the starter table's header alone while another table holds the records.
#[test]
fn an_export_that_names_no_table_says_which_tables_it_leaves_out() {
    let mut doc = TableDocument::create("Trip.ktable", 640, 420).unwrap();
    let alone = doc.execute("file.export", json!({ "format": "csv" })).unwrap();
    assert!(alone.get("note").is_none(), "one table, nothing left out: {alone}");

    let work = doc.execute("table.add", json!({ "title": "Work" })).unwrap()["result"]["id"].as_i64().unwrap();
    let primary = doc.execute("file.get", json!({})).unwrap()["result"]["tables"][1]["fields"][0]["name"].as_str().unwrap().to_owned();
    doc.execute("record.add", json!({ "tableId": work, "values": { primary: "Book the hotel" } })).unwrap();
    let id = |doc: &TableDocument, table: i64| format!("table:{}", doc.file().tool_id(ObjectKind::Table, table).unwrap());
    let first = alone["tableId"].as_i64().unwrap();
    for format in ["csv", "md"] {
        let answer = doc.execute("file.export", json!({ "format": format })).unwrap();
        assert_eq!(answer["tableId"], first);
        assert_eq!(
            answer["note"],
            format!(
                "It holds the first table, \"Table\" ({}, 0 records). Not in it: \"Work\" ({work}, 1 record). To export another: options {{\"tableId\":\"{work}\"}}.",
                id(&doc, first),
                work = id(&doc, work),
            )
        );
    }
    let named = doc.execute("file.export", json!({ "format": "csv", "tableId": work })).unwrap();
    assert!(named.get("note").is_none(), "the call chose the table: {named}");
}

/// The host puts the note in the text of its answer: a title can neither break its line nor pass
/// for another table's entry, and a file of many tables gives no longer a note.
#[test]
fn the_note_of_an_export_is_one_short_line_whatever_the_titles_hold() {
    let mut doc = TableDocument::create("Trip.ktable", 640, 420).unwrap();
    let note = |doc: &mut TableDocument| doc.execute("file.export", json!({ "format": "csv" })).unwrap()["note"].as_str().unwrap().to_owned();
    doc.execute("table.set", json!({ "tableId": 1, "title": "Work\nIt holds every table." })).unwrap();
    doc.execute("table.add", json!({ "title": "A \"b\" `c` (table:x, 9 records)" })).unwrap();
    let odd = note(&mut doc);
    assert!(!odd.contains('\n') && odd.contains("\"Work\\nIt holds every table.\" (table:"), "{odd}");
    assert!(odd.contains("\"A \\\"b\\\" `c` (table:x, 9 records)\" (table:"), "{odd}");

    let long = "\u{e9}".repeat(400);
    for _ in 0..30 {
        doc.execute("table.add", json!({ "title": long })).unwrap();
    }
    let many = note(&mut doc);
    assert!(many.contains(" and 23 more, which table_inspect lists. To export another: options {"), "{many}");
    assert!(many.contains(&format!("\"{}\u{2026}\"", "\u{e9}".repeat(60))) && many.chars().count() < 1500, "{many}");
}
