//! The Table kit's call context, receipts and ids end to end: the
//! headless `kition-table` executable under the kits' MCP server's tools (`kition-kits`, the
//! library `kition-kits-mcp` serves, at the pinned kition-sdk revision), on a `.ktable` in a
//! workspace.
//!
//! The commands, `on` and `table_inspect` name tables, fields, views and records by the file's
//! integer ids; receipts (`changes`, `others`) name them by the object model's ids, which are the
//! replica's object ids (a record's is its `rowKey`): the replica holds no integer ids, so no
//! tool id can be declared.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Value, json};

const ME: &str = "agent-me";
const OTHER: &str = "agent-other";

fn kit() -> &'static KitDefinition {
    KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap()
}

fn result(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))["result"].clone()
}

/// Table 1 (the starter: records 1 and 2) and table 2 `Tasks` (fields 4 title and 5 done, records
/// 3 to 5, views 2 `All` and 3 `Open`).
fn file() -> Vec<u8> {
    let mut doc = TableDocument::create("Work.ktable", 0, 0).unwrap();
    for title in ["Write the plan", "Review the plan"] {
        result(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": title } }));
    }
    result(
        &mut doc,
        "table.add",
        json!({ "title": "Tasks", "name": "tasks", "fields": [
            { "title": "Title", "name": "title", "kind": "text", "primary": true },
            { "title": "Done", "name": "done", "kind": "checkbox" },
        ] }),
    );
    for title in ["Book", "Pack", "Go"] {
        result(&mut doc, "record.add", json!({ "tableId": 2, "values": { "title": title } }));
    }
    result(&mut doc, "tableView.add", json!({ "tableId": 2, "title": "Open", "kind": "grid" }));
    doc.saved_bytes().unwrap()
}

struct Fixture {
    kits: KitManager,
    workspace: tempfile::TempDir,
}

impl Fixture {
    fn new() -> Self {
        let workspace = tempfile::tempdir().unwrap();
        std::fs::write(workspace.path().join("Work.ktable"), file()).unwrap();
        Self { kits: Self::server(workspace.path()), workspace }
    }

    fn server(workspace: &Path) -> KitManager {
        KitManager::new(Some(workspace.to_path_buf()), vec![(kit(), Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-table"))))])
    }

    fn bytes(&self) -> Vec<u8> {
        std::fs::read(self.workspace.path().join("Work.ktable")).unwrap()
    }

    async fn call_as(&self, agent: &str, action: &str, mut input: Value) -> Result<Value, Value> {
        input["path"] = json!("Work.ktable");
        match tools::call_as(&self.kits, &format!("table_{action}"), &input, CallOptions::default(), agent).await {
            Some(Ok(output)) => Ok(output.output),
            Some(Err(error)) => Err(error.structured()),
            None => panic!("table_{action} is no tool"),
        }
    }

    async fn ok(&self, action: &str, input: Value) -> Value {
        self.by(ME, action, input).await
    }

    async fn by(&self, agent: &str, action: &str, input: Value) -> Value {
        self.call_as(agent, action, input).await.unwrap_or_else(|error| panic!("{agent} table_{action}: {error}"))
    }

    async fn refused(&self, action: &str, input: Value) -> Value {
        match self.call_as(ME, action, input).await {
            Err(error) => error,
            Ok(answer) => panic!("table_{action} was expected to be refused: {answer}"),
        }
    }

    /// The tables as `table_inspect` lists them, and the answer's `revision`.
    async fn tables(&self) -> (Vec<Value>, String) {
        let seen = self.ok("inspect", json!({})).await;
        (seen["details"]["tables"].as_array().unwrap().clone(), seen["revision"].as_str().unwrap().to_owned())
    }

    /// The typed id of the object at the editor's integer `local` in the file (table 1, the
    /// starter; table 2, Tasks: fields 4 title and 5 done, records 3 to 5, views 2 and 3).
    fn id(&self, kind: kition_table_file::ObjectKind, local: i64) -> Value {
        let word = match kind {
            kition_table_file::ObjectKind::Table => "table",
            kition_table_file::ObjectKind::Field => "field",
            kition_table_file::ObjectKind::View => "view",
            kition_table_file::ObjectKind::Record => "record",
        };
        let doc = TableDocument::open("Work.ktable", &self.bytes()).unwrap();
        json!(format!("{word}:{}", doc.file().tool_id(kind, local).unwrap()))
    }

    /// Record `id` of table `table` as `file.read` answers it: `{id, values}`, values by field id.
    async fn record(&self, table: i64, id: i64) -> Value {
        use kition_table_file::ObjectKind;
        let ran = self.ok("run", json!({ "steps": [{ "command": "file.read", "params": { "table": self.id(ObjectKind::Table, table) } }] })).await;
        let wanted = self.id(ObjectKind::Record, id);
        ran["completed"][0]["result"]["records"].as_array().unwrap().iter().find(|r| r["id"] == wanted).cloned().unwrap()
    }

    async fn shutdown(self) {
        self.kits.shutdown().await;
    }
}

/// A table's id and its fields', views' and records' ids, as `table_inspect` lists them.
type Ids = (Value, Vec<Value>, Vec<Value>, Vec<Value>);

fn ids(list: &Value) -> Vec<String> {
    list.as_array().map(|items| items.iter().filter_map(|item| item["id"].as_str().map(str::to_owned)).collect()).unwrap_or_default()
}

use kition_table_file::ObjectKind::{Field, Record, Table, View};

#[tokio::test(flavor = "multi_thread")]
async fn a_step_with_on_and_at_part_updates_exactly_that_record_and_the_receipt_names_it_with_before_and_after() {
    let f = Fixture::new();
    let (pack, title) = (f.id(Record, 4), f.id(Field, 4));
    let ran = f.ok("run", json!({ "steps": [{ "command": "record.set", "params": { "records": [{ "id": pack, "values": { title.as_str().unwrap(): "Pack light" } }] } }] })).await;
    assert_eq!(ran["completed"][0]["result"]["ids"], json!([pack]), "{ran}");
    // The receipt names that record alone, by its object id (its rowKey), and its value before
    // and after.
    let key = pack.as_str().unwrap().trim_start_matches("record:").to_owned();
    assert_eq!(ids(&ran["changes"]["changed"]), [key], "{ran}");
    let edit = &ran["changes"]["changed"][0]["edits"][0];
    assert_eq!(edit["field"], format!("values.{}", title.as_str().unwrap().trim_start_matches("field:")), "{ran}");
    assert_eq!((&edit["before"], &edit["after"]), (&json!("Pack"), &json!("Pack light")), "{ran}");
    for table in [1, 2] {
        for id in if table == 1 { [1, 2].to_vec() } else { [3, 5].to_vec() } {
            assert_ne!(f.record(table, id).await["values"][title.as_str().unwrap()], json!("Pack light"));
        }
    }
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_field_rename_is_reported_with_its_title_before_and_after() {
    let f = Fixture::new();
    let ran = f.ok("run", json!({ "steps": [{ "command": "field.set", "params": { "id": f.id(Field, 5), "title": "Packed" } }] })).await;
    let changed = ran["changes"]["changed"].as_array().unwrap();
    assert_eq!(changed.len(), 1, "{ran}");
    assert_eq!(
        (changed[0]["type"].clone(), changed[0]["edits"].clone()),
        (json!("Field"), json!([{ "field": "title", "before": "Done", "after": "Packed" }])),
        "{ran}"
    );
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failing_later_step_changes_nothing() {
    let f = Fixture::new();
    let before = f.bytes();
    let title = f.id(Field, 4);
    let refused = f
        .refused(
            "run",
            json!({ "steps": [
                { "command": "record.set", "params": { "records": [{ "id": f.id(Record, 4), "values": { title.as_str().unwrap(): "kept?" } }] } },
                { "command": "record.set", "params": { "records": [{ "id": "record:none", "values": {} }] } }
            ] }),
        )
        .await;
    assert_eq!(refused["error"]["index"], json!(1), "{refused}");
    assert_eq!(f.bytes(), before, "the run was rolled back");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_part_the_file_lacks_a_time_or_a_stray_on_is_refused() {
    let f = Fixture::new();
    let before = f.bytes();
    let (tasks, open) = (f.id(Table, 2), f.id(View, 3));
    let read = json!({ "command": "file.read", "params": { "table": tasks } });
    for (input, says) in [
        (json!({ "target": { "table": 9 }, "steps": [read.clone()] }), "target"),
        (json!({ "target": { "id": tasks }, "steps": [read.clone()] }), "target"),
        (json!({ "steps": [{ "command": "file.read", "at": { "part": { "view": open } }, "params": { "table": tasks } }] }), "part"),
        (json!({ "steps": [{ "command": "file.read", "at": { "time": 1 }, "params": { "table": tasks } }] }), "time"),
        (json!({ "steps": [{ "command": "tableView.set", "on": [open], "params": { "id": open, "title": "X" } }] }), "on"),
        (
            json!({ "steps": [{ "command": "record.set", "params": { "tableId": 2, "recordId": 4, "values": {} } }] }),
            "record.set {records: [{id, values}]}",
        ),
    ] {
        let refused = f.refused("run", input.clone()).await;
        assert!(refused.to_string().contains(says), "{input}: {refused}");
    }
    assert_eq!(f.bytes(), before, "nothing changed in the file");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn integer_ids_from_an_earlier_inspect_name_the_same_objects_after_a_new_server_opens_the_saved_file() {
    let f = Fixture::new();
    let (before, _) = f.tables().await;
    let (title, done, go) = (f.id(Field, 4), f.id(Field, 5), f.id(Record, 5));
    f.ok(
        "run",
        json!({ "steps": [
            { "command": "table.set", "params": { "id": f.id(Table, 2), "title": "Trip" } },
            { "command": "field.set", "params": { "id": title, "title": "What" } },
            { "command": "record.set", "params": { "records": [{ "id": go, "values": { title.as_str().unwrap(): "Leave" } }] } }
        ] }),
    )
    .await;
    let Fixture { kits, workspace } = f;
    kits.shutdown().await;
    let f = Fixture { kits: Fixture::server(workspace.path()), workspace };
    let (after, _) = f.tables().await;
    let ids_of = |tables: &[Value]| -> Vec<Ids> {
        tables
            .iter()
            .map(|t| {
                let list = |key: &str| t[key].as_array().unwrap().iter().map(|item| item["id"].clone()).collect::<Vec<_>>();
                (
                    t["id"].clone(),
                    list("fields"),
                    list("views"),
                    t["records"]["records"].as_array().unwrap().iter().map(|r| r["id"].clone()).collect(),
                )
            })
            .collect()
    };
    assert_eq!(ids_of(&after), ids_of(&before), "every table, field, view and record keeps its id");
    assert_eq!(after[1]["title"], "Trip");
    assert_eq!(f.record(2, 5).await["values"][title.as_str().unwrap()], "Leave");
    let ran = f
        .ok(
            "run",
            json!({ "steps": [{ "command": "record.set", "params": { "records": [{ "id": go, "values": { done.as_str().unwrap(): true } }] } }] }),
        )
        .await;
    assert_eq!(ran["completed"][0]["result"]["ids"], json!([go]), "{ran}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn another_agents_edit_of_another_record_is_reported_and_my_write_applies() {
    let f = Fixture::new();
    let (_, basis) = f.tables().await;
    let (title, done, book, pack) = (f.id(Field, 4), f.id(Field, 5), f.id(Record, 3), f.id(Record, 4));
    let theirs = book.as_str().unwrap().trim_start_matches("record:").to_owned();
    f.by(OTHER, "run", json!({ "steps": [{ "command": "record.set", "params": { "records": [{ "id": book, "values": { title.as_str().unwrap(): "Book early" } }] } }] }))
        .await;
    let ran = f
        .ok("run", json!({ "basis": basis, "steps": [{ "command": "record.set", "params": { "records": [{ "id": pack, "values": { done.as_str().unwrap(): true } }] } }] }))
        .await;
    assert_eq!(ids(&ran["others"]["changed"]), [theirs], "{ran}");
    assert_eq!(ran["others"]["by"], json!([OTHER]), "{ran}");
    assert_eq!(ran["completed"][0]["result"]["ids"], json!([pack]), "{ran}");
    f.shutdown().await;
}

/// `table_inspect` with `preview` draws the named table or view through `file.render`,
/// whatever the person's picture shows.
#[tokio::test(flavor = "multi_thread")]
async fn a_preview_of_a_named_view_draws_that_view() {
    let f = Fixture::new();
    let open = f.id(View, 3);
    let seen = f.ok("inspect", json!({ "target": { "objectId": open }, "preview": true })).await;
    assert_eq!((seen["preview"]["table"].clone(), seen["preview"]["view"].clone()), (f.id(Table, 2), open), "{seen}");
    let default = f.ok("inspect", json!({ "preview": true })).await;
    assert_eq!((default["preview"]["table"].clone(), default["preview"]["view"].clone()), (f.id(Table, 1), f.id(View, 1)), "{default}");
    f.shutdown().await;
}
