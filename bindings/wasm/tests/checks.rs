//! `table_check` against its catalogue (`agent/checks.json`, KHP A38): every fixture in
//! `conformance/` reports its code with a target and, unless the value is the author's to give, a
//! fix, every code reported is catalogued, errors come first, `basic.ktable` and a new document are
//! clean, and each fix, run as it is given, clears its code.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use std::path::Path;

use kition_kit::KitDocument;
use kition_kit::diagnostics::{Diagnostic, check_diagnostics, report};
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

fn repo() -> &'static Path {
    Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."))
}

fn catalogue() -> Vec<Value> {
    serde_json::from_str(&std::fs::read_to_string(repo().join("agent/checks.json")).unwrap()).unwrap()
}

fn fixture(name: &str) -> TableDocument {
    let bytes = std::fs::read(repo().join("conformance").join(name)).unwrap_or_else(|error| panic!("{name}: {error}"));
    TableDocument::open(name, &bytes).unwrap()
}

/// The codes whose repair, in their fixture, is a value only the author can give: they have no fix
/// ([`a_value_only_the_author_can_give_has_no_fix_and_the_message_names_its_command`], and for the
/// `three` a number field holds [`a_fix_never_drops_what_a_cell_holds`]).
const AUTHORS: [&str; 4] = ["table.formula-error", "table.formula-unknown-field", "table.field-type-mismatch", "table.required-empty"];

fn codes(found: &[Diagnostic]) -> Vec<String> {
    found.iter().map(|diagnostic| diagnostic.code.clone()).collect()
}

#[test]
fn every_fixture_reports_its_code() {
    let catalogue = catalogue();
    assert_eq!(catalogue.len(), 9);
    let known: Vec<&str> = catalogue.iter().map(|entry| entry["code"].as_str().unwrap()).collect();
    let mut failures = Vec::new();
    let mut previous = "error";
    for entry in &catalogue {
        let code = entry["code"].as_str().unwrap();
        let severity = entry["severity"].as_str().unwrap();
        assert!(code.starts_with("table.") && ["error", "warning", "info"].contains(&severity), "{entry}");
        assert!(!(previous != "error" && severity == "error"), "the catalogue lists errors first: {code}");
        previous = severity;
        let name = entry["fixture"].as_str().unwrap();
        assert_eq!(name, format!("check-{}.ktable", code.trim_start_matches("table.")));
        let found = fixture(name).check();
        check_diagnostics(&found).unwrap();
        match found.iter().find(|diagnostic| diagnostic.code == code) {
            None => failures.push(format!("{name} does not report {code}: {found:?}")),
            Some(diagnostic) => {
                if serde_json::to_value(diagnostic.severity).unwrap() != entry["severity"] {
                    failures.push(format!("{name}: {code} is not {severity}"));
                }
                if diagnostic.target.object_id.is_none() || diagnostic.fix.is_none() != AUTHORS.contains(&code) {
                    failures.push(format!("{name}: {code} has no target object, or no fix where one runs: {diagnostic:?}"));
                }
            }
        }
        for diagnostic in &found {
            if !known.contains(&diagnostic.code.as_str()) {
                failures.push(format!("{name} reports {} outside the catalogue", diagnostic.code));
            }
        }
        let sorted = report(&found)["diagnostics"].clone();
        assert_eq!(serde_json::to_value(&found).unwrap(), sorted, "{name}: errors first");
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_basic_fixture_and_a_new_document_are_clean() {
    assert_eq!(codes(&fixture("basic.ktable").check()), Vec::<String>::new());
    assert_eq!(codes(&TableDocument::create("Tasks.ktable", 0, 0).unwrap().check()), Vec::<String>::new());
}

/// The gate a host sets for an agent's calls: everything may run.
struct Agent;

impl kition_kit::dispatch::Gate for Agent {
    fn role(&self) -> kition_kit::dispatch::Role {
        kition_kit::dispatch::Role::Agent
    }

    fn check(&self, _command: &str, _params: &Value) -> Result<(), kition_kit::dispatch::Refusal> {
        Ok(())
    }
}

/// Runs `command` as an agent's call, as a host runs it.
fn as_agent(doc: &mut TableDocument, command: &str, params: Value) -> Result<Value, String> {
    kition_kit::dispatch::with_gate(std::sync::Arc::new(Agent), || doc.execute(command, params))
}

/// Whether `params` are what an agent's `command` declares.
fn matches_the_schema(doc: &TableDocument, command: &str, params: &Value) -> Result<(), String> {
    let spec = doc.commands().into_iter().find(|declared| declared.id == command).unwrap().schema.unwrap();
    let schema = kition_table_kit::agent::to_json_schema(&json!({ "type": "object", "additionalProperties": false, "properties": spec }));
    jsonschema::validator_for(&schema).unwrap().validate(params).map_err(|error| error.to_string())
}

#[test]
fn each_fix_is_a_valid_command_and_clears_its_code() {
    let mut failures = Vec::new();
    for entry in catalogue() {
        let code = entry["code"].as_str().unwrap();
        let name = entry["fixture"].as_str().unwrap();
        let mut doc = fixture(name);
        let found = doc.check();
        let diagnostic = found.iter().find(|diagnostic| diagnostic.code == code).unwrap();
        if AUTHORS.contains(&code) {
            continue;
        }
        let fix = diagnostic.fix.clone().unwrap();
        assert!(kition_table_kit::agent_write::offered(&fix.command), "{code}: {} is not an agent's command", fix.command);
        let params = fix.params.clone().unwrap_or(Value::Null);
        if let Err(error) = matches_the_schema(&doc, &fix.command, &params) {
            failures.push(format!("{code}: the fix params do not match {}'s schema: {error}", fix.command));
        }
        if let Err(error) = as_agent(&mut doc, &fix.command, params) {
            failures.push(format!("{code}: the fix fails: {error}"));
            continue;
        }
        let after = doc.check();
        if after.iter().any(|diagnostic| diagnostic.code == code) {
            failures.push(format!("{code}: still reported after its fix: {after:?}"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// A formula and a required value are the author's to write: no fix, which could only be refused,
/// and a message naming the command that takes them. Giving them clears the code (case
/// regressions/issue-check-fix-lacks-a-value).
#[test]
fn a_value_only_the_author_can_give_has_no_fix_and_the_message_names_its_command() {
    for (code, command) in [
        ("table.formula-error", "field.set {id, formula}"),
        ("table.formula-unknown-field", "field.set {id, formula}"),
        ("table.required-empty", "record.set {records: [{id, values}]}"),
    ] {
        let mut doc = fixture(&format!("check-{}.ktable", code.trim_start_matches("table.")));
        let found = doc.check().into_iter().find(|found| found.code == code).unwrap();
        assert!(found.fix.is_none() && found.message.contains(command), "{found:?}");
        let target = serde_json::to_value(&found.target).unwrap();
        let field = target["path"].as_str().map_or(target["objectId"].as_str().unwrap(), |path| path.trim_start_matches("values."));
        let (command, params) = if command.starts_with("field.set") {
            ("field.set", json!({ "id": field, "formula": "1 + 1" }))
        } else {
            ("record.set", json!({ "records": [{ "id": target["objectId"], "values": { field: "Due Friday" } }] }))
        };
        as_agent(&mut doc, command, params).unwrap_or_else(|error| panic!("{code}: {error}"));
        assert!(!codes(&doc.check()).iter().any(|other| other == code), "{code} is still reported");
    }
}

/// `record.set` refuses a record that leaves a required field empty, whichever field it writes: a
/// value that would be refused is no fix (case regressions/issue-check-fix-lacks-a-value).
#[test]
fn a_fix_the_required_fields_would_refuse_is_not_given() {
    let fix_of = |doc: &TableDocument, code: &str| doc.check().into_iter().find(|found| found.code == code).unwrap().fix;
    // Its fix clears the blank text, writes the number or numbers the name, until the field, or
    // another one the record leaves empty, is required.
    for (name, code, effort, required) in [
        ("check-field-type-mismatch.ktable", "table.field-type-mismatch", Some(" "), "effort"),
        ("check-field-type-mismatch.ktable", "table.field-type-mismatch", Some("3"), "notes"),
        ("check-duplicate-primary.ktable", "table.duplicate-primary", None, "notes"),
    ] {
        let mut doc = fixture(name);
        let table = doc.execute("file.get", json!({})).unwrap()["result"]["tables"][0].clone();
        if let Some(effort) = effort {
            let record = doc.execute("record.list", json!({ "tableId": table["id"] })).unwrap()["result"]["items"][0]["id"].clone();
            doc.execute("record.set", json!({ "tableId": table["id"], "recordId": record, "values": { "effort": effort } })).unwrap();
        }
        let field = table["fields"].as_array().unwrap().iter().find(|field| field["name"] == required).unwrap()["id"].clone();
        let fix = fix_of(&doc, code).unwrap_or_else(|| panic!("{name}: no fix before"));
        doc.execute("field.set", json!({ "tableId": table["id"], "fieldId": field, "required": true })).unwrap();
        let error = as_agent(&mut doc, &fix.command, fix.params.unwrap()).unwrap_err();
        assert!(error.contains("required field is blank"), "{name}: {error}");
        assert!(fix_of(&doc, code).is_none(), "{name} with {required} required still offers it");
    }
}

/// The fix of a value of the wrong type says what the value says; a value it could only lose has
/// none, and the message names the command that takes the right one (case
/// regressions/issue-check-date-forms).
#[test]
fn a_fix_never_drops_what_a_cell_holds() {
    for (kind, value, fixed) in [
        ("number", json!("3.5"), Some(json!(3.5))),
        ("number", json!(" "), Some(Value::Null)),
        ("number", json!("three"), None),
        // A code, which a number would change.
        ("number", json!("00123"), None),
        ("number", json!("1234567890123456789"), None),
        ("text", json!(5), Some(json!("5"))),
        ("text", json!(["a"]), None),
        ("checkbox", json!("yes"), None),
        ("date", json!("next week"), None),
        ("date", json!(""), Some(Value::Null)),
    ] {
        let mut doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
        let table = doc.execute("file.get", json!({})).unwrap()["result"]["tables"][0]["id"].clone();
        let name = doc.execute("field.add", json!({ "tableId": table, "title": "Cell", "kind": kind })).unwrap()["result"]["name"].clone();
        let values = json!({ "title": "Row", name.as_str().unwrap(): value });
        doc.execute("record.add", json!({ "tableId": table, "values": values })).unwrap();
        let found = doc.check();
        assert_eq!(codes(&found), ["table.field-type-mismatch"], "{kind} {value}");
        assert!(found[0].message.contains(&value.to_string()) && found[0].message.contains("record.set {records: [{id, values}]}"), "{found:?}");
        let fix = found[0].fix.clone().map(|fix| (fix.command, fix.params.unwrap()));
        let given = fix.as_ref().map(|(_, params)| params["records"][0]["values"].as_object().unwrap().values().next().unwrap().clone());
        assert_eq!(given, fixed, "{kind} {value}");
        if let Some((command, params)) = fix {
            assert!(kition_table_kit::agent_write::offered(&command), "{kind} {value}: {command} is not an agent's command");
            matches_the_schema(&doc, &command, &params).unwrap_or_else(|error| panic!("{kind} {value}: {command} {params}: {error}"));
            as_agent(&mut doc, &command, params).unwrap();
            assert!(doc.check().is_empty(), "{kind} {value}: {:?}", doc.check());
        }
    }
}

/// A check reads; it never changes the document.
#[test]
fn a_check_changes_nothing() {
    for entry in catalogue() {
        let doc = fixture(entry["fixture"].as_str().unwrap());
        let (revision, bytes) = (doc.revision(), doc.saved_bytes().unwrap());
        doc.check();
        assert_eq!(doc.revision(), revision);
        assert_eq!(doc.saved_bytes().unwrap(), bytes);
    }
}

/// The fixtures are the generator's (`cargo run -p kition-table-kit --example checks -- conformance`).
#[test]
fn the_edit_steps_change_the_basic_fixture() {
    let edit: Value = serde_json::from_str(&std::fs::read_to_string(repo().join("conformance/edit.json")).unwrap()).unwrap();
    let mut doc = fixture("basic.ktable");
    for step in edit["steps"].as_array().unwrap() {
        as_agent(&mut doc, step["command"].as_str().unwrap(), step["params"].clone()).unwrap();
    }
    assert!(doc.dirty());
    assert_eq!(codes(&doc.check()), Vec::<String>::new());
}

/// A diagnostic's target previews as it is given (KHP A24, A39; command model K3): every target
/// every fixture reports, taken unchanged, is a `target` the render command declares and draws,
/// as an agent calls it.
#[test]
fn every_reported_target_renders_as_given() {
    let doc = TableDocument::create("Tasks.ktable", 0, 0).unwrap();
    let schema = doc.commands().into_iter().find(|command| command.id == "file.render").unwrap().schema.unwrap();
    let mut rendered = 0;
    for entry in catalogue() {
        let name = entry["fixture"].as_str().unwrap();
        let mut doc = fixture(name);
        for diagnostic in doc.check() {
            let target = serde_json::to_value(&diagnostic.target).unwrap();
            let params = json!({ "target": target });
            if let Err(error) = kition_kit::schema::check_params(&schema, params.as_object().unwrap()) {
                panic!("{name}: {}'s target {target} is not a declared render target: {error}", diagnostic.code);
            }
            let answer =
                as_agent(&mut doc, "file.render", params).unwrap_or_else(|error| panic!("{name}: {}'s target {target}: {error}", diagnostic.code));
            assert!(answer["png"].as_str().is_some_and(|png| !png.is_empty()), "{name}: {} drew nothing", diagnostic.code);
            rendered += 1;
        }
    }
    assert!(rendered >= catalogue().len(), "every fixture's targets: {rendered}");
    // A target that names nothing the table draws is refused, naming the member.
    let mut doc = fixture("basic.ktable");
    let error = as_agent(&mut doc, "file.render", json!({ "target": { "part": "table:none" } })).unwrap_err();
    assert!(error.contains("`target.part`"), "{error}");
}

/// Records that share their primary value: running each fix as it is given sets them all apart. A
/// primary field whose values are not free text has no value the check could choose: the diagnostic
/// says what to set and offers no command.
#[test]
fn the_fix_of_a_duplicate_primary_sets_the_records_apart_as_given() {
    let mut doc = fixture("check-duplicate-primary.ktable");
    let table = doc.execute("file.get", json!({})).unwrap()["result"]["tables"][0].clone();
    for title in ["Write the plan", "Write the plan 2"] {
        doc.execute("record.add", json!({ "tableId": table["id"], "values": { "title": title } })).unwrap();
    }
    let duplicates = |doc: &TableDocument| doc.check().into_iter().filter(|found| found.code == "table.duplicate-primary").collect::<Vec<_>>();
    let found = duplicates(&doc);
    assert_eq!(found.len(), 2, "{found:?}");
    for diagnostic in found {
        let fix = diagnostic.fix.unwrap();
        as_agent(&mut doc, &fix.command, fix.params.unwrap()).unwrap();
    }
    assert!(duplicates(&doc).is_empty(), "{:?}", duplicates(&doc));
    let read = doc.execute("record.list", json!({ "tableId": table["id"] })).unwrap()["result"]["items"].clone();
    let titles: Vec<&str> = read.as_array().unwrap().iter().map(|record| record["values"]["title"].as_str().unwrap()).collect();
    assert_eq!(titles, ["Write the plan", "Write the plan 3", "Write the plan 4", "Write the plan 2"]);

    let numbered = json!({ "title": "Numbered", "fields": [{ "name": "number", "title": "Number", "kind": "number", "primary": true }] });
    let numbered = doc.execute("table.add", numbered).unwrap()["result"]["id"].clone();
    for _ in 0..2 {
        doc.execute("record.add", json!({ "tableId": numbered, "values": { "number": 7 } })).unwrap();
    }
    let found = duplicates(&doc);
    assert!(found.len() == 1 && found[0].fix.is_none() && found[0].message.contains("set values["), "{found:?}");
}
