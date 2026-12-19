//! What an agent reads of a table file (KHP A52, A24a, A25, A46, A47), as the headless kit
//! answers it (`view.describe`, the `details` of `table_inspect`): every table with its fields
//! (ids, names, labels, types, select choices, link targets), its views (what they filter, sort
//! and group by), its record count and its records with their ids and values, a part at a time;
//! and the ids it answers are the ones the commands take. An edit changes the answer and the
//! change survives a save and a reopen. Before, the answer was `{"tables": [{"id": 1}]}`: the
//! host leaves out `title` keys, and nothing else was answered.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::PathBuf;

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_table_kit::KitDocument;
use kition_table_kit::TableDocument;
use serde_json::{Map, Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn result(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))["result"].clone()
}

/// Two tables, People (3 records) and Projects (30 records, each led by a person through a link
/// field), and a view of Projects that keeps the open ones, by title from Z to A.
fn fixture() -> TableDocument {
    let mut doc = TableDocument::create("Work.ktable", 0, 0).unwrap();
    doc.execute("table.delete", json!({ "tableId": 1, "asOrigin": "system:setup" })).unwrap();
    let people = result(
        &mut doc,
        "table.add",
        json!({ "title": "People", "name": "people", "fields": [{ "title": "Name", "name": "name", "kind": "text", "primary": true }] }),
    );
    let people_id = people["id"].as_i64().unwrap();
    for name in ["Ada", "Grace", "Linus"] {
        result(&mut doc, "record.add", json!({ "tableId": people_id, "values": { "name": name } }));
    }
    let projects = result(
        &mut doc,
        "table.add",
        json!({ "title": "Projects", "name": "projects", "fields": [
            { "title": "Title", "name": "title", "kind": "text", "primary": true },
            { "title": "Status", "name": "status", "kind": "singleSelect", "options": { "choices": ["Open", "Done"] } },
            { "title": "Lead", "name": "lead", "kind": "linkToRecord", "options": { "targetTable": people_id } },
        ] }),
    );
    let projects_id = projects["id"].as_i64().unwrap();
    let ada = result(&mut doc, "record.list", json!({ "tableId": people_id }))["items"][0]["id"].clone();
    for n in 1..=30 {
        let status = if n % 3 == 0 { "Done" } else { "Open" };
        result(
            &mut doc,
            "record.add",
            json!({ "tableId": projects_id, "values": { "title": format!("Project {n:02}"), "status": status, "lead": [ada] } }),
        );
    }
    let view = result(&mut doc, "tableView.add", json!({ "tableId": projects_id, "title": "Open work", "kind": "grid" }));
    let status = projects["fields"].as_array().unwrap().iter().find(|field| field["name"] == "status").unwrap()["id"].clone();
    let title = projects["fields"].as_array().unwrap().iter().find(|field| field["name"] == "title").unwrap()["id"].clone();
    let view_id = view["id"].clone();
    result(
        &mut doc,
        "tableView.setFilterTree",
        json!({ "tableId": projects_id, "viewId": view_id, "tree": { "conjunction": "and", "children": [{ "condition": { "fieldId": status, "operator": "isNot", "value": "Done" } }] } }),
    );
    result(
        &mut doc,
        "tableView.setSorts",
        json!({ "tableId": projects_id, "viewId": view_id, "items": [{ "fieldId": title, "direction": "descending" }] }),
    );
    doc
}

struct Workspace {
    root: PathBuf,
    kit: Headless<TableDocument>,
    folder: HostFolder,
}

fn workspace(name: &str) -> Workspace {
    let root = std::env::temp_dir().join(format!("kition-table-inspect-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    std::fs::write(root.join("Work.ktable"), fixture().saved_bytes().unwrap()).unwrap();
    let mut kit = Headless::<TableDocument>::with_kdm_state_port(KitInfo::from_manifest(MANIFEST, &[], kition_table_kit::EDITOR_STATE).unwrap());
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    Workspace { root, kit, folder }
}

impl Workspace {
    fn open(&mut self) -> String {
        let file = self.folder.file("Work.ktable").unwrap();
        self.kit.open(OpenRequest { file: &file, read_only: false, create: None }).unwrap().id
    }

    /// What the agent reads: `view.describe`'s state.
    fn inspect(&mut self, id: &str) -> Value {
        Value::Object(self.kit.describe(id).unwrap().state)
    }

    fn run(&mut self, id: &str, command: &str, value: Value) -> Value {
        let executed = self.kit.execute(id, command, params(value), Origin::Agent).unwrap_or_else(|error| panic!("{command}: {}", error.message));
        executed.result.unwrap_or_default()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn table<'a>(inspected: &'a Value, name: &str) -> &'a Value {
    inspected["tables"].as_array().unwrap().iter().find(|table| table["name"] == name).unwrap_or_else(|| panic!("no table {name}: {inspected}"))
}

fn field<'a>(table: &'a Value, name: &str) -> &'a Value {
    table["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap_or_else(|| panic!("no field {name}: {table}"))
}

/// A record's value of the field named `name` (as the read gives it, keyed by the field's id).
fn cell<'a>(table: &Value, records: &'a Value, row: usize, name: &str) -> &'a Value {
    let id = field(table, name)["id"].as_str().unwrap().to_owned();
    &records["records"][row]["values"][id]
}

#[test]
fn inspect_answers_tables_fields_views_and_records_with_the_ids_the_commands_take() {
    let mut w = workspace("content");
    let id = w.open();
    let inspected = w.inspect(&id);

    let people = table(&inspected, "people");
    assert_eq!(people["title"], "People");
    assert_eq!(people["recordCount"], 3);
    let projects = table(&inspected, "projects");
    assert_eq!(projects["title"], "Projects");
    assert_eq!(projects["recordCount"], 30);
    assert_eq!(field(projects, "title")["title"], "Title");
    assert_eq!(projects["primaryField"], field(projects, "title")["id"]);
    assert_eq!(field(projects, "status")["kind"], "singleSelect");
    assert_eq!(field(projects, "status")["options"]["choices"], json!([{ "name": "Open" }, { "name": "Done" }]));
    assert_eq!(field(projects, "lead")["kind"], "linkToRecord");
    assert_eq!(field(projects, "lead")["options"]["targetTable"], people["id"]);
    let view = &projects["views"].as_array().unwrap().iter().find(|view| view["title"] == "Open work").unwrap_or_else(|| panic!("{projects}"));
    assert_eq!(view["kind"], "grid");
    let status = field(projects, "status")["id"].clone();
    assert_eq!(
        view["filter"],
        json!({ "kind": "group", "conjunction": "and", "children": [{ "kind": "condition", "field": status, "operator": "isNot", "value": "Done" }] })
    );
    assert_eq!(view["sorts"], json!([{ "field": field(projects, "title")["id"], "direction": "descending" }]));

    // The records, `{id, values}` with values keyed by field id; a link's records by the id
    // People lists them by.
    let records = &projects["records"];
    assert_eq!(cell(projects, records, 0, "title"), "Project 01");
    assert_eq!(cell(projects, records, 0, "status"), "Open");
    let lead = cell(projects, records, 0, "lead")[0].clone();
    assert_eq!(lead, people["records"]["records"][0]["id"], "a link names a record by its record id");
    assert_eq!(cell(people, &people["records"], 0, "name"), "Ada", "the linked record is Ada");

    // The ids work in the commands as they are.
    let record_id = records["records"][1]["id"].clone();
    let updated = w.run(&id, "record.set", json!({ "records": [{ "id": record_id, "values": { status.as_str().unwrap(): "Done" } }] }));
    assert_eq!(updated["ids"], json!([record_id]));
    let reread = w.inspect(&id);
    assert_eq!(cell(table(&reread, "projects"), &table(&reread, "projects")["records"], 1, "status"), "Done");
    w.run(&id, "tableView.set", json!({ "id": view["id"], "sorts": [{ "field": status, "direction": "ascending" }] }));
}

#[test]
fn inspect_cuts_the_records_and_table_read_lists_the_rest_a_page_at_a_time() {
    let mut w = workspace("paging");
    let id = w.open();
    let inspected = w.inspect(&id);
    let projects = table(&inspected, "projects");
    let records = &projects["records"];
    assert_eq!(records["records"].as_array().unwrap().len(), 20, "a table's records are cut: {records}");
    assert_eq!((records["from"].clone(), records["to"].clone(), records["total"].clone()), (json!(1), json!(20), json!(30)));
    let next = records["next"].clone();
    assert_eq!(next["command"], "file.read", "the cut answer names the step for the rest: {records}");
    assert!(table(&inspected, "people")["records"].get("next").is_none(), "nothing is cut of People");

    // The step, run as it is, lists the rest; the last page names no next.
    let page = w.run(&id, next["command"].as_str().unwrap(), next["params"].clone());
    assert_eq!(page["records"].as_array().unwrap().len(), 10);
    assert_eq!((page["from"].clone(), page["to"].clone(), page["total"].clone()), (json!(21), json!(30), json!(30)));
    assert_eq!(cell(projects, &page, 0, "title"), "Project 21");
    assert!(page.get("next").is_none(), "{page}");

    // One view's records: those its filter keeps, in its order, `limit` at a time.
    let view_id = projects["views"].as_array().unwrap().iter().find(|view| view["title"] == "Open work").unwrap()["id"].clone();
    let first = w.run(&id, "file.read", json!({ "view": view_id, "limit": 5 }));
    assert_eq!(first["total"], 20, "30 projects, 10 done");
    assert_eq!(first["records"].as_array().unwrap().len(), 5);
    assert_eq!(cell(projects, &first, 0, "title"), "Project 29");
    assert_eq!(cell(projects, &first, 1, "title"), "Project 28");
    let second = w.run(&id, "file.read", first["next"]["params"].clone());
    assert_eq!(cell(projects, &second, 0, "title"), "Project 22");
    assert!(w.kit.execute(&id, "file.read", params(json!({ "view": "view:none" })), Origin::Agent).is_err());
    assert!(w.kit.execute(&id, "file.read", params(json!({ "table": projects["id"], "limit": 0 })), Origin::Agent).is_err());
}

#[test]
fn an_edit_changes_the_answer_and_survives_a_save_and_a_reopen() {
    let mut w = workspace("edit");
    let id = w.open();
    let before = w.inspect(&id);
    let projects = table(&before, "projects");
    let (status, title) = (field(projects, "status")["id"].clone(), field(projects, "title")["id"].clone());
    let record = projects["records"]["records"][0]["id"].clone();
    w.run(&id, "field.set", json!({ "id": status, "title": "Stage" }));
    w.run(&id, "record.set", json!({ "records": [{ "id": record, "values": { title.as_str().unwrap(): "Renamed project" } }] }));
    let edited = w.inspect(&id);
    assert_ne!(edited, before);
    let projects = table(&edited, "projects");
    assert_eq!(field(projects, "status")["title"], "Stage");
    assert_eq!(cell(projects, &projects["records"], 0, "title"), "Renamed project");

    w.kit.save(&id, None, None).unwrap();
    w.kit.close(&id, false).unwrap();
    let id = w.open();
    assert_eq!(w.inspect(&id), edited, "the edit survives a save and a reopen");
}

#[test]
fn the_summary_counts_tables_and_records() {
    let mut w = workspace("summary");
    let id = w.open();
    assert_eq!(w.kit.describe(&id).unwrap().summary, "2 tables (33 records)");
}
