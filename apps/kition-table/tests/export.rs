//! The agent's `table_export` (KHP A41, kit.json `agent.export`) on the headless kit: Kition runs
//! the manifest's export command as the agent on the document it opened, the command answers the
//! file as base64 in the field the manifest names, and Kition writes the new file. The kit writes
//! no file of its own.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::path::{Path, PathBuf};

use base64::Engine as _;
use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit::KitDocument;
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use kition_table_kit::TableDocument;
use serde_json::{Map, Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

#[test]
fn the_agent_exports_every_declared_format_and_the_kit_writes_no_file() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let export = &manifest["agent"]["export"];
    let (command, data) = (export["command"].as_str().unwrap(), export["data"].as_str().unwrap());
    let root = std::env::temp_dir().join(format!("kition-table-agent-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    std::fs::copy(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../conformance/basic.ktable")), root.join("basic.ktable")).unwrap();
    let mut kit = Headless::<TableDocument>::new(KitInfo::from_manifest(MANIFEST, &[], kition_table_kit::EDITOR_STATE).unwrap());
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("basic.ktable").unwrap(), read_only: false, create: None }).unwrap().id;
    let heads = [("csv", ""), ("md", "|")];
    let declared: Vec<&str> = manifest["exports"].as_array().unwrap().iter().map(|entry| entry["extension"].as_str().unwrap()).collect();
    assert_eq!(declared, heads.iter().map(|(extension, _)| *extension).collect::<Vec<_>>());
    for (extension, head) in heads {
        let answer = kit.execute(&id, command, params(json!({ "format": extension })), Origin::Agent).unwrap().result.unwrap();
        let bytes = base64::engine::general_purpose::STANDARD.decode(answer[data].as_str().unwrap()).unwrap();
        let text = String::from_utf8(bytes).unwrap();
        assert!(!text.is_empty() && text.starts_with(head), "{extension}: {text}");
    }
    let target = root.join("out.csv");
    assert!(kit.execute(&id, command, params(json!({ "format": "csv", "path": target.to_string_lossy() })), Origin::Agent).is_err());
    assert!(!target.exists());
    let before: Vec<_> = std::fs::read_dir(&root).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert_eq!(before.len(), 1, "only the document: {before:?}");
    let _ = std::fs::remove_dir_all(root);
}

/// `options.tableId` of the export takes the table as every tool answers it (`table:…`), and that
/// form alone: the file's integers and a bare id name nothing to an agent.
#[test]
fn the_agent_exports_the_table_its_tools_answered() {
    let mut doc = TableDocument::create("Two.ktable", 0, 0).unwrap();
    let second = doc.execute("table.add", json!({ "title": "Second" })).unwrap()["result"]["id"].as_i64().unwrap();
    let bytes = doc.saved_bytes().unwrap();
    let root = std::env::temp_dir().join(format!("kition-table-agent-export-id-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    std::fs::write(root.join("Two.ktable"), bytes).unwrap();
    let mut kit = Headless::<TableDocument>::new(KitInfo::from_manifest(MANIFEST, &[], kition_table_kit::EDITOR_STATE).unwrap());
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("Two.ktable").unwrap(), read_only: false, create: None }).unwrap().id;
    let read = kit.execute(&id, "file.inspect", params(json!({})), Origin::Agent).unwrap().result.unwrap();
    let table = read["tables"].as_array().unwrap().iter().find(|table| table["title"] == "Second").unwrap()["id"].clone();
    assert!(table.as_str().is_some_and(|id| id.starts_with("table:")), "{table}");
    let answer = kit.execute(&id, "file.export", params(json!({ "format": "csv", "tableId": table })), Origin::Agent).unwrap().result.unwrap();
    assert_eq!((&answer["name"], &answer["tableId"]), (&json!("Second"), &table));
    let bare = table.as_str().unwrap().trim_start_matches("table:");
    for other in [json!(bare), json!(second), json!("table:none"), json!("Second")] {
        let refused = kit.execute(&id, "file.export", params(json!({ "format": "csv", "tableId": other })), Origin::Agent).unwrap_err();
        // The reason is the refusal's data (`detail`, or `errors`, one per parameter); its message is the protocol's.
        let reason = refused.data.as_ref().map(ToString::to_string).unwrap_or_default();
        assert!(reason.contains("tableId"), "{other}: {refused:?}");
    }
    let _ = std::fs::remove_dir_all(root);
}

/// `table_export` as an agent calls it, of a file whose empty starter table stands beside a filled
/// one: its text and its `note` name the table the new file holds and the one it does not, by title
/// and id, and the options it gives write that other table as they stand.
#[tokio::test]
async fn the_agents_export_says_which_table_it_wrote_and_how_to_write_another() {
    let mut doc = TableDocument::create("Trip.ktable", 0, 0).unwrap();
    doc.execute("table.add", json!({ "title": "Work\nplan", "fields": [{ "name": "task", "title": "Task", "kind": "text", "primary": true }] }))
        .unwrap();
    doc.execute("record.add", json!({ "tableId": 2, "values": { "task": "Book the hotel" } })).unwrap();
    let tables = doc.inspect().unwrap()["tables"].clone();
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Trip.ktable"), doc.saved_bytes().unwrap()).unwrap();
    let kit = KitDefinition::from_manifest_text(MANIFEST).unwrap();
    let kits = KitManager::new(Some(dir.path().to_owned()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-table"))))]);
    let export = async |input: Value| tools::call_as(&kits, "table_export", &input, CallOptions::default(), "agent-me").await.unwrap().unwrap();

    let answer = export(json!({ "path": "Trip.ktable", "to": "first.csv" })).await;
    let note = answer.output["note"].as_str().unwrap_or_else(|| panic!("no note: {}", answer.output));
    assert!(answer.summary.ends_with(note) && !answer.summary.contains('\n'), "{}", answer.summary);
    let (holds, not) = note.split_once("Not in it: ").unwrap();
    let id = |at: usize| tables[at]["id"].as_str().unwrap();
    assert!(holds.contains(&format!("\"Table\" ({}, 0 records)", id(0))), "{note}");
    assert!(not.contains(&format!("\"Work\\nplan\" ({}, 1 record)", id(1))), "{note}");

    let options = note.split_once("options ").unwrap().1.trim_end_matches('.');
    let options: Value = serde_json::from_str(options).unwrap_or_else(|error| panic!("{options}: {error}"));
    let other = export(json!({ "path": "Trip.ktable", "to": "work.csv", "options": options })).await;
    assert!(other.output.get("note").is_none(), "the call chose the table: {}", other.output);
    assert_eq!(std::fs::read_to_string(dir.path().join("work.csv")).unwrap().trim_start_matches('\u{feff}'), "Task\nBook the hotel\n");
    kits.shutdown().await;
}
