//! One way per thing (the agent interface standard, kition-sdk `docs/standards/agent-interface.md`,
//! tests T1-T6), through the agent's real tools (`kition-kits`, which runs the headless
//! `kition-table`): the guide's examples run as written; every written type takes the members its
//! schema lists and refuses others; an object read and written back is the same; every command
//! `agent.editorOnly` closes is refused naming the one an agent uses; a call with `basis` of two
//! steps runs on every file of the corpus; and a file of the corpus opened and saved unchanged
//! keeps its bytes and its ids.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Map, Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");
const GUIDE: &str = include_str!("../../../agent/guide.md");
/// The files of the corpus: tables written by the editor's path (another program than the agent's).
const CORPUS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/corpus");

fn kit() -> &'static KitDefinition {
    KitDefinition::from_manifest_text(MANIFEST).unwrap()
}

struct Fixture {
    kits: KitManager,
    workspace: tempfile::TempDir,
    revision: Option<String>,
}

impl Fixture {
    fn new() -> Self {
        let workspace = tempfile::tempdir().unwrap();
        let kits = KitManager::new(Some(workspace.path().to_path_buf()), vec![(kit(), Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-table"))))]);
        Self { kits, workspace, revision: None }
    }

    fn with_file(name: &str, bytes: &[u8]) -> Self {
        let fixture = Self::new();
        std::fs::write(fixture.workspace.path().join(name), bytes).unwrap();
        fixture
    }

    async fn call(&mut self, tool: &str, input: &Value) -> Result<Value, Value> {
        let answer = match tools::call_as(&self.kits, tool, input, CallOptions::default(), "agent-me").await {
            Some(Ok(output)) => Ok(output.output),
            Some(Err(error)) => Err(error.structured()),
            None => panic!("{tool} is no tool"),
        };
        if let Ok(answer) = &answer
            && let Some(revision) = answer["revision"].as_str()
        {
            self.revision = Some(revision.to_owned());
        }
        answer
    }

    async fn ok(&mut self, tool: &str, input: Value) -> Value {
        self.call(tool, &input).await.unwrap_or_else(|error| panic!("{tool} {input}: {error}"))
    }

    async fn refused(&mut self, tool: &str, input: Value) -> String {
        match self.call(tool, &input).await {
            Err(error) => error["error"]["message"].as_str().map_or_else(|| error.to_string(), str::to_owned),
            Ok(answer) if answer.get("error").is_some() => answer["error"]["message"].as_str().unwrap_or_default().to_owned(),
            Ok(answer) => panic!("{tool} {input} was expected to be refused: {answer}"),
        }
    }

    async fn run(&mut self, path: &str, steps: Value) -> Value {
        self.ok("table_run", json!({ "path": path, "steps": steps })).await
    }

    async fn inspect(&mut self, path: &str) -> Value {
        self.ok("table_inspect", json!({ "path": path })).await["details"].clone()
    }

    async fn shutdown(self) {
        self.kits.shutdown().await;
    }
}

/// The names the examples write as `<name>`, with the ids they stand for now: tables and views
/// by title, fields by name, records by their primary field's value.
fn names(details: &Value) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for table in details["tables"].as_array().into_iter().flatten() {
        found.push((table["title"].as_str().unwrap().to_owned(), table["id"].as_str().unwrap().to_owned()));
        for field in table["fields"].as_array().into_iter().flatten() {
            found.push((field["name"].as_str().unwrap().to_owned(), field["id"].as_str().unwrap().to_owned()));
        }
        for view in table["views"].as_array().into_iter().flatten() {
            found.push((view["title"].as_str().unwrap().to_owned(), view["id"].as_str().unwrap().to_owned()));
        }
        let primary = table["primaryField"].as_str().unwrap_or_default();
        for record in table["records"]["records"].as_array().into_iter().flatten() {
            if let Some(value) = record["values"][primary].as_str() {
                found.push((value.to_owned(), record["id"].as_str().unwrap().to_owned()));
            }
        }
    }
    found
}

/// The calls of the guide's example blocks, in order: each `table_<action> {…}`, as written.
fn examples() -> Vec<Vec<(String, String)>> {
    let mut blocks = Vec::new();
    let mut rest = GUIDE;
    while let Some(start) = rest.find("```json\n") {
        let body = &rest[start + 8..];
        let end = body.find("```").unwrap();
        let mut calls: Vec<(String, String)> = Vec::new();
        for line in body[..end].lines() {
            if let Some(tool) = line.strip_prefix("table_") {
                let (action, input) = tool.split_once(' ').unwrap();
                calls.push((format!("table_{action}"), input.to_owned()));
            } else if let Some(last) = calls.last_mut() {
                last.1.push('\n');
                last.1.push_str(line);
            }
        }
        blocks.push(calls);
        rest = &body[end + 3..];
    }
    blocks
}

impl Fixture {
    /// Runs a call of the guide as written: `<revision>` is the last revision, `<name>` the id of
    /// what bears that name now.
    async fn as_written(&mut self, tool: &str, input: &str) -> Value {
        let mut text = input.to_owned();
        if let Some(revision) = &self.revision {
            text = text.replace("\"<revision>\"", &json!(revision).to_string());
        }
        if text.contains("\"<") {
            let path =
                serde_json::from_str::<Value>(&text.replace("\"<revision>\"", "null")).ok().and_then(|v| v["path"].as_str().map(str::to_owned));
            if let Some(path) = path {
                let details = self.inspect(&path).await;
                // Longer names first, so `<Book the hotel>` is not read as `<Book>`.
                let mut known = names(&details);
                known.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
                for (name, id) in known {
                    text = text.replace(&format!("\"<{name}>\""), &json!(id).to_string());
                }
            }
        }
        assert!(!text.contains("\"<"), "a name of the guide stands for nothing: {text}");
        let input: Value = serde_json::from_str(&text).unwrap_or_else(|error| panic!("{tool} {text}: {error}"));
        self.ok(tool, input).await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn the_guides_examples_run_as_written_from_a_new_file() {
    let start = GUIDE.find("<!-- agent-start -->").unwrap();
    let end = GUIDE.find("<!-- /agent-start -->").unwrap();
    assert!(end - start <= 3500 + 20, "the start section has {} characters", end - start);
    assert!(!GUIDE.contains("table_batch"), "the guide names a tool an agent is not offered");
    let blocks = examples();
    assert_eq!(blocks.len(), 4, "the start example, links and the two examples");
    let mut f = Fixture::new();
    for calls in &blocks {
        for (tool, input) in calls {
            f.as_written(tool, input).await;
        }
    }
    let details = f.inspect("Trip.ktable").await;
    let tasks = details["tables"].as_array().unwrap().iter().find(|table| table["title"] == "Tasks").unwrap().clone();
    let field =
        |name: &str| tasks["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap()["id"].as_str().unwrap().to_owned();
    let records = tasks["records"]["records"].as_array().unwrap();
    // `Pack` was set open, due before the hotel, and moved first.
    assert_eq!(records[0]["values"][field("title")], "Pack", "{tasks}");
    assert_eq!(records[0]["values"][field("status")], "Open", "{tasks}");
    let open = tasks["views"].as_array().unwrap().iter().find(|view| view["title"] == "Open").unwrap();
    assert_eq!(open["sorts"], json!([{ "field": field("due"), "direction": "ascending" }]), "{open}");
    assert_eq!(open["frozenColumnCount"], 1, "{open}");
    assert!(open["columns"].as_array().unwrap().contains(&json!({ "field": field("status"), "hidden": true })), "{open}");
    let read = f.ok("table_run", json!({ "path": "Trip.ktable", "steps": [{ "command": "file.read", "params": { "view": open["id"] } }] })).await;
    assert_eq!(read["completed"][0]["result"]["total"], 2, "both tasks are open now: {read}");
    assert!(tasks["fields"].as_array().unwrap().iter().any(|field| field["name"] == "owner" && field["kind"] == "linkToRecord"), "{tasks}");
    assert_eq!(details["dashboards"][0]["widgets"][0]["id"], "widget:by-status", "{details}");
    f.shutdown().await;
}

/// The members of a written type as its command's parameter schema lists them, from the
/// catalogue the agent reads.
fn listed(doc: &TableDocument, command: &str, pointer: &str) -> Vec<String> {
    let spec = doc.commands().into_iter().find(|candidate| candidate.id == command).unwrap();
    let node = spec.schema.unwrap().pointer(pointer).cloned().unwrap_or_else(|| panic!("{command} has no {pointer}"));
    node.as_object().unwrap().keys().cloned().collect()
}

/// `edit.undo` takes back an agent's import as it does every other write of the agent, in a later
/// call too (case regressions/issue-import-undo).
#[tokio::test(flavor = "multi_thread")]
async fn edit_undo_takes_back_an_import() {
    let mut f = Fixture::new();
    std::fs::write(f.workspace.path().join("a.csv"), "Name,Points\nAda,10\n").unwrap();
    f.ok("table_create", json!({ "path": "T.ktable" })).await;
    let before = f.inspect("T.ktable").await["tables"].clone();
    f.run("T.ktable", json!([{ "command": "file.import", "params": { "path": "a.csv" } }])).await;
    assert_eq!(f.inspect("T.ktable").await["tables"].as_array().unwrap().len(), 2);
    let undone = f.run("T.ktable", json!([{ "command": "edit.undo", "params": {} }])).await;
    assert_eq!(undone["completed"][0]["result"]["done"], json!(true), "{undone}");
    assert_eq!(f.inspect("T.ktable").await["tables"], before);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn every_written_type_takes_the_members_it_lists_and_refuses_others() {
    let doc = TableDocument::create("Forms.ktable", 0, 0).unwrap();
    let mut f = Fixture::new();
    f.ok("table_create", json!({ "path": "Forms.ktable" })).await;
    let other = f
        .run("Forms.ktable", json!([{ "command": "table.add", "params": { "title": "People", "fields": [{ "title": "Name", "name": "name" }, { "title": "Done", "name": "done", "kind": "checkbox" }] } }]))
        .await["completed"][0]["result"]
        .clone();
    let people = other["id"].as_str().unwrap().to_owned();
    let name = other["fields"][0]["id"].as_str().unwrap().to_owned();
    let starter = f.inspect("Forms.ktable").await["tables"][0].clone();
    let table = starter["id"].as_str().unwrap().to_owned();
    let title = starter["fields"][0]["id"].as_str().unwrap().to_owned();
    let link = f
        .run("Forms.ktable", json!([{ "command": "field.add", "params": { "table": table, "title": "Person", "kind": "linkToRecord", "options": { "targetTable": people } } }]))
        .await["completed"][0]["result"]["id"]
        .clone();
    // Each field option, on a field of a kind that reads it.
    let options: Vec<(&str, &str, Value)> = vec![
        ("choices", "singleSelect", json!({ "choices": [{ "name": "Open", "color": { "preset": "green" } }, { "name": "Done" }] })),
        ("columnTone", "text", json!({ "columnTone": { "preset": "blue" } })),
        ("targetTable", "linkToRecord", json!({ "targetTable": people })),
        ("allowMultiple", "linkToRecord", json!({ "targetTable": people, "allowMultiple": false })),
        ("symmetricField", "linkToRecord", json!({ "targetTable": people, "symmetricField": name })),
        ("linkField", "lookup", json!({ "linkField": link, "targetField": name })),
        ("targetField", "lookup", json!({ "linkField": link, "targetField": name })),
        ("multiValueMode", "lookup", json!({ "linkField": link, "targetField": name, "multiValueMode": "concatenate" })),
        ("aggregation", "rollup", json!({ "linkField": link, "aggregation": "count" })),
        ("max", "rating", json!({ "max": 10 })),
        ("icon", "rating", json!({ "icon": "heart" })),
        ("dateFormat", "date", json!({ "dateFormat": "dayMonthYearSlash" })),
        ("showAs", "longText", json!({ "showAs": "markdown" })),
        ("label", "button", json!({ "label": "Open" })),
        ("action", "button", json!({ "action": { "kind": "openUrl", "url": "https://example.com" } })),
        ("description", "text", json!({ "description": "A note" })),
        ("aiConfig", "ai", json!({ "aiConfig": { "kind": "summarize", "sourceField": title } })),
    ];
    let listed_options = listed(&doc, "field.add", "/options/properties");
    assert_eq!(listed_options.len(), options.len(), "every listed option is written here: {listed_options:?}");
    for (member, kind, value) in &options {
        assert!(listed_options.contains(&(*member).to_owned()), "{member} is not listed");
        f.run(
            "Forms.ktable",
            json!([{ "command": "field.add", "params": { "table": table, "title": format!("With {member}"), "kind": kind, "options": value } }]),
        )
        .await;
    }
    for (refused, value) in [
        ("choiceTones", json!({ "choices": [{ "name": "Open" }], "choiceTones": { "Open": { "preset": "red" } } })),
        ("choices", json!({ "choices": ["Open"] })),
        ("sourceFieldName", json!({ "aiConfig": { "kind": "summarize", "sourceFieldName": "title" } })),
        ("aggregation", json!({ "linkField": link, "aggregation": "avg" })),
        ("preset", json!({ "columnTone": { "preset": "sky" } })),
    ] {
        let message = f.refused("table_run", json!({ "path": "Forms.ktable", "steps": [{ "command": "field.add", "params": { "table": table, "title": "Refused", "kind": "singleSelect", "options": value } }] })).await;
        assert!(message.contains(refused) || message.contains("one of"), "{refused}: {message}");
    }
    // A view's settings, and a column's members.
    let view = starter["views"][0]["id"].as_str().unwrap().to_owned();
    let settings: Vec<(&str, Value)> = vec![
        ("title", json!("Everything")),
        ("kind", json!("grid")),
        (
            "filter",
            json!({ "kind": "group", "conjunction": "or", "children": [{ "kind": "condition", "field": title, "operator": "contains", "value": "a" }, { "kind": "group", "conjunction": "and", "children": [{ "kind": "condition", "field": title, "operator": "isNotEmpty" }] }] }),
        ),
        ("sorts", json!([{ "field": title, "direction": "descending" }])),
        ("groups", json!([{ "field": title, "direction": "ascending" }])),
        ("rowHeight", json!("tall")),
        ("frozenColumnCount", json!(1)),
        ("columns", json!([{ "field": title, "hidden": false, "width": 240 }])),
    ];
    let mut listed_view = listed(&doc, "tableView.set", "");
    listed_view.retain(|member| member != "id");
    assert_eq!(listed_view.len(), settings.len(), "{listed_view:?}");
    for (member, value) in &settings {
        f.run("Forms.ktable", json!([{ "command": "tableView.set", "params": { "id": view, member.to_owned(): value } }])).await;
    }
    for (refused, params) in [
        ("config", json!({ "id": view, "config": { "rowHeight": "short" } })),
        ("frozen", json!({ "id": view, "columns": [{ "field": title, "frozen": true }] })),
        ("sorts[0]", json!({ "id": view, "sorts": [{ "fieldId": title, "direction": "ascending" }] })),
        ("ascending", json!({ "id": view, "sorts": [{ "field": title, "direction": "asc" }] })),
        ("rowHeight", json!({ "id": view, "rowHeight": "huge" })),
    ] {
        let message = f.refused("table_run", json!({ "path": "Forms.ktable", "steps": [{ "command": "tableView.set", "params": params }] })).await;
        assert!(message.contains(refused), "{refused}: {message}");
    }
    // A record's members, and a value of each kind written as it is read.
    let record = json!({ "values": { title.clone(): "Ada" } });
    let added = f.run("Forms.ktable", json!([{ "command": "record.add", "params": { "table": table, "records": [record] } }])).await;
    let id = added["completed"][0]["result"]["ids"][0].clone();
    for (refused, params) in [
        ("values", json!({ "table": table, "values": { title.clone(): "Bob" } })),
        ("record.add {table, records", json!({ "tableId": 1, "records": [{ "values": {} }] })),
        ("name", json!({ "table": table, "records": [{ "values": { "title": "Bob" } }] })),
        ("id", json!({ "table": table, "records": [{ "id": id, "values": {} }] })),
    ] {
        let message = f.refused("table_run", json!({ "path": "Forms.ktable", "steps": [{ "command": "record.add", "params": params }] })).await;
        assert!(message.contains(refused), "{refused}: {message}");
    }
    let message =
        f.refused("table_run", json!({ "path": "Forms.ktable", "steps": [{ "command": "record.set", "params": { "id": id, "values": {} } }] })).await;
    assert!(message.contains("record.set {records: [{id, values}]}"), "{message}");
    // Every agent command refuses a member its schema does not list.
    for command in kition_table_kit::agent_write::COMMANDS {
        let message =
            f.refused("table_run", json!({ "path": "Forms.ktable", "steps": [{ "command": command, "params": { "zzUnknown": 1 } }] })).await;
        assert!(message.contains("zzUnknown"), "{command}: {message}");
    }
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_object_read_and_written_back_is_the_same() {
    for name in corpus() {
        let bytes = std::fs::read(Path::new(CORPUS).join(&name)).unwrap();
        let mut f = Fixture::with_file(&name, &bytes);
        let before = f.inspect(&name).await;
        let mut steps = Vec::new();
        for table in before["tables"].as_array().unwrap() {
            let mut set = json!({ "id": table["id"], "title": table["title"] });
            for key in ["description", "primaryField"] {
                if let Some(value) = table.get(key) {
                    set[key] = value.clone();
                }
            }
            steps.push(json!({ "command": "table.set", "params": set }));
            for field in table["fields"].as_array().unwrap() {
                let mut set: Map<String, Value> = field.as_object().unwrap().clone();
                set.remove("name");
                steps.push(json!({ "command": "field.set", "params": set }));
            }
            for view in table["views"].as_array().unwrap() {
                steps.push(json!({ "command": "tableView.set", "params": view }));
            }
            let records: Vec<Value> = table["records"]["records"].as_array().unwrap().clone();
            if !records.is_empty() {
                // Computed values are read only: what is written back is every other one.
                let computed: Vec<&str> = table["fields"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .filter(|field| matches!(field["kind"].as_str(), Some("formula" | "lookup" | "rollup")))
                    .map(|field| field["id"].as_str().unwrap())
                    .collect();
                let written: Vec<Value> = records
                    .iter()
                    .map(|record| {
                        let mut record = record.clone();
                        record["values"].as_object_mut().unwrap().retain(|key, _| !computed.contains(&key.as_str()));
                        record
                    })
                    .collect();
                steps.push(json!({ "command": "record.set", "params": { "records": written } }));
            }
        }
        for dashboard in before["dashboards"].as_array().unwrap() {
            steps.push(json!({ "command": "dashboard.set", "params": dashboard }));
        }
        for chunk in steps.chunks(40) {
            f.run(&name, Value::Array(chunk.to_vec())).await;
        }
        let after = f.inspect(&name).await;
        assert_eq!(after, before, "{name}: written back as read, it changed");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_closed_command_is_refused_naming_the_one_an_agent_uses() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let closed = manifest["agent"]["editorOnly"].as_object().unwrap();
    let mut f = Fixture::new();
    f.ok("table_create", json!({ "path": "Closed.ktable" })).await;
    for (key, instead) in closed {
        let instead = instead.as_str().unwrap();
        let step = match key.split_once('#') {
            Some((command, param)) => json!({ "command": command, "params": { param: 1 } }),
            None => json!({ "command": key, "params": {} }),
        };
        let message = f.refused("table_run", json!({ "path": "Closed.ktable", "steps": [step] })).await;
        assert!(message.contains("editor's") && message.contains(instead), "{key}: {message}");
    }
    // The kit's own context is refused in one sentence, naming the one way.
    let table = f.inspect("Closed.ktable").await["tables"][0]["id"].clone();
    let at_part = f
        .refused("table_run", json!({ "path": "Closed.ktable", "steps": [{ "command": "file.read", "at": { "part": { "id": table } }, "params": { "table": table } }] }))
        .await;
    // Refused in one sentence: by the kit (`not taken`), or by the host, which knows no part here.
    assert!(at_part.contains("not taken") || at_part.contains("names no part"), "{at_part}");
    let on = f
        .refused(
            "table_run",
            json!({ "path": "Closed.ktable", "steps": [{ "command": "table.set", "on": [table], "params": { "id": table, "title": "T" } }] }),
        )
        .await;
    assert!(on.contains("not taken") || on.contains("`on`"), "{on}");
    let number =
        f.refused("table_run", json!({ "path": "Closed.ktable", "steps": [{ "command": "table.set", "params": { "id": 1, "title": "T" } }] })).await;
    // Refused naming the one form: by the host's schema check (`expected a string (`table:…`)`)
    // before the kit, or by the kit (`table:<id>`).
    assert!(number.contains("table:<id>") || number.contains("`table:…`"), "{number}");
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_call_with_basis_of_two_steps_runs_on_every_file_of_the_corpus() {
    for name in corpus() {
        let bytes = std::fs::read(Path::new(CORPUS).join(&name)).unwrap();
        let mut f = Fixture::with_file(&name, &bytes);
        let seen = f.ok("table_inspect", json!({ "path": name })).await;
        let basis = seen["revision"].clone();
        let table = &seen["details"]["tables"][0];
        let text = table["fields"].as_array().unwrap().iter().find(|field| field["kind"] == "text").unwrap()["id"].as_str().unwrap().to_owned();
        let view = table["views"][0]["id"].clone();
        let mut steps = vec![json!({ "command": "tableView.set", "params": { "id": view, "title": "Renamed" } })];
        steps.push(match table["records"]["records"].as_array().unwrap().first() {
            Some(record) => json!({ "command": "record.set", "params": { "records": [{ "id": record["id"], "values": { text: "Changed" } }] } }),
            None => json!({ "command": "record.add", "params": { "table": table["id"], "records": [{ "values": { text: "Added" } }] } }),
        });
        let answer = f.ok("table_run", json!({ "path": name, "basis": basis, "steps": steps })).await;
        assert!(answer.get("conflict").is_none(), "{name}: {answer}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_corpus_file_opened_and_saved_unchanged_keeps_its_bytes_and_ids() {
    for name in corpus() {
        let bytes = std::fs::read(Path::new(CORPUS).join(&name)).unwrap();
        let doc = TableDocument::open(&name, &bytes).unwrap();
        let saved = doc.save(None).unwrap();
        assert_eq!(saved, bytes, "{name}: saved unchanged, its bytes changed");
        let again = TableDocument::open(&name, &saved).unwrap();
        assert_eq!(again.inspect().unwrap()["tables"], doc.inspect().unwrap()["tables"], "{name}: its ids changed");
    }
}

fn corpus() -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(CORPUS)
        .unwrap()
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.ends_with(".ktable"))
        .collect();
    names.sort();
    assert!(names.len() >= 3, "the corpus holds its files: {names:?}");
    names
}

/// Writes the corpus (`KITION_TABLE_WRITE_CORPUS=1`): tables made through the editor's path, with
/// a field of every kind, linked tables, views with settings, many records and a dashboard.
#[test]
fn corpus_files() {
    if std::env::var_os("KITION_TABLE_WRITE_CORPUS").is_none() {
        return;
    }
    let run = |doc: &mut TableDocument, command: &str, params: Value| {
        doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))["result"].clone()
    };
    // Projects and the people who lead them.
    let mut doc = TableDocument::create("projects.ktable", 0, 0).unwrap();
    run(&mut doc, "table.delete", json!({ "tableId": 1 }));
    let people = run(
        &mut doc,
        "table.add",
        json!({ "title": "People", "name": "people", "fields": [
        { "title": "Name", "name": "name", "kind": "text", "primary": true },
        { "title": "Email", "name": "email", "kind": "text" },
        { "title": "Active", "name": "active", "kind": "checkbox" },
    ] }),
    );
    let people_id = people["id"].as_i64().unwrap();
    for (name, active) in [("Ada", true), ("Grace", true), ("Linus", false)] {
        run(
            &mut doc,
            "record.add",
            json!({ "tableId": people_id, "values": { "name": name, "email": format!("{}@example.com", name.to_lowercase()), "active": active } }),
        );
    }
    let projects = run(
        &mut doc,
        "table.add",
        json!({ "title": "Projects", "name": "projects", "fields": [
        { "title": "Title", "name": "title", "kind": "text", "primary": true },
        { "title": "Status", "name": "status", "kind": "singleSelect", "options": { "choices": [{ "name": "Open", "color": { "preset": "blue" } }, { "name": "Done", "color": { "preset": "green" } }] } },
        { "title": "Budget", "name": "budget", "kind": "number" },
        { "title": "Due", "name": "due", "kind": "date" },
        { "title": "Lead", "name": "lead", "kind": "linkToRecord", "options": { "targetTable": people_id } },
        { "title": "Notes", "name": "notes", "kind": "longText" },
        { "title": "Score", "name": "score", "kind": "rating", "options": { "max": 5 } },
        { "title": "Tags", "name": "tags", "kind": "multiSelect", "options": { "choices": [{ "name": "web" }, { "name": "data" }] } },
        { "title": "Site", "name": "site", "kind": "url" },
        { "title": "Double", "name": "double", "kind": "formula", "formula": "{budget} * 2" },
    ] }),
    );
    let projects_id = projects["id"].as_i64().unwrap();
    let field = |name: &str| projects["fields"].as_array().unwrap().iter().find(|field| field["name"] == name).unwrap()["id"].as_i64().unwrap();
    let lead = field("lead");
    run(
        &mut doc,
        "field.add",
        json!({ "tableId": projects_id, "title": "Lead email", "name": "lead_email", "kind": "lookup", "options": { "linkField": lead, "targetField": people["fields"][1]["id"] } }),
    );
    let ada = run(&mut doc, "record.list", json!({ "tableId": people_id }))["items"][0]["rowKey"].clone();
    for n in 1..=12 {
        run(
            &mut doc,
            "record.add",
            json!({ "tableId": projects_id, "values": {
            "title": format!("Project {n:02}"), "status": if n % 3 == 0 { "Done" } else { "Open" }, "budget": n * 100,
            "due": format!("2027-0{}-1{}", 1 + n % 9, n % 10), "lead": [ada], "notes": "A note\nover two lines", "score": n % 6,
            "tags": if n % 2 == 0 { json!(["web"]) } else { json!(["web", "data"]) }, "site": "https://example.com",
        } }),
        );
    }
    let view = run(&mut doc, "tableView.add", json!({ "tableId": projects_id, "title": "Open work", "kind": "grid" }));
    let view_id = view["id"].as_i64().unwrap();
    run(
        &mut doc,
        "tableView.setFilterTree",
        json!({ "tableId": projects_id, "viewId": view_id, "tree": { "conjunction": "and", "children": [{ "condition": { "fieldId": field("status"), "operator": "is", "value": "Open" } }] } }),
    );
    run(
        &mut doc,
        "tableView.setSorts",
        json!({ "tableId": projects_id, "viewId": view_id, "items": [{ "fieldId": field("due"), "direction": "descending" }] }),
    );
    run(&mut doc, "tableView.setConfig", json!({ "tableId": projects_id, "viewId": view_id, "rowHeight": "medium", "frozenColumnCount": 1 }));
    run(&mut doc, "tableView.setField", json!({ "tableId": projects_id, "viewId": view_id, "fieldId": field("notes"), "hidden": true }));
    run(&mut doc, "tableView.setField", json!({ "tableId": projects_id, "viewId": view_id, "fieldId": field("title"), "width": 260 }));
    let board = run(&mut doc, "tableView.add", json!({ "tableId": projects_id, "title": "Board", "kind": "kanban" }));
    run(
        &mut doc,
        "tableView.setGroups",
        json!({ "tableId": projects_id, "viewId": board["id"], "items": [{ "fieldId": field("status"), "direction": "ascending" }] }),
    );
    run(
        &mut doc,
        "dashboard.set",
        json!({ "dashboardId": "overview", "title": "Overview", "sourceTable": projects_id,
        "widgets": [{ "id": "open", "title": "Open", "kind": "metric", "query": { "aggregation": "count", "filters": [{ "fieldName": "status", "operator": "is", "value": "Open" }] }, "config": { "color": { "preset": "blue" } } },
                    { "id": "by-status", "title": "By status", "kind": "bar", "query": { "aggregation": "count", "groupByFieldName": "status" } }],
        "layout": [{ "widgetId": "open", "x": 0, "y": 0, "width": 3, "height": 2 }, { "widgetId": "by-status", "x": 3, "y": 0, "width": 6, "height": 4 }] }),
    );
    let mut files = vec![("projects.ktable", doc.save(None).unwrap())];
    // A long list: paging, and a rollup over it.
    let mut doc = TableDocument::create("inventory.ktable", 0, 0).unwrap();
    run(&mut doc, "table.delete", json!({ "tableId": 1 }));
    let items = run(
        &mut doc,
        "table.add",
        json!({ "title": "Items", "name": "items", "fields": [
        { "title": "Item", "name": "item", "kind": "text", "primary": true },
        { "title": "Count", "name": "count", "kind": "number" },
        { "title": "In stock", "name": "in_stock", "kind": "checkbox" },
    ] }),
    );
    let items_id = items["id"].as_i64().unwrap();
    for n in 1..=75 {
        run(
            &mut doc,
            "record.add",
            json!({ "tableId": items_id, "values": { "item": format!("Item {n:03}"), "count": n * 3 % 17, "in_stock": n % 4 != 0 } }),
        );
    }
    let shelves = run(
        &mut doc,
        "table.add",
        json!({ "title": "Shelves", "name": "shelves", "fields": [
        { "title": "Shelf", "name": "shelf", "kind": "text", "primary": true },
        { "title": "Holds", "name": "holds", "kind": "linkToRecord", "options": { "targetTable": items_id } },
    ] }),
    );
    let shelves_id = shelves["id"].as_i64().unwrap();
    let holds = shelves["fields"][1]["id"].as_i64().unwrap();
    run(
        &mut doc,
        "field.add",
        json!({ "tableId": shelves_id, "title": "Items held", "name": "items_held", "kind": "rollup", "options": { "linkField": holds, "aggregation": "count" } }),
    );
    let keys: Vec<Value> = run(&mut doc, "record.list", json!({ "tableId": items_id, "limit": 5 }))["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["rowKey"].clone())
        .collect();
    run(&mut doc, "record.add", json!({ "tableId": shelves_id, "values": { "shelf": "A", "holds": keys } }));
    files.push(("inventory.ktable", doc.save(None).unwrap()));
    // The starter table as a new file holds it, with an empty view kept.
    let mut doc = TableDocument::create("starter.ktable", 0, 0).unwrap();
    run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "First", "status": "To do" } }));
    run(&mut doc, "tableView.add", json!({ "tableId": 1, "title": "Gallery", "kind": "gallery" }));
    files.push(("starter.ktable", doc.save(None).unwrap()));
    std::fs::create_dir_all(CORPUS).unwrap();
    for (name, bytes) in files {
        std::fs::write(Path::new(CORPUS).join(name), bytes).unwrap();
    }
}

/// regressions/issue-create-takes-no-size: a table document has no size of its own, so `table_create` lists no
/// `size` and refuses one (`agent.createSize: false`); it took one and made the same file.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_table_takes_no_size() {
    let mut f = Fixture::new();
    let create = tools::offered(&f.kits).into_iter().find(|tool| tool.name == "table_create").unwrap();
    assert!(create.input_schema["properties"].get("size").is_none(), "{}", create.input_schema);
    let refused = f.refused("table_create", json!({ "path": "Wide.ktable", "size": { "width": 1280, "height": 720 } })).await;
    assert!(refused.contains("no size of their own") && refused.contains("Nothing was created"), "{refused}");
    assert!(!f.workspace.path().join("Wide.ktable").exists());
    f.ok("table_create", json!({ "path": "Wide.ktable" })).await;
    f.shutdown().await;
}
