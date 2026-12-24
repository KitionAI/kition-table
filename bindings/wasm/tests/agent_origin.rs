//! An agent's step in the open editor (`executeAs` with an `agent` origin, a model batch's command
//! as the agent) is an agent's call though no host gate is set: it takes the form the catalogue
//! publishes, answers in it, and is refused the editor's commands (`agent.editorOnly`). The
//! person's calls and a host's (a `system` origin) keep the editor's form
//! (regressions/issue-agent-origin-form).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use kition_kit::dispatch::{Gate, Refusal, Role, with_gate};
use kition_table_kit::{KitDocument, Origin, TableDocument};
use serde_json::{Value, json};

/// The origin the editor gives an agent's step (`useKitSession`'s `ai/run`).
fn agent() -> Origin {
    Origin::agent("ada").with_label("ai/run")
}

fn as_agent(doc: &mut TableDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute_as(command, params, &agent())
}

fn person(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))["result"].clone()
}

/// A document with the records "One" and "Two", and as the agent reads them: the table's id, its
/// title field's and the records'.
fn document() -> (TableDocument, String, String, Vec<String>) {
    let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    for title in ["One", "Two"] {
        person(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": title } }));
    }
    let table = doc.inspect().unwrap()["tables"][0].clone();
    let text = |value: &Value| value.as_str().unwrap_or_else(|| panic!("no id in {table}")).to_owned();
    let page = person(&mut doc, "record.list", json!({ "tableId": 1 }));
    let records = page["items"].as_array().unwrap().iter().map(|record| format!("record:{}", text(&record["rowKey"]))).collect();
    let title = table["fields"].as_array().unwrap().iter().find(|field| field["name"] == "title").unwrap();
    (doc, text(&table["id"]), text(&title["id"]), records)
}

fn titles(doc: &mut TableDocument) -> Vec<Value> {
    person(doc, "record.list", json!({ "tableId": 1 }))["items"].as_array().unwrap().iter().map(|record| record["values"]["title"].clone()).collect()
}

#[test]
fn an_agent_s_step_takes_and_answers_the_published_form() {
    let (mut doc, table, title, records) = document();
    let set = as_agent(&mut doc, "record.set", json!({ "records": [{ "id": records[1], "values": { title.as_str(): "By the agent" } }] })).unwrap();
    assert_eq!(set, json!({ "ids": [records[1]] }));
    assert_eq!(titles(&mut doc), ["One", "By the agent"]);
    let page = as_agent(&mut doc, "file.read", json!({ "table": table })).unwrap();
    assert_eq!(page["records"][1], json!({ "id": records[1], "values": { title.as_str(): "By the agent" } }));
    let added = as_agent(&mut doc, "record.add", json!({ "table": table, "records": [{ "values": { title.as_str(): "Three" } }] })).unwrap();
    assert_eq!(added["ids"].as_array().map(Vec::len), Some(1), "{added}");
    assert_eq!(titles(&mut doc), ["One", "By the agent", "Three"]);
    let changes = person(&mut doc, "change.list", json!({ "version": "" }));
    let by_agent = changes["created"].as_array().unwrap().iter().filter(|change| change["origin"] == "agent:ada").count();
    assert_eq!(by_agent, 1, "the agent's record is recorded as the agent's: {changes}");
    // The editor's roll back of a failed run (`edit.undo` in the agent's scope) takes both steps back.
    for _ in 0..2 {
        assert_eq!(as_agent(&mut doc, "edit.undo", json!({ "scope": "agent" })).unwrap(), json!({ "done": true }));
    }
    assert_eq!(titles(&mut doc), ["One", "Two"]);
}

#[test]
fn an_agent_s_step_is_refused_the_editor_s_form_and_commands() {
    let (mut doc, ..) = document();
    let before = doc.version();
    let refused = as_agent(&mut doc, "record.set", json!({ "tableId": 1, "recordId": 1, "values": { "title": "x" } })).unwrap_err();
    assert!(refused.contains("tableId"), "{refused}");
    let ops = json!([{ "op": "records.create", "tableId": 1, "records": [{ "title": "x" }] }]);
    for (command, params) in [("edit.transact", json!({ "ops": ops })), ("record.list", json!({ "tableId": 1 })), ("comment.list", json!({}))] {
        let refused = as_agent(&mut doc, command, params).unwrap_err();
        assert!(refused.contains("agent.editorOnly"), "{command}: {refused}");
    }
    // The same through the page's object model, whose commands run as the batch's origin.
    let batch = |id: &str, params: Value| json!({ "origin": { "kind": "agent", "principal": "ada" }, "ops": [{ "op": "command", "id": id, "params": params }] });
    let refused = doc.model_batch(&batch("edit.transact", json!({ "ops": ops }))).unwrap_err();
    assert!(refused.contains("agent.editorOnly"), "{refused}");
    assert_eq!(doc.version(), before, "nothing changed");
}

#[test]
fn the_person_s_calls_and_a_host_s_keep_the_editor_s_form() {
    let (mut doc, ..) = document();
    for origin in [Origin::person("ada"), Origin::system("workflow")] {
        let listed = doc.execute_as("record.list", json!({ "tableId": 1 }), &origin).unwrap();
        let id = listed["result"]["items"][0]["id"].clone();
        let text = format!("By {}", origin.principal);
        let set = doc.execute_as("record.set", json!({ "tableId": 1, "recordId": id, "values": { "title": text } }), &origin).unwrap();
        assert_eq!(set["result"]["values"]["title"], json!(text), "{set}");
    }
}

/// A model batch of one command as the agent (the page's `model/batch`).
fn batch(command: &str, params: &Value) -> Value {
    json!({ "origin": { "kind": "agent", "principal": "ada" }, "ops": [{ "op": "command", "id": command, "params": params }] })
}

/// The headless host's gate around an agent's call, letting everything through.
struct Headless;
impl Gate for Headless {
    fn role(&self) -> Role {
        Role::Agent
    }
    fn check(&self, _command: &str, _params: &Value) -> Result<(), Refusal> {
        Ok(())
    }
}

/// The person's last step is theirs to take back or bring back: `scope: "person"` is refused an
/// agent by every route, while the host's own `scope: "agent"` works and a person keeps both
/// (regressions/issue-agent-person-undo).
#[test]
fn an_agent_never_undoes_or_redoes_the_person_s_step() {
    let (mut doc, _, title, records) = document();
    let refuse_all = |doc: &mut TableDocument, command: &str| {
        let params = json!({ "scope": "person" });
        let before = doc.version();
        let step = as_agent(doc, command, params.clone()).unwrap_err();
        let batched = doc.model_batch(&batch(command, &params)).unwrap_err();
        let headless = with_gate(Arc::new(Headless), || doc.execute(command, params.clone())).unwrap_err();
        for refused in [step, batched, headless] {
            assert!(refused.contains("person's") && refused.contains("without `scope`"), "{command}: {refused}");
        }
        assert_eq!(doc.version(), before, "{command}: nothing changed");
    };
    refuse_all(&mut doc, "edit.undo");
    assert_eq!(titles(&mut doc), ["One", "Two"]);
    // With no step of its own there is nothing for the agent to undo, whatever the person did.
    assert_eq!(as_agent(&mut doc, "edit.undo", json!({})).unwrap(), json!({ "done": false }));
    doc.execute("edit.undo", json!({ "scope": "person" })).unwrap();
    assert_eq!(titles(&mut doc), ["One"]);
    refuse_all(&mut doc, "edit.redo");
    doc.execute("edit.redo", json!({ "scope": "person" })).unwrap();
    assert_eq!(titles(&mut doc), ["One", "Two"]);
    // The scope the host gives an agent's undo, by a run and by a batch.
    as_agent(&mut doc, "record.set", json!({ "records": [{ "id": records[0], "values": { title.as_str(): "By the agent" } }] })).unwrap();
    assert_eq!(as_agent(&mut doc, "edit.undo", json!({ "scope": "agent" })).unwrap(), json!({ "done": true }));
    assert_eq!(titles(&mut doc), ["One", "Two"]);
    doc.model_batch(&batch("edit.redo", &json!({ "scope": "agent" }))).unwrap();
    assert_eq!(titles(&mut doc), ["By the agent", "Two"]);
}

/// Every `<command>#<parameter>` of `agent.editorOnly` is refused by the engine too, where no host
/// checks it. The undo scope is not among them: the host's tools put `scope: "agent"` in the undo
/// they forward, and the editor refuses an agent's step each parameter named there, whatever its
/// value (Kition closes the scope to agents in every kit; the engine refuses them `person`).
#[test]
fn each_parameter_kit_json_keeps_for_the_editor_is_refused_an_agent_by_the_engine() {
    let manifest: Value = serde_json::from_str(include_str!("../../../kit.json")).unwrap();
    let closed = manifest["agent"]["editorOnly"].as_object().unwrap();
    let (mut doc, ..) = document();
    let before = doc.version();
    let mut checked = 0;
    for (command, param) in closed.keys().filter_map(|key| key.split_once('#')) {
        assert!(!matches!(command, "edit.undo" | "edit.redo"), "`{command}#{param}` would refuse the scope the host gives");
        let params = json!({ param: 1 });
        for refused in [as_agent(&mut doc, command, params.clone()).unwrap_err(), doc.model_batch(&batch(command, &params)).unwrap_err()] {
            assert!(refused.contains(param), "{command}#{param}: {refused}");
        }
        checked += 1;
    }
    assert!(checked > 30, "{checked} parameters");
    assert_eq!(doc.version(), before, "nothing changed");
}

/// In the open editor a person's file goes to the host's store and is refused where the host keeps
/// none; the engine reaches no host, so it refuses an agent's instead of holding the bytes in the
/// session. A headless run, which has no such host, holds them (regressions/issue-agent-attachment-store).
#[test]
fn an_agent_s_attachment_is_refused_in_the_open_editor_and_held_in_a_headless_run() {
    let (mut doc, table, ..) = document();
    let params = json!({ "table": table, "name": "note.txt", "mimeType": "text/plain", "data": "aGVsbG8=" });
    let hash = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";
    let step = as_agent(&mut doc, "attachment.add", params.clone()).unwrap_err();
    let batched = doc.model_batch(&batch("attachment.add", &params)).unwrap_err();
    for refused in [step, batched] {
        assert!(refused.contains("Files cannot be added here: "), "{refused}");
    }
    assert!(doc.execute("attachment.get", json!({ "hash": hash })).is_err(), "the session holds no bytes");
    let held = with_gate(Arc::new(Headless), || doc.execute_as("attachment.add", params, &agent())).unwrap();
    assert_eq!(held["sha256"], hash, "{held}");
    assert_eq!(person(&mut doc, "attachment.get", json!({ "hash": hash }))["data"], "aGVsbG8=");
}

/// kition-sdk regressions/issue-host-run-in-open-editor: a host's step that comes from the tools
/// (`ai/run` `form: "published"`) is read in the open editor as in the headless kit, by the form
/// the catalogue publishes, and stays the host's.
#[test]
fn a_host_s_step_from_the_tools_takes_the_published_form_in_the_open_editor() {
    let (mut doc, table, title, _) = document();
    let host = Origin::system("emailsync");
    let step = json!({ "table": table, "records": [{ "values": { title.as_str(): "Synced" } }] });
    assert!(doc.execute_as("record.add", step.clone(), &host).is_err(), "the editor's own form names no `table`");
    let added = kition_kit::dispatch::in_published_form(Role::System, || doc.execute_as("record.add", step, &host)).unwrap();
    assert_eq!(added["ids"].as_array().map(Vec::len), Some(1), "{added}");
    assert_eq!(titles(&mut doc), ["One", "Two", "Synced"]);
    let changes = person(&mut doc, "change.list", json!({ "version": "" }));
    assert!(changes["created"].as_array().unwrap().iter().any(|change| change["origin"] == "system:emailsync"), "{changes}");
}
