//! The agent-facing schemas (`agent.rs`) against what the commands really take and answer:
//! every command is run on a real document with params valid against its `inputSchema`, and every
//! answer, errors included (A18), validates against its `outputSchema`.

use std::collections::BTreeSet;

use base64::Engine as _;
use kition_kit::KitDocument;
use serde_json::{Value, json};

use crate::TableDocument;
use crate::agent::{commands_json, input_json_schema, input_schema, output_schema, to_json_schema};

/// `agent/commands.json`, which ships beside `kit.json`.
const COMMANDS_FILE: &str = include_str!("../../../agent/commands.json");

fn validator(schema: &Value) -> jsonschema::Validator {
    jsonschema::validator_for(schema).unwrap_or_else(|error| panic!("not a valid JSON Schema ({error}): {schema}"))
}

fn assert_valid(schema: &Value, value: &Value, what: &str) {
    let validator = validator(schema);
    let errors: Vec<String> = validator.iter_errors(value).map(|error| format!("{error} at {}", error.instance_path())).collect();
    assert!(errors.is_empty(), "{what}: {errors:?}\nvalue: {value}");
}

/// The keys of `value` that `schema` (JSON Schema) does not name, as paths: an output schema
/// describes the real answer key by key, wherever it lists an object's
/// properties. An object without listed properties (a record's values, a field's options) is an
/// open map.
fn undeclared(schema: &Value, value: &Value, at: &str, out: &mut Vec<String>) {
    if let Some(branches) = schema.get("oneOf").and_then(Value::as_array) {
        let found: Vec<Vec<String>> = branches
            .iter()
            .filter(|branch| validator(branch).is_valid(value))
            .map(|branch| {
                let mut inner = Vec::new();
                undeclared(branch, value, at, &mut inner);
                inner
            })
            .collect();
        if !found.iter().any(Vec::is_empty) {
            out.extend(found.into_iter().next().unwrap_or_default());
        }
        return;
    }
    match value {
        Value::Object(map) => {
            let Some(properties) = schema.get("properties").and_then(Value::as_object) else { return };
            for (key, inner) in map {
                match properties.get(key) {
                    Some(node) => undeclared(node, inner, &format!("{at}.{key}"), out),
                    None => out.push(format!("{at}.{key}")),
                }
            }
        }
        Value::Array(items) => {
            if let Some(node) = schema.get("items") {
                for (index, item) in items.iter().enumerate() {
                    undeclared(node, item, &format!("{at}[{index}]"), out);
                }
            }
        }
        _ => {}
    }
}

/// The error result an MCP binding answers for a failed command (A18), as Kition's kit tools do.
fn error_result(message: &str) -> Value {
    json!({ "error": { "code": "command-failed", "message": message } })
}

struct Runner {
    doc: TableDocument,
    ran: BTreeSet<String>,
}

impl Runner {
    /// Runs `command`: its params must be valid against the input schema, and its answer (or the
    /// error result) against the output schema. Answers the result, or the error message.
    fn run(&mut self, command: &str, params: Value) -> Result<Value, String> {
        let input = input_json_schema(command).unwrap_or_else(|| panic!("{command} has no input schema"));
        assert_valid(&input, &params, &format!("{command} params"));
        let output = to_json_schema(&output_schema(command).unwrap_or_else(|| panic!("{command} has no output schema")));
        self.ran.insert(command.to_owned());
        let before = self.doc.saved_bytes().unwrap();
        match self.doc.execute(command, params) {
            Ok(answer) => {
                assert_valid(&output, &answer, &format!("{command} answer"));
                let mut unnamed = Vec::new();
                undeclared(&output, &answer, command, &mut unnamed);
                assert!(unnamed.is_empty(), "{command}: the output schema does not name {unnamed:?}\nanswer: {answer}");
                Ok(answer["result"].clone())
            }
            Err(message) => {
                assert_valid(&output, &error_result(&message), &format!("{command} error"));
                assert_eq!(self.doc.saved_bytes().unwrap(), before, "{command} failed and changed the file");
                Err(message)
            }
        }
    }

    fn ok(&mut self, command: &str, params: Value) -> Value {
        self.run(command, params).unwrap_or_else(|message| panic!("{command}: {message}"))
    }
}

#[test]
fn every_command_has_a_valid_parameter_and_output_schema() {
    let doc = TableDocument::create("Tasks.ktable", 640, 420).unwrap();
    for command in doc.editor_commands() {
        let schema = command.schema.clone().unwrap_or_else(|| panic!("{} has no schema", command.id));
        assert_eq!(Some(&schema), input_schema(&command.id).as_ref());
        kition_kit::schema::validate(&schema).unwrap_or_else(|error| panic!("{}: {error}", command.id));
        let output = output_schema(&command.id).unwrap_or_else(|| panic!("{} has no output schema", command.id));
        kition_kit::schema::validate(&json!({ "output": output })).unwrap_or_else(|error| panic!("{} output: {error}", command.id));
        validator(&input_json_schema(&command.id).unwrap());
        let output = to_json_schema(&output);
        validator(&output);
        assert!(output.get("required").is_none(), "{}: an output schema requires nothing, so errors validate (A18)", command.id);
        assert_valid(&output, &error_result("boom"), &command.id);
        assert_valid(&output, &json!({ "error": { "code": "not-allowed", "message": "no", "index": 0, "retryable": false } }), &command.id);
        let bad = json!({ "error": { "code": "oops", "message": "no" } });
        assert!(!validator(&output).is_valid(&bad), "{}: an unknown error code is refused", command.id);
    }
}

#[test]
fn the_ids_and_bodies_come_from_the_request_types() {
    let records = input_schema("record.set").unwrap();
    assert_eq!(records["tableId"]["required"], true);
    // An id parameter takes the local integer or the stable id a receipt shows (one id space).
    assert_eq!(records["recordId"]["oneOf"], json!([{ "type": "integer" }, { "type": "string" }]));
    assert_eq!(records["values"]["type"], "object");
    assert_eq!(records["values"]["additionalProperties"], true);
    let transact = input_schema("edit.transact").unwrap();
    assert_eq!(transact["ops"]["required"], true);
    let op = &transact["ops"]["items"];
    let names: Vec<&str> = op["oneOf"].as_array().unwrap().iter().map(|branch| branch["properties"]["op"]["enum"][0].as_str().unwrap()).collect();
    assert_eq!(names, ["cells.set", "records.create", "records.delete", "records.move", "fields.move"]);
    let filter = input_schema("tableView.setFilterTree").unwrap();
    assert_eq!(filter["tree"]["properties"]["conjunction"]["type"], "string");
    assert_eq!(input_schema("recordLink.list").unwrap()["fieldId"]["required"], true);
    assert_eq!(input_schema("attachment.get").unwrap()["hash"]["type"], "string");
    assert!(input_schema("record.add").unwrap().get("asOrigin").is_some());
    assert!(input_schema("record.list").unwrap().get("asOrigin").is_none(), "reads write nothing");
    assert_eq!(input_schema("edit.undo").unwrap()["scope"]["enum"], json!(["person", "agent"]), "whose step (M12a)");
    assert_eq!(input_schema("table.nope"), None);
}

#[test]
fn the_shipped_commands_file_is_the_generated_one_and_lists_only_an_agents_commands() {
    let doc = TableDocument::create("Tasks.ktable", 640, 420).unwrap();
    let generated = format!("{}\n", serde_json::to_string_pretty(&commands_json(&doc.commands())).unwrap());
    if std::env::var_os("KITION_TABLE_WRITE_COMMANDS").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/../../agent/commands.json"), &generated).unwrap();
        return;
    }
    assert!(
        COMMANDS_FILE == generated,
        "agent/commands.json is stale: run KITION_TABLE_WRITE_COMMANDS=1 cargo test -p kition-table-kit shipped_commands_file"
    );
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    assert_eq!(manifest["agent"]["prefix"], crate::agent::TOOL_PREFIX);
    let file: Value = serde_json::from_str(COMMANDS_FILE).unwrap();
    let listed: Vec<&str> = file["commands"].as_array().unwrap().iter().map(|entry| entry["command"].as_str().unwrap()).collect();
    assert_eq!(listed.len(), doc.commands().iter().filter(|command| crate::agent_gate::allowed(&command.id)).count());
    // `file.get` (once listed as `table_file_get`) is the editor's now: the file does not offer it,
    // and an agent's call of it is refused naming the kept way.
    assert!(file["commands"].as_array().unwrap().iter().all(|entry| entry["tool"] != "table_file_get"));
    let refusal = crate::agent_gate::refuse_outside("file.get").unwrap_err();
    assert!(refusal.contains("table_inspect"), "{refusal}");
    // No command `agent.editorOnly` closes is offered (platform K21).
    for closed in manifest["agent"]["editorOnly"].as_object().unwrap().keys().filter(|key| !key.contains('#')) {
        assert!(!listed.contains(&closed.as_str()), "{closed} is closed to agents but agent/commands.json offers it");
    }
}

/// `bindings/wasm/src/commands.json`: the complete catalogue (every command, its parameters and its
/// answer), which the vocabulary check reads.
const CATALOGUE_FILE: &str = include_str!("commands.json");

#[test]
fn the_committed_catalogue_is_every_command_the_engine_declares() {
    let doc = TableDocument::create("Tasks.ktable", 640, 420).unwrap();
    let commands = doc.commands();
    let generated = format!("{}\n", serde_json::to_string_pretty(&crate::agent::catalogue_json(&commands)).unwrap());
    if std::env::var_os("KITION_TABLE_WRITE_COMMANDS").is_some() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/src/commands.json"), &generated).unwrap();
        return;
    }
    assert!(
        CATALOGUE_FILE == generated,
        "bindings/wasm/src/commands.json is stale: run KITION_TABLE_WRITE_COMMANDS=1 cargo test -p kition-table-kit committed_catalogue"
    );
    let file: Value = serde_json::from_str(CATALOGUE_FILE).unwrap();
    let listed = file.as_object().unwrap();
    assert_eq!(listed.len(), commands.len(), "one entry per command");
    for command in &commands {
        let entry = &listed[&command.id];
        assert!(entry["params"].is_object(), "{} has no parameters", command.id);
        assert!(entry["output"].is_object(), "{} has no answer", command.id);
        assert_eq!(entry["agent"], crate::agent_gate::allowed(&command.id), "{}", command.id);
    }
}

#[test]
fn empty_params_answer_a_result_or_an_error_and_leave_the_file() {
    // A36: every command called with `{}` answers a typed error or a result, never a crash.
    let ids: Vec<String> = TableDocument::create("Tasks.ktable", 640, 420).unwrap().editor_commands().into_iter().map(|command| command.id).collect();
    for id in ids {
        let mut runner = Runner { doc: TableDocument::create("Tasks.ktable", 640, 420).unwrap(), ran: BTreeSet::new() };
        let input = input_json_schema(&id).unwrap();
        if validator(&input).is_valid(&json!({})) {
            let _ = runner.run(&id, json!({}));
        } else {
            // Params the schema refuses still answer an error the output schema accepts.
            let output = to_json_schema(&output_schema(&id).unwrap());
            let before = runner.doc.saved_bytes().unwrap();
            match runner.doc.execute(&id, json!({})) {
                Ok(answer) => assert_valid(&output, &answer, &id),
                Err(message) => {
                    assert_valid(&output, &error_result(&message), &id);
                    assert_eq!(runner.doc.saved_bytes().unwrap(), before, "{id} failed and changed the file");
                }
            }
        }
    }
}

#[test]
fn real_answers_and_errors_of_every_command_match_their_schemas() {
    let mut r = Runner { doc: TableDocument::create("Tasks.ktable", 640, 420).unwrap(), ran: BTreeSet::new() };
    let document = r.ok("file.get", json!({}));
    let table = document["tables"][0]["id"].as_i64().unwrap();
    let primary = document["tables"][0]["primaryField"].as_i64().unwrap();
    let title = document["tables"][0]["fields"].as_array().unwrap().iter().find(|field| field["id"].as_i64() == Some(primary)).unwrap()["name"]
        .as_str()
        .unwrap()
        .to_owned();
    r.ok("table.list", json!({}));

    let other =
        r.ok("table.add", json!({ "title": "People", "fields": [{ "title": "Name", "kind": "text", "primary": true }] }))["id"].as_i64().unwrap();
    r.ok("table.set", json!({ "tableId": other, "title": "Persons", "description": "Who" }));
    r.ok("field.list", json!({ "tableId": table }));
    let score = r.ok("field.add", json!({ "tableId": table, "title": "Score", "kind": "number" }))["id"].as_i64().unwrap();
    r.ok("field.set", json!({ "tableId": table, "fieldId": score, "title": "Points" }));
    let copy = r.ok("field.duplicate", json!({ "tableId": table, "fieldId": score }))["id"].as_i64().unwrap();
    r.ok("field.delete", json!({ "tableId": table, "fieldId": copy }));
    let _ = r.run("field.linkCandidates", json!({ "tableId": table, "fieldId": primary, "q": "a", "limit": 5 }));

    r.ok("tableView.list", json!({ "tableId": table }));
    let view = r.ok("tableView.add", json!({ "tableId": table, "title": "Board", "kind": "grid" }))["id"].as_i64().unwrap();
    r.ok("tableView.set", json!({ "tableId": table, "viewId": view, "title": "Main" }));
    r.ok("tableView.getFilterTree", json!({ "tableId": table, "viewId": view }));
    r.ok(
        "tableView.setFilterTree",
        json!({ "tableId": table, "viewId": view, "tree": { "conjunction": "and", "children": [{ "condition": { "fieldId": primary, "operator": "isNotEmpty", "value": null } }] } }),
    );
    r.ok("tableView.getSorts", json!({ "tableId": table, "viewId": view }));
    r.ok("tableView.setSorts", json!({ "tableId": table, "viewId": view, "items": [{ "fieldId": primary, "direction": "ascending" }] }));
    r.ok("tableView.getGroups", json!({ "tableId": table, "viewId": view }));
    r.ok("tableView.setGroups", json!({ "tableId": table, "viewId": view, "items": [{ "fieldId": primary, "direction": "descending" }] }));
    r.ok("tableView.setConfig", json!({ "tableId": table, "viewId": view, "rowHeight": "short", "frozenColumnCount": 1 }));
    r.ok("tableView.listFields", json!({ "tableId": table, "viewId": view }));
    r.ok("tableView.setField", json!({ "tableId": table, "viewId": view, "fieldId": score, "hidden": true, "width": 120 }));

    let record = r.ok("record.add", json!({ "tableId": table, "values": { title.clone(): "Write the plan" } }));
    let (record_id, row_key) = (record["id"].as_i64().unwrap(), record["rowKey"].as_str().unwrap().to_owned());
    r.ok("record.set", json!({ "tableId": table, "recordId": record_id, "values": { title.clone(): "Ship it" } }));
    r.ok("record.list", json!({ "tableId": table, "limit": 10, "offset": 0 }));
    r.ok("record.history", json!({ "tableId": table, "recordId": record_id }));
    r.ok("record.bulkCopy", json!({ "tableId": table, "rowKeys": [row_key.clone()], "targetPosition": 0 }));
    let _ = r.run("recordLink.list", json!({ "tableId": table, "recordId": record_id, "fieldId": primary }));
    let _ = r.run("recordLink.replace", json!({ "tableId": table, "recordId": record_id, "fieldId": primary, "targetRowKeys": [] }));
    let _ = r.run("recordLink.delete", json!({ "tableId": table, "recordId": record_id, "fieldId": primary, "targetRowKeys": [] }));

    r.ok("file.importCsv", json!({ "tableId": table, "content": format!("{title}\nFrom CSV\n") }));
    r.ok("file.export", json!({ "format": "csv", "tableId": table }));
    r.ok("file.export", json!({ "format": "md" }));
    assert!(r.run("file.export", json!({ "format": "csv", "tableId": 999 })).is_err());
    r.ok(
        "edit.transact",
        json!({ "ops": [{ "op": "cells.set", "tableId": table, "records": [{ "rowKey": row_key, "values": { title.clone(): "Edited" } }] }] }),
    );
    r.ok(
        "edit.transact",
        json!({ "ops": [{ "op": "records.create", "tableId": table, "at": { "after": row_key }, "records": [{ title.clone(): "Next" }] }] }),
    );
    r.ok("history.state", json!({}));
    r.ok("history.undo", json!({}));
    r.ok("history.redo", json!({}));
    r.ok("edit.undo", json!({}));
    r.ok("edit.redo", json!({}));

    r.ok("dashboard.set", json!({ "dashboardId": "d1", "title": "Overview", "order": 1, "sourceTable": table, "layout": [], "widgets": [{ "id": "w1", "kind": "metric" }] }));
    r.ok("dashboard.list", json!({}));
    r.ok("dashboard.delete", json!({ "dashboardId": "d1" }));

    let data = base64::engine::general_purpose::STANDARD.encode(b"hello");
    let attachment = r.ok("attachment.add", json!({ "tableId": table, "name": "note.txt", "mimeType": "text/plain", "data": data }));
    let hash = attachment["url"].as_str().unwrap().trim_start_matches("kition-blob:").to_owned();
    r.ok("attachment.get", json!({ "hash": hash }));

    let csv = base64::engine::general_purpose::STANDARD.encode("Name,Age\nAda,36\n");
    let _ = r.run("file.previewImport", json!({ "fileName": "people.csv", "content": csv }));
    let _ = r.run(
        "file.runImport",
        json!({ "fileName": "people.csv", "content": csv, "writeMode": "append", "schemaMode": "create", "target": { "kind": "existingTable", "tableId": other } }),
    );
    let _ = r.run("ai.prepare", json!({ "tableId": table, "fieldId": primary, "recordId": record_id }));
    let _ = r
        .run("ai.apply", json!({ "tableId": table, "fieldId": primary, "recordId": record_id, "results": [{ "recordId": record_id, "text": "x" }] }));
    r.ok("change.list", json!({ "version": "" }));
    r.ok("file.read", json!({ "tableId": table, "limit": 1 }));
    assert!(r.run("file.read", json!({ "viewId": 999 })).is_err());
    let typed = format!("table:{}", r.doc.file().tool_id(kition_table_file::ObjectKind::Table, table).unwrap());
    r.ok("file.render", json!({ "target": { "objectId": typed }, "scale": 2 }));
    r.ok("file.outline", json!({}));
    r.ok("file.inspect", json!({}));
    r.ok("file.properties", json!({}));
    r.ok("file.properties", json!({ "set": {} }));
    assert!(r.run("file.properties", json!({ "set": { "title": "No" } })).is_err());
    // No file is lent here: the import fails and leaves the file as it was.
    assert!(r.run("file.import", json!({ "path": "people.csv" })).is_err());
    r.ok("preview.show", json!({ "tableId": table }));
    assert!(r.run("preview.show", json!({ "viewId": 999 })).is_err());

    // Errors: a missing table, a bad op, a missing record; each validates and leaves the file.
    assert!(r.run("field.list", json!({ "tableId": 999 })).is_err());
    assert!(r.run("record.set", json!({ "tableId": table, "recordId": 999, "values": {} })).is_err());
    assert!(r.run("edit.transact", json!({ "ops": [] })).is_err());
    assert!(r.run("change.list", json!({ "version": "not base64!" })).is_err());
    assert!(r.run("file.render", json!({ "target": { "objectId": "table:none" } })).is_err());

    let spare = r.ok("record.add", json!({ "tableId": table, "values": { title.clone(): "Spare" } }))["rowKey"].as_str().unwrap().to_owned();
    r.ok("record.bulkDelete", json!({ "tableId": table, "rowKeys": [spare] }));
    r.ok("record.delete", json!({ "tableId": table, "recordId": record_id }));
    r.ok("tableView.delete", json!({ "tableId": table, "viewId": view }));
    r.ok("table.delete", json!({ "tableId": other }));

    let all: BTreeSet<String> = r.doc.editor_commands().into_iter().map(|command| command.id).collect();
    let missing: Vec<&String> = all.difference(&r.ran).collect();
    assert!(missing.is_empty(), "commands never run: {missing:?}");
}

/// The answers the run above meets only as errors (links, AI fields, an import), answered for real
/// and described key by key.
#[test]
fn link_ai_and_import_answers_match_their_schemas_key_by_key() {
    let mut r = Runner { doc: TableDocument::create("Tasks.ktable", 640, 420).unwrap(), ran: BTreeSet::new() };
    let people = r.ok("table.add", json!({ "title": "People", "fields": [{ "title": "Name", "kind": "text", "primary": true }] }));
    let people_id = people["id"].as_i64().unwrap();
    let ada = r.ok("record.add", json!({ "tableId": people_id, "values": { "name": "Ada" } }))["rowKey"].as_str().unwrap().to_owned();
    let owner = r.ok("field.add", json!({ "tableId": 1, "title": "Owner", "kind": "linkToRecord", "options": { "targetTable": people_id } }));
    let owner_id = owner["id"].as_i64().unwrap();
    let task = r.ok("record.add", json!({ "tableId": 1, "values": { "title": "Plan" } }))["id"].as_i64().unwrap();
    r.ok("recordLink.replace", json!({ "tableId": 1, "recordId": task, "fieldId": owner_id, "targetRowKeys": [ada] }));
    r.ok("recordLink.list", json!({ "tableId": 1, "recordId": task, "fieldId": owner_id }));
    r.ok("field.linkCandidates", json!({ "tableId": 1, "fieldId": owner_id, "q": "A" }));
    r.ok("recordLink.delete", json!({ "tableId": 1, "recordId": task, "fieldId": owner_id, "targetRowKeys": [ada] }));

    let summary = r.ok(
        "field.add",
        json!({ "tableId": 1, "title": "Summary", "kind": "ai", "options": { "aiConfig": { "kind": "summarize", "sourceField": 1 } } }),
    )["id"]
        .as_i64()
        .unwrap();
    r.ok("ai.prepare", json!({ "tableId": 1, "fieldId": summary, "recordId": task }));
    r.ok("ai.prepare", json!({ "tableId": 1, "fieldId": summary, "recordIds": [task] }));
    r.ok("ai.apply", json!({ "tableId": 1, "fieldId": summary, "recordId": task, "results": [{ "recordId": task, "text": "A plan." }] }));
    r.ok(
        "ai.apply",
        json!({ "tableId": 1, "fieldId": summary, "results": [{ "recordId": task, "text": "A plan." }, { "recordId": 999, "error": "no" }] }),
    );

    let csv = base64::engine::general_purpose::STANDARD.encode("Name,Age\nAda,36\nGrace,45\n");
    r.ok("file.previewImport", json!({ "fileName": "people.csv", "content": csv }));
    r.ok(
        "file.runImport",
        json!({ "fileName": "people.csv", "content": csv, "writeMode": "append", "schemaMode": "auto", "target": { "kind": "newTable", "tableTitle": "Imported" } }),
    );
    r.ok(
        "file.runImport",
        json!({ "fileName": "people.csv", "content": csv, "writeMode": "append", "schemaMode": "auto", "target": { "kind": "existingTable", "tableId": people_id } }),
    );
}

/// Every command says what it does and every reading command declares what it answers
/// (kition-sdk `check_commands`).
#[test]
fn every_command_is_described() {
    let doc = TableDocument::create("Tasks.ktable", 640, 420).unwrap();
    kition_kit::testing::check_commands(&doc.editor_commands(), &[]).unwrap();
}

/// The kit's own check is an allow-list (the agent interface standard, kition-sdk
/// `docs/standards/agent-interface.md`, test T8): every engine command is in exactly one of the
/// agent's commands, the shared commands (`agent_gate::SHARED`, listed by name) and
/// `agent.editorOnly`; an agent's call of anything else is refused by the kit, naming the one way
/// where `agent.editorOnly` names it.
#[test]
fn every_engine_command_is_in_exactly_one_of_three_sets_and_the_kit_refuses_an_agent_the_rest() {
    use std::sync::Arc;

    use kition_kit::dispatch::{Gate, Refusal, Role, with_gate};

    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let closed: Vec<(String, String)> = manifest["agent"]["editorOnly"]
        .as_object()
        .unwrap()
        .iter()
        .filter(|(key, _)| !key.contains('#'))
        .map(|(key, instead)| (key.clone(), instead.as_str().unwrap().to_owned()))
        .collect();
    let mut doc = TableDocument::create("Tasks.ktable", 640, 420).unwrap();
    let commands: Vec<String> = doc.commands().into_iter().map(|command| command.id).collect();
    for id in &commands {
        let sets = [
            crate::agent_write::COMMANDS.contains(&id.as_str()),
            crate::agent_gate::SHARED.contains(&id.as_str()),
            closed.iter().any(|(key, _)| key == id),
        ];
        assert_eq!(sets.iter().filter(|listed| **listed).count(), 1, "`{id}` is in {sets:?} (agent's, shared, editorOnly)");
    }
    let listed = crate::agent_write::COMMANDS
        .iter()
        .copied()
        .chain(crate::agent_gate::SHARED.iter().copied())
        .chain(closed.iter().map(|(key, _)| key.as_str()));
    for id in listed {
        assert!(commands.iter().any(|command| command == id), "`{id}` is listed but is no command");
    }

    // An agent's call, gated as a host gates it (this gate lets everything through: the kit's
    // own check is what refuses).
    struct Agent;
    impl Gate for Agent {
        fn role(&self) -> Role {
            Role::Agent
        }
        fn check(&self, _command: &str, _params: &Value) -> Result<(), Refusal> {
            Ok(())
        }
    }
    with_gate(Arc::new(Agent), || {
        for (id, instead) in &closed {
            let before = doc.save(None).unwrap();
            let error = doc.execute(id, json!({})).unwrap_err();
            assert!(error.contains("editor's") && error.contains(instead.as_str()), "{id}: {error}");
            assert_eq!(doc.save(None).unwrap(), before, "{id}");
        }
        let error = doc.execute("table.someLaterCommand", json!({})).unwrap_err();
        assert!(error.contains("unknown command") && error.contains("table_commands"), "{error}");
        doc.execute("file.inspect", json!({})).unwrap();
        doc.execute("table.add", json!({ "title": "Added" })).unwrap();
    });
}

/// The answers of an agent's commands (`agent_write::COMMANDS`, in the form an agent writes) against
/// their output declarations: each command runs for real as an agent's call, and its answer
/// validates and names no member the declaration leaves out; a failed call's error validates too
/// (A18).
#[test]
fn every_agent_command_answers_what_it_declares() {
    use std::sync::Arc;

    use kition_kit::dispatch::{Gate, Refusal, Role, with_gate};
    use kition_kit::host::set_root;

    struct Agent;
    impl Gate for Agent {
        fn role(&self) -> Role {
            Role::Agent
        }
        fn check(&self, _command: &str, _params: &Value) -> Result<(), Refusal> {
            Ok(())
        }
    }

    let dir = std::env::temp_dir().join(format!("kition-table-answers-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("Answers-import.csv"), "Name,Age\nAda,36\nGrace,45\n").unwrap();
    set_root(Some(dir.clone()));
    let mut doc = TableDocument::create("Tasks.ktable", 640, 420).unwrap();
    let mut ran = BTreeSet::new();
    let mut run = |command: &str, params: Value| -> Result<Value, String> {
        let declared = crate::agent_write::output_schema(command).unwrap_or_else(|| panic!("{command} declares no answer"));
        kition_kit::schema::validate(&json!({ "output": declared })).unwrap_or_else(|error| panic!("{command} output: {error}"));
        let output = to_json_schema(&declared);
        assert!(output.get("required").is_none(), "{command}: an answer requires nothing, so errors validate (A18)");
        ran.insert(command.to_owned());
        let before = doc.saved_bytes().unwrap();
        match with_gate(Arc::new(Agent), || doc.execute(command, params.clone())) {
            Ok(answer) => {
                assert_valid(&output, &answer, &format!("{command} answer"));
                let mut unnamed = Vec::new();
                undeclared(&output, &answer, command, &mut unnamed);
                assert!(unnamed.is_empty(), "{command}: the output declaration does not name {unnamed:?}\nanswer: {answer}");
                Ok(answer)
            }
            Err(message) => {
                assert_valid(&output, &error_result(&message), &format!("{command} error"));
                assert_eq!(doc.saved_bytes().unwrap(), before, "{command} failed and changed the file");
                Err(message)
            }
        }
    };
    let ok = |answer: Result<Value, String>, what: &str| answer.unwrap_or_else(|message| panic!("{what}: {message}"));
    let id = |answer: &Value| answer["id"].as_str().unwrap().to_owned();

    let people = ok(
        run(
            "table.add",
            json!({ "title": "People", "description": "Who", "fields": [{ "title": "Name" }, { "title": "Age", "kind": "number" }], "views": [{ "title": "All" }] }),
        ),
        "table.add",
    );
    let table = id(&people);
    let name = people["fields"][0]["id"].as_str().unwrap().to_owned();
    ok(run("table.set", json!({ "id": table, "title": "Persons" })), "table.set");
    let state = ok(
        run(
            "field.add",
            json!({ "table": table, "title": "State", "kind": "singleSelect", "options": { "choices": [{ "name": "Open", "color": { "preset": "green" } }, { "name": "Done" }] } }),
        ),
        "field.add",
    );
    ok(
        run(
            "field.add",
            json!({ "table": table, "title": "Go", "kind": "button", "options": { "label": "Open", "action": { "kind": "openUrl", "url": "https://example.com" } } }),
        ),
        "field.add button",
    );
    ok(
        run(
            "field.add",
            json!({ "table": table, "title": "Summary", "kind": "ai", "options": { "aiConfig": { "kind": "summarize", "sourceField": name, "maxWords": 40 } } }),
        ),
        "field.add ai",
    );
    ok(run("field.set", json!({ "id": id(&state), "title": "Status" })), "field.set");
    let copy = ok(run("field.duplicate", json!({ "id": id(&state) })), "field.duplicate");
    ok(run("field.move", json!({ "ids": [id(&copy)], "before": id(&state) })), "field.move");
    ok(run("field.delete", json!({ "id": id(&copy) })), "field.delete");
    let view = ok(
        run(
            "tableView.add",
            json!({
                "table": table, "title": "Board", "kind": "grid",
                "filter": { "kind": "group", "conjunction": "and", "children": [
                    { "kind": "condition", "field": name, "operator": "isNotEmpty" },
                    { "kind": "group", "conjunction": "or", "children": [{ "kind": "condition", "field": name, "operator": "contains", "value": "a" }] },
                ] },
                "sorts": [{ "field": name, "direction": "ascending" }], "groups": [{ "field": id(&state), "direction": "descending" }],
                "rowHeight": "short", "frozenColumnCount": 1, "columns": [{ "field": name, "width": 220 }, { "field": id(&state), "hidden": true }],
            }),
        ),
        "tableView.add",
    );
    ok(run("tableView.set", json!({ "id": id(&view), "title": "Main" })), "tableView.set");
    let added = ok(
        run("record.add", json!({ "table": table, "records": [{ "values": { name.clone(): "Ada" } }, { "values": { name.clone(): "Grace" } }] })),
        "record.add",
    );
    let (ada, grace) = (added["ids"][0].as_str().unwrap().to_owned(), added["ids"][1].as_str().unwrap().to_owned());
    ok(run("record.set", json!({ "records": [{ "id": ada, "values": { name.clone(): "Ada L" } }] })), "record.set");
    let copies = ok(run("record.duplicate", json!({ "ids": [ada] })), "record.duplicate");
    ok(run("record.move", json!({ "ids": [grace], "before": ada })), "record.move");
    let history = ok(run("record.history", json!({ "id": ada, "limit": 1 })), "record.history");
    assert!(history["next"].is_object(), "a page with more after it names the next call: {history}");
    ok(run("record.history", history["next"]["params"].clone()), "record.history next");
    let page = ok(run("file.read", json!({ "table": table, "limit": 1 })), "file.read");
    assert!(page["next"].is_object(), "{page}");
    ok(run("file.read", page["next"]["params"].clone()), "file.read next");
    ok(run("file.read", json!({ "view": id(&view) })), "file.read view");
    ok(run("record.delete", json!({ "ids": [copies["ids"][0].clone()] })), "record.delete");
    let data = base64::engine::general_purpose::STANDARD.encode(b"hello");
    let attachment =
        ok(run("attachment.add", json!({ "table": table, "name": "note.txt", "mimeType": "text/plain", "data": data })), "attachment.add");
    ok(run("attachment.get", json!({ "hash": attachment["sha256"] })), "attachment.get");
    ok(run("file.import", json!({ "path": "Answers-import.csv" })), "file.import");
    ok(run("file.import", json!({ "path": "Answers-import.csv", "table": table, "writeMode": "append" })), "file.import append");
    let dashboard = ok(
        run(
            "dashboard.add",
            json!({
                "title": "Overview", "sourceTable": table,
                "widgets": [
                    { "id": "widget:count", "title": "People", "kind": "metric", "query": { "aggregation": "count" }, "config": { "valueLabel": "people", "color": { "preset": "blue" } } },
                    { "id": "widget:by-state", "title": "By status", "kind": "bar", "query": { "aggregation": "count", "groupByField": id(&state), "filters": [{ "field": name, "operator": "isNotEmpty" }] } },
                ],
                "layout": [{ "widgetId": "widget:count", "x": 0, "y": 0, "width": 2, "height": 2 }, { "widgetId": "widget:by-state", "x": 2, "y": 0, "width": 4, "height": 3 }],
            }),
        ),
        "dashboard.add",
    );
    ok(run("dashboard.set", json!({ "id": id(&dashboard), "title": "Summary" })), "dashboard.set");
    ok(run("dashboard.delete", json!({ "id": id(&dashboard) })), "dashboard.delete");
    ok(run("tableView.delete", json!({ "id": id(&view) })), "tableView.delete");
    ok(run("edit.undo", json!({})), "edit.undo");
    ok(run("edit.redo", json!({})), "edit.redo");
    ok(run("table.delete", json!({ "id": table })), "table.delete");
    // Failed calls answer an error the declarations take, and change nothing.
    assert!(run("file.read", json!({ "table": "table:none" })).is_err());
    assert!(run("attachment.get", json!({ "hash": "0".repeat(64) })).is_err());
    assert!(run("field.add", json!({ "table": "table:none", "title": "X" })).is_err());
    set_root(None);
    let _ = std::fs::remove_dir_all(&dir);

    let missing: Vec<&&str> = crate::agent_write::COMMANDS.iter().filter(|command| !ran.contains(**command)).collect();
    assert!(missing.is_empty(), "agent commands never run: {missing:?}");
    // The catalogue publishes these declarations, not a word about them.
    for command in TableDocument::create("Tasks.ktable", 0, 0).unwrap().commands() {
        if crate::agent_write::offered(&command.id) {
            assert_eq!(command.output_schema, crate::agent_write::output_schema(&command.id), "{}", command.id);
        }
    }
}
