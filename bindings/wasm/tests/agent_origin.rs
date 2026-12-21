//! An agent's step in the open editor (`executeAs` with an `agent` origin, a model batch's command
//! as the agent) is an agent's call though no host gate is set: it takes the form the catalogue
//! publishes, answers in it, and is refused the editor's commands (`agent.editorOnly`). The
//! person's calls and a host's (a `system` origin) keep the editor's form
//! (regressions/issue-agent-origin-form).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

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
