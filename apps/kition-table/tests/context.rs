//! `kition-table` served headless keeps the editor's state (the table, view or dashboard its picture
//! shows, `preview.show`) out of what an agent reads, and sets it for one call and puts it
//! back through the Kit Process Protocol's `context.get`, `context.set` and `context.restore`
//! (section 7a), so nothing an agent does depends on or leaves behind what the person looks at.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_headless::{Headless, HostFolder, KitInfo};
use kition_kit_server::protocol::Origin;
use kition_kit_server::{KitBackend, OpenRequest};
use kition_table_kit::{KitDocument, TableDocument};
use serde_json::{Map, Value, json};

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn kit() -> Headless<TableDocument> {
    Headless::<TableDocument>::with_kdm_state_port(
        KitInfo::from_manifest(include_str!("../../../kit.json"), &[], kition_table_kit::EDITOR_STATE).unwrap(),
    )
}

fn result(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))["result"].clone()
}

/// The starter table 1 (`Table`: title, status, notes; view 1 `All`) with two records, and table 2
/// `Tasks` (fields 4 title and 5 done) with records 3 to 5 and a second view `Open` (view 3).
fn document() -> TableDocument {
    let mut doc = TableDocument::create("Work.ktable", 0, 0).unwrap();
    for title in ["Write the plan", "Review the plan"] {
        result(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": title } }));
    }
    let tasks = result(
        &mut doc,
        "table.add",
        json!({ "title": "Tasks", "name": "tasks", "fields": [
            { "title": "Title", "name": "title", "kind": "text", "primary": true },
            { "title": "Done", "name": "done", "kind": "checkbox" },
        ] }),
    );
    assert_eq!(tasks["id"], json!(2));
    for title in ["Book", "Pack", "Go"] {
        result(&mut doc, "record.add", json!({ "tableId": 2, "values": { "title": title } }));
    }
    result(&mut doc, "tableView.add", json!({ "tableId": 2, "title": "Open", "kind": "grid" }));
    doc
}

fn open(name: &str) -> (Headless<TableDocument>, String, std::path::PathBuf) {
    let root = std::env::temp_dir().join(format!("kition-table-context-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let root = std::fs::canonicalize(root).unwrap();
    std::fs::write(root.join("Work.ktable"), document().saved_bytes().unwrap()).unwrap();
    let mut kit = kit();
    let folder = HostFolder::new(&root).unwrap();
    kit.set_host(folder.host());
    let id = kit.open(OpenRequest { file: &folder.file("Work.ktable").unwrap(), read_only: false, create: None }).unwrap().id;
    (kit, id, root)
}

fn run(kit: &mut Headless<TableDocument>, id: &str, command: &str, value: Value, origin: Origin) -> Value {
    kit.execute(id, command, params(value), origin).unwrap_or_else(|error| panic!("{command}: {error:?}")).result.unwrap_or(Value::Null)
}

/// A table's records' titles, the table by its title.
fn titles(kit: &mut Headless<TableDocument>, id: &str, table: &str) -> Vec<Value> {
    let state = kit.describe(id).unwrap().state;
    let table = state["tables"].as_array().unwrap().iter().find(|t| t["title"] == json!(table)).unwrap().clone();
    let title = table["primaryField"].as_str().unwrap().to_owned();
    table["records"]["records"].as_array().unwrap().iter().map(|record| record["values"][&title].clone()).collect()
}

/// The ids the open file's tables give: of the table titled `table`, and of its field named
/// `name` (`field`), or its record whose title is `name` (`record`), or the table itself.
fn typed(kit: &mut Headless<TableDocument>, id: &str, table: &str, what: &str, name: &str) -> Value {
    let state = kit.describe(id).unwrap().state;
    let table = state["tables"].as_array().unwrap().iter().find(|t| t["title"] == json!(table)).unwrap().clone();
    match what {
        "field" => table["fields"].as_array().unwrap().iter().find(|field| field["name"] == json!(name)).unwrap()["id"].clone(),
        "record" => {
            let title = table["primaryField"].as_str().unwrap().to_owned();
            table["records"]["records"].as_array().unwrap().iter().find(|record| record["values"][&title] == json!(name)).unwrap()["id"].clone()
        }
        _ => table["id"].clone(),
    }
}

#[test]
fn what_an_agent_reads_of_the_file_leaves_out_what_the_picture_shows() {
    let (mut kit, id, root) = open("reads");
    let before = kit.describe(&id).unwrap().state;
    let saved = kit.context_get(&id).unwrap();
    run(&mut kit, &id, "preview.show", json!({ "viewId": 2 }), Origin::User);
    assert_ne!(kit.context_get(&id).unwrap(), saved, "the person's picture moved");
    assert_eq!(kit.describe(&id).unwrap().state, before, "what the picture shows changed what the agent reads");
    let shown = Value::Object(kit.describe(&id).unwrap().state);
    for key in kition_table_kit::EDITOR_STATE {
        assert!(shown.pointer(key).is_none(), "{key} is the editor's: {shown}");
    }
    let _ = std::fs::remove_dir_all(root);
}

/// A run as `kition-kits` makes it (section 7a): a part is refused in one sentence (a table
/// command names its table in its own parameters), the command acts on the records its
/// parameters name, and the person's picture stays.
#[test]
fn a_run_sets_each_steps_part_and_puts_the_editor_back() {
    let (mut kit, id, root) = open("run");
    run(&mut kit, &id, "preview.show", json!({ "tableId": 1 }), Origin::User);
    let saved = kit.context_get(&id).unwrap();
    let error = kit.context_set(&id, &params(json!({ "part": { "id": "table:any" } }))).unwrap_err();
    assert!(format!("{error:?}").contains("not taken"), "{error:?}");
    assert_eq!(kit.context_get(&id).unwrap(), saved, "a refused part moved the editor");
    let (title, done) = (typed(&mut kit, &id, "Tasks", "field", "title"), typed(&mut kit, &id, "Tasks", "field", "done"));
    let (pack, go) = (typed(&mut kit, &id, "Tasks", "record", "Pack"), typed(&mut kit, &id, "Tasks", "record", "Go"));
    run(&mut kit, &id, "record.set", json!({ "records": [{ "id": pack, "values": { title.as_str().unwrap(): "Pack light" } }] }), Origin::Agent);
    run(&mut kit, &id, "record.set", json!({ "records": [{ "id": go, "values": { done.as_str().unwrap(): true } }] }), Origin::Agent);
    assert_eq!(kit.context_get(&id).unwrap(), saved, "the picture shows the person's table");
    assert_eq!(titles(&mut kit, &id, "Tasks"), [json!("Book"), json!("Pack light"), json!("Go")]);
    assert_eq!(titles(&mut kit, &id, "Table"), [json!("Write the plan"), json!("Review the plan")], "table 1 untouched");
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn a_context_the_file_lacks_or_cannot_mean_is_refused_and_moves_nothing() {
    let (mut kit, id, root) = open("refused");
    let saved = kit.context_get(&id).unwrap();
    for (given, says) in [
        (json!({ "part": { "table": 9 } }), "`target` and `at.part` are not taken"),
        (json!({ "part": { "view": 2 } }), "`target` and `at.part` are not taken"),
        (json!({ "part": { "id": "table:x" } }), "`target` and `at.part` are not taken"),
        (json!({ "on": [4] }), "`on` is not taken"),
        (json!({ "on": ["record:x"] }), "`on` is not taken"),
        (json!({ "time": 1.5 }), "no timeline"),
    ] {
        let error = kit.context_set(&id, &params(given.clone())).unwrap_err();
        assert!(error.message.contains(says) || error.data.as_ref().is_some_and(|data| data.to_string().contains(says)), "{given}: {error:?}");
        assert_eq!(kit.context_get(&id).unwrap(), saved, "{given} changed the editor");
    }
    let _ = std::fs::remove_dir_all(root);
}

/// An agent's command leaves the person's picture as it was, also when it fails; moving the
/// picture (`preview.show`) is the editor's, refused to an agent.
#[test]
fn an_agents_command_moves_nothing_but_preview_show() {
    let (mut kit, id, root) = open("named");
    let saved = kit.context_get(&id).unwrap();
    let title = typed(&mut kit, &id, "Tasks", "field", "title");
    let table = typed(&mut kit, &id, "Tasks", "table", "");
    run(&mut kit, &id, "record.add", json!({ "table": table, "records": [{ "values": { title.as_str().unwrap(): "Return" } }] }), Origin::Agent);
    run(&mut kit, &id, "file.render", json!({ "target": { "objectId": table } }), Origin::Agent);
    assert_eq!(kit.context_get(&id).unwrap(), saved, "an agent's command moved the picture");
    assert!(kit.execute(&id, "record.set", params(json!({ "records": [{ "id": "record:none", "values": {} }] })), Origin::Agent).is_err());
    assert_eq!(kit.context_get(&id).unwrap(), saved, "a failed command moved the picture");
    assert!(kit.execute(&id, "preview.show", params(json!({ "tableId": 2 })), Origin::Agent).is_err(), "preview.show is the editor's");
    assert_eq!(kit.context_get(&id).unwrap(), saved);
    run(&mut kit, &id, "preview.show", json!({ "tableId": 2 }), Origin::User);
    assert_ne!(kit.context_get(&id).unwrap(), saved, "the person's preview.show moves the picture");
    kit.context_restore(&id, &saved).unwrap();
    assert_eq!(kit.context_get(&id).unwrap(), saved);
    let _ = std::fs::remove_dir_all(root);
}

/// `kition_kit::testing::check_context`: the empty context passes the SDK's contract check, and
/// a part is refused without moving the editor.
#[test]
fn the_editor_state_hooks_pass_the_sdks_contract_check() {
    let mut doc = document();
    kition_kit::testing::check_context(&mut doc, &kition_kit::CallContext::default(), kition_table_kit::EDITOR_STATE).unwrap();
    let before = doc.editor_state();
    let part = kition_kit::CallContext { on: Vec::new(), part: Some(json!({ "view": 2 })), time: None };
    assert!(doc.set_context(&part).is_err());
    assert_eq!(doc.editor_state(), before);
}

/// What the kit publishes: no command reads editor state (`x-khp-reads`), and the record or field
/// parameter `on` fills (`x-khp-role`).
#[test]
fn the_agents_commands_say_what_on_fills_and_read_no_editor_state() {
    let (mut kit, id, root) = open("published");
    let commands = kit.agent_commands(Some(&id)).unwrap();
    let params = |command: &str| commands.iter().find(|listed| listed.id == command).map(|listed| listed.params.clone()).unwrap();
    for command in commands.iter() {
        assert!(command.params.get("x-khp-reads").is_none(), "{} reads {}", command.id, command.params["x-khp-reads"]);
    }
    // `on` fills no parameter: every command names its objects in its own parameters.
    for command in commands.iter() {
        for (name, node) in command.params["properties"].as_object().into_iter().flatten() {
            assert_ne!(node["x-khp-role"], "targets", "{}: `{name}` takes `on`", command.id);
        }
    }
    assert_eq!(params("tableView.set")["properties"]["id"]["x-khp-role"], "object", "a view is an explicit object");
    assert_eq!(params("record.delete")["properties"]["ids"]["x-khp-role"], "object");
    let mut view = params("file.render")["properties"]["target"]["properties"].as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    view.sort();
    assert_eq!(view, ["objectId", "path"]);
    let _ = std::fs::remove_dir_all(root);
}
