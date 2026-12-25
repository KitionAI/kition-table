//! A command never answers OK for something it did not do (command model K12): a parameter in a
//! form the command does not understand, at any depth, is refused before anything changes, with
//! an error that names the parameter's path, what was received and the form to send; it is not
//! dropped, read by position or read as a default. An agent's call is checked so on the editor
//! page too, where no host gate runs.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_table_file::ObjectKind;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

/// The gate a host sets for an agent's calls: everything may run, so what refuses is the kit.
struct Agent;

impl kition_kit::dispatch::Gate for Agent {
    fn role(&self) -> kition_kit::dispatch::Role {
        kition_kit::dispatch::Role::Agent
    }

    fn check(&self, _command: &str, _params: &Value) -> Result<(), kition_kit::dispatch::Refusal> {
        Ok(())
    }
}

fn as_agent(doc: &mut TableDocument, command: &str, params: Value) -> Result<Value, String> {
    kition_kit::dispatch::with_gate(std::sync::Arc::new(Agent), || doc.execute(command, params))
}

fn typed(doc: &TableDocument, kind: ObjectKind, word: &str, local: i64) -> String {
    format!("{word}:{}", doc.file().tool_id(kind, local).unwrap())
}

/// Runs `command` (as an agent when `agent`), expects it refused naming `path`, and the file as it
/// was.
fn refused(doc: &mut TableDocument, agent: bool, command: &str, params: Value, path: &str) -> String {
    let before = doc.saved_bytes().unwrap();
    let answer = if agent { as_agent(doc, command, params.clone()) } else { doc.execute(command, params.clone()) };
    let error = answer.err().unwrap_or_else(|| panic!("{command} {params} was not refused"));
    assert!(error.contains(&format!("`{path}`")), "{command} {params}: the error does not name `{path}`: {error}");
    assert_eq!(doc.saved_bytes().unwrap(), before, "{command} {params} was refused but changed the file");
    error
}

#[test]
fn an_agents_field_in_a_form_the_command_does_not_take_is_refused() {
    let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    let table = typed(&doc, ObjectKind::Table, "table", 1);
    let primary = typed(&doc, ObjectKind::Field, "field", 1);
    // A field's kind under its old name: the field would be made as text.
    let error =
        refused(&mut doc, true, "table.add", json!({ "title": "People", "fields": [{ "title": "Age", "type": "number" }] }), "fields[0].type");
    assert!(error.contains("kind"), "the error names the members a field takes: {error}");
    // A button's action as a list, an unknown kind, or a member of the other kind.
    for (action, path) in [
        (json!(["openUrl", "https://example.com"]), "options.action"),
        (json!({ "kind": "open", "url": "https://example.com" }), "options.action"),
        (json!({ "kind": "openUrl", "workflowId": 3 }), "options.action"),
    ] {
        refused(&mut doc, true, "field.add", json!({ "table": table, "title": "Go", "kind": "button", "options": { "action": action } }), path);
    }
    // AI settings the model run would read as empty or as its default.
    for (config, path) in [
        (json!({ "kind": "summarize", "sourceField": primary, "maxWords": "lots" }), "options.aiConfig.maxWords"),
        (json!({ "kind": "summarize", "sourceField": primary, "maxWords": 0 }), "options.aiConfig.maxWords"),
        (json!({ "kind": "imageGeneration", "sourceField": primary, "n": "2" }), "options.aiConfig.n"),
        (json!({ "kind": "imageGeneration", "sourceField": primary, "n": 9 }), "options.aiConfig.n"),
        (json!({ "kind": "imageGeneration", "sourceField": primary, "aspectRatio": "5:1" }), "options.aiConfig.aspectRatio"),
        (json!({ "kind": "imageGeneration", "sourceField": primary, "quality": "best" }), "options.aiConfig.quality"),
        (json!({ "kind": "sumarize", "sourceField": primary }), "options.aiConfig.kind"),
    ] {
        refused(&mut doc, true, "field.add", json!({ "table": table, "title": "AI", "kind": "ai", "options": { "aiConfig": config } }), path);
    }
    // A choice's colour as a bare word: the colour would vanish.
    refused(
        &mut doc,
        true,
        "field.add",
        json!({ "table": table, "title": "State", "kind": "singleSelect", "options": { "choices": [{ "name": "Open", "color": "green" }] } }),
        "options.choices[0].color",
    );
    // The declared forms run, and read back as they were written.
    let button = as_agent(
        &mut doc,
        "field.add",
        json!({ "table": table, "title": "Go", "kind": "button", "options": { "action": { "kind": "runWorkflow", "workflowId": 7 } } }),
    )
    .unwrap();
    assert_eq!(button["options"]["action"], json!({ "kind": "runWorkflow", "workflowId": 7 }));
    let ai = as_agent(
        &mut doc,
        "field.add",
        json!({ "table": table, "title": "Picture", "kind": "attachment", "options": { "aiConfig": { "kind": "imageGeneration", "sourceField": primary, "n": 2, "aspectRatio": "16:9", "quality": "high" } } }),
    )
    .unwrap();
    assert_eq!(ai["options"]["aiConfig"]["n"], 2);
    assert_eq!(ai["options"]["aiConfig"]["sourceField"], json!(primary));
    let people = as_agent(&mut doc, "table.add", json!({ "title": "People", "fields": [{ "title": "Age", "kind": "number" }] })).unwrap();
    assert_eq!(people["fields"][0]["kind"], "number");
}

#[test]
fn a_filter_tree_in_another_form_is_refused_at_any_depth() {
    let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    let call = |tree: Value| json!({ "tableId": 1, "viewId": 1, "tree": tree });
    let nested = |child: Value| json!({ "conjunction": "and", "children": [{ "group": { "conjunction": "and", "children": [child] } }] });
    // A condition without its `condition` wrapper: the view would show every record.
    refused(
        &mut doc,
        false,
        "tableView.setFilterTree",
        call(nested(json!({ "fieldId": 1, "operator": "is", "value": "a" }))),
        "tree.children[0].group.children[0].fieldId",
    );
    // A member a condition does not have.
    refused(
        &mut doc,
        false,
        "tableView.setFilterTree",
        call(nested(json!({ "condition": { "fieldId": 1, "operator": "is", "value": "a", "field": 9 } }))),
        "tree.children[0].group.children[0].condition.field",
    );
    // A condition as a list, read by position.
    refused(
        &mut doc,
        false,
        "tableView.setFilterTree",
        call(nested(json!({ "condition": [1, "is", "zz"] }))),
        "tree.children[0].group.children[0].condition",
    );
    // A child that is both, or neither.
    refused(
        &mut doc,
        false,
        "tableView.setFilterTree",
        call(
            json!({ "conjunction": "or", "children": [{ "group": { "conjunction": "and", "children": [] }, "condition": { "fieldId": 1, "operator": "isEmpty" } }] }),
        ),
        "tree.children[0]",
    );
    refused(&mut doc, false, "tableView.setFilterTree", call(json!({ "conjunction": "or", "children": [{}] })), "tree.children[0]");
    // The written form is kept whole, two levels down.
    let tree = nested(json!({ "condition": { "fieldId": 1, "operator": "is", "value": "a" } }));
    doc.execute("tableView.setFilterTree", call(tree.clone())).unwrap();
    let read = doc.execute("tableView.getFilterTree", json!({ "tableId": 1, "viewId": 1 })).unwrap();
    assert_eq!(read["result"]["tree"], tree);
}

#[test]
fn a_sort_or_grouping_in_another_form_is_refused_naming_the_entry() {
    let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    for command in ["tableView.setSorts", "tableView.setGroups"] {
        let call = |items: Value| json!({ "tableId": 1, "viewId": 1, "items": items });
        let error = refused(&mut doc, false, command, call(json!([{ "fieldId": 1, "direction": "desc" }])), "items[0].direction");
        assert!(error.contains("ascending") && error.contains("\"desc\""), "{error}");
        refused(&mut doc, false, command, call(json!([[1, "descending"]])), "items[0]");
        refused(&mut doc, false, command, call(json!([{ "direction": "descending" }])), "items[0]");
        refused(&mut doc, false, command, call(json!([{ "fieldId": 1, "order": "descending" }])), "items[0].order");
        doc.execute(command, call(json!([{ "fieldId": 1, "direction": "descending" }]))).unwrap();
        doc.execute(command, call(json!([{ "fieldId": 1 }]))).unwrap();
    }
}

#[test]
fn a_filter_operator_the_fields_kind_does_not_take_is_refused() {
    let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    let table = typed(&doc, ObjectKind::Table, "table", 1);
    let mut field = |title: &str, kind: &str| {
        let params = json!({ "table": table, "title": title, "kind": kind });
        as_agent(&mut doc, "field.add", params).unwrap()["id"].as_str().unwrap().to_owned()
    };
    let tags = field("Tags", "multiSelect");
    let due = field("Due", "date");
    let price = field("Price", "number");
    let total = field("Total", "formula");
    let condition = |field: &str, operator: &str, value: Value| json!({ "kind": "condition", "field": field, "operator": operator, "value": value });
    let group = |child: Value| json!({ "kind": "group", "conjunction": "and", "children": [child] });
    let view = as_agent(&mut doc, "tableView.add", json!({ "table": table, "title": "All" })).unwrap()["id"].clone();
    // The view would leave each of these out and show every record.
    for (field, operator, value, fitting) in [
        (&tags, "contains", json!("c"), "hasAnyOf"),
        (&due, "isGreater", json!("2024-01-01"), "isAfter"),
        (&price, "contains", json!("1"), "isGreater"),
        (&price, "isAnyOf", json!([1]), "isGreater"),
    ] {
        let filter = group(condition(field, operator, value.clone()));
        for (command, params) in [
            ("tableView.add", json!({ "table": table, "title": "Some", "filter": filter })),
            ("tableView.set", json!({ "id": view, "filter": filter })),
        ] {
            let error = refused(&mut doc, true, command, params, "filter.children[0].operator");
            assert!(error.contains(&format!("`{operator}`")) && error.contains(&format!("`{fitting}`")), "{error}");
        }
        let nested = json!({ "table": table, "title": "Some", "filter": group(group(condition(field, operator, value))) });
        refused(&mut doc, true, "tableView.add", nested, "filter.children[0].children[0].operator");
    }
    // The operator of the field's kind runs, and a formula field takes any.
    for (field, operator, value) in [(&tags, "hasAnyOf", json!(["c"])), (&due, "isAfter", json!("2024-01-01")), (&total, "contains", json!("1"))] {
        as_agent(&mut doc, "tableView.set", json!({ "id": view, "filter": group(condition(field, operator, value)) })).unwrap();
    }
}
