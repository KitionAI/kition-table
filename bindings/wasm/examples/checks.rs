//! Writes the conformance fixtures (`conformance/`, KHP conformance): `basic.ktable` (no
//! diagnostics), `edit.json` (steps that change it), and one `check-<code>.ktable` per code of
//! `agent/checks.json`, on which `table_check` reports that code. Every fixture is made with the
//! engine's own commands from a new document (its starter table "Tasks": `title`, the required
//! primary field, `status`, a single select of "To do", "In progress", "Done", and `notes`).
//!
//! `cargo run -p kition-table-kit --example checks -- conformance [fixture names]` (with names,
//! only those are written; the others keep their bytes).
//!
//! `cargo run -p kition-table-kit --example checks -- --cases cases` writes the eval cases' inputs
//! ([`case_inputs`]): copies of conformance fixtures, and a file of their own, whose fields have
//! the object ids the cases' expected results name (`bindings/wasm/tests/eval_case_ids.rs`).
//!
//! Run both with `KITION_REPRODUCIBLE_IDS` and `SOURCE_DATE_EPOCH` set (the same number, a time
//! in seconds): every other id then comes from a counter, and every time is that one, so the
//! same commands write the same bytes.

use kition_kit::KitDocument;
use kition_table_file::ObjectKind;
use kition_table_file::container;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

/// The starter table's id: the first table of a new document.
const TASKS: i64 = 1;

fn call(doc: &mut TableDocument, command: &str, params: Value) -> Result<Value, String> {
    doc.execute(command, params).map(|answer| answer["result"].clone())
}

fn id(value: &Value) -> Result<i64, String> {
    value["id"].as_i64().ok_or_else(|| format!("no id in {value}"))
}

fn task(doc: &mut TableDocument, values: Value) -> Result<Value, String> {
    call(doc, "record.add", json!({ "tableId": TASKS, "values": values }))
}

fn field(doc: &mut TableDocument, table: i64, spec: Value) -> Result<i64, String> {
    let mut params = json!({ "tableId": table });
    if let (Some(target), Some(spec)) = (params.as_object_mut(), spec.as_object()) {
        target.extend(spec.clone());
    }
    id(&call(doc, "field.add", params)?)
}

/// A second table, "Projects", with one record.
fn projects(doc: &mut TableDocument) -> Result<i64, String> {
    let table = id(&call(doc, "table.add", json!({ "title": "Projects" }))?)?;
    call(doc, "record.add", json!({ "tableId": table, "values": { "title": "Launch" } }))?;
    Ok(table)
}

fn table(name: &str, build: impl FnOnce(&mut TableDocument) -> Result<(), String>) -> Result<Vec<u8>, String> {
    let mut doc = TableDocument::create(name, 0, 0)?;
    build(&mut doc)?;
    doc.save(None)
}

fn main() -> Result<(), String> {
    let first = std::env::args().nth(1).ok_or("usage: checks <conformance folder> [fixture names] | checks --cases <cases folder>")?;
    if first == "--cases" {
        let dir = std::path::PathBuf::from(std::env::args().nth(2).ok_or("usage: checks --cases <cases folder>")?);
        for (path, bytes) in case_inputs()? {
            let path = dir.join(path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
            }
            std::fs::write(path, bytes).map_err(|error| error.to_string())?;
        }
        return Ok(());
    }
    let dir = std::path::PathBuf::from(first);
    let only: Vec<String> = std::env::args().skip(2).collect();
    std::fs::create_dir_all(&dir).map_err(|error| error.to_string())?;
    let all = fixtures()?;
    for (name, bytes) in &all {
        if only.is_empty() || only.iter().any(|wanted| wanted == name) {
            std::fs::write(dir.join(name), bytes).map_err(|error| error.to_string())?;
        }
    }
    if only.is_empty() || only.iter().any(|wanted| wanted == "edit.json") {
        // As an agent writes it: the table and its fields by their typed ids.
        // The basic fixture of this run, whose ids the steps name.
        let basic = all.iter().find(|(name, _)| *name == "basic.ktable").ok_or("no basic fixture")?.1.clone();
        let doc = TableDocument::open("basic.ktable", &basic)?;
        let table = format!("table:{}", doc.file().tool_id(kition_table_file::ObjectKind::Table, TASKS).ok_or("no tasks table")?);
        let fields = doc.file().list_fields(TASKS).map_err(|error| error.to_string())?;
        let field = |name: &str| {
            fields
                .iter()
                .find(|field| field.name == name)
                .map(|field| format!("field:{}", doc.file().tool_id(kition_table_file::ObjectKind::Field, field.id).unwrap_or_default()))
        };
        let (title, status) = (field("title").ok_or("no title")?, field("status").ok_or("no status")?);
        let edit = json!({ "steps": [{ "command": "record.add", "params": { "table": table, "records": [{ "values": { title: "Ship the plan", status: "In progress" } }] } }] });
        let text = serde_json::to_string_pretty(&edit).map_err(|error| error.to_string())?;
        std::fs::write(dir.join("edit.json"), format!("{text}\n")).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The starter table's fields of the basic fixture, by local id, with the object ids the eval
/// cases on it name: `title`, `status`, `notes`.
const TASK_FIELDS: [(i64, &str); 3] =
    [(1, "01a169aa-ff23-7691-b372-5f1eec0dcd5e"), (2, "01a169aa-ff23-7691-b372-5f1f53a79ace"), (3, "01a169aa-ff23-7691-b372-5f20579c9f54")];

/// The fields of the field-type-mismatch fixture, by local id, with the object ids its eval case
/// names: `title`, `status`, `notes`, `effort`.
const EFFORT_FIELDS: [(i64, &str); 4] = [
    (1, "01a169aa-ff41-7257-9248-148cc2984ea0"),
    (2, "01a169aa-ff41-7257-9248-148d9c4155ca"),
    (3, "01a169aa-ff41-7257-9248-148e40f1f662"),
    (4, "01a169aa-ff42-7189-b76e-6dac6ca3cda0"),
];

/// The eval cases' inputs, by path under `cases/`: the conformance fixtures they copy (built in
/// the same run, so every other id is the fixture's) with their fields at the object ids the
/// cases name, and the two-table trip file.
pub fn case_inputs() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    let fixtures = fixtures()?;
    let fixture = |name: &str| fixtures.iter().find(|(file, _)| *file == name).map(|(_, bytes)| bytes.clone()).ok_or(format!("no fixture {name}"));
    let tasks = with_field_ids(&fixture("basic.ktable")?, &TASK_FIELDS)?;
    let effort = with_field_ids(&fixture("check-field-type-mismatch.ktable")?, &EFFORT_FIELDS)?;
    Ok(vec![
        ("table.agent.act/new-task/input/tasks.ktable", tasks.clone()),
        ("table.agent.observe/done-follows/input/tasks.ktable", tasks.clone()),
        ("table.agent.conversation/open-work-view/input/tasks.ktable", tasks),
        ("table.agent.recover/number-as-word/input/effort.ktable", effort),
        ("table.agent.context/two-tables-one-run/input/trip.ktable", trip()?),
    ])
}

/// Two tables: Notes (the starter table, retitled, with two notes) and Packing (Item, Packed, with
/// three items).
fn trip() -> Result<Vec<u8>, String> {
    let mut doc = TableDocument::create("trip.ktable", 0, 0)?;
    call(&mut doc, "table.set", json!({ "tableId": TASKS, "title": "Notes" }))?;
    task(&mut doc, json!({ "title": "Ask about visas" }))?;
    task(&mut doc, json!({ "title": "Find a sitter" }))?;
    let packing = id(&doc.call(
        "table.add",
        &json!({ "title": "Packing", "fields": [
            { "name": "item", "title": "Item", "kind": "text", "primary": true },
            { "name": "packed", "title": "Packed", "kind": "checkbox" },
        ] }),
    )?["result"])?;
    for item in ["Passport", "Charger", "Boots"] {
        call(&mut doc, "record.add", json!({ "tableId": packing, "values": { "item": item } }))?;
    }
    doc.save(None)
}

/// `bytes` (a file the engine wrote) with the fields of its first table at the object ids `ids`
/// names (`(local id, object id)`), every reference to them included, saved again by the engine.
fn with_field_ids(bytes: &[u8], ids: &[(i64, &str)]) -> Result<Vec<u8>, String> {
    let doc = TableDocument::open("input.ktable", bytes)?;
    let mut parts = container::read(bytes).map_err(|error| error.to_string())?;
    let mut content = String::from_utf8(parts.content).map_err(|error| error.to_string())?;
    for (field, wanted) in ids {
        if doc.file().owner_table(ObjectKind::Field, *field) != Some(TASKS) {
            return Err(format!("no field {field} in the first table"));
        }
        let made = doc.file().tool_id(ObjectKind::Field, *field).ok_or(format!("no field {field}"))?;
        if !content.contains(&made) {
            return Err(format!("the content does not name the field {made}"));
        }
        content = content.replace(&made, wanted);
    }
    parts.content = content.into_bytes();
    let renamed = container::write(&parts).map_err(|error| error.to_string())?;
    // Opened and saved again: the content as the engine writes it.
    TableDocument::open("input.ktable", &renamed)?.save(None)
}

/// Every `.ktable` fixture, by file name.
pub fn fixtures() -> Result<Vec<(&'static str, Vec<u8>)>, String> {
    Ok(vec![
        (
            "basic.ktable",
            table("Tasks.ktable", |doc| {
                task(doc, json!({ "title": "Write the plan", "status": "To do" }))?;
                task(doc, json!({ "title": "Review the plan", "status": "Done", "notes": "Looks good" }))?;
                Ok(())
            })?,
        ),
        (
            "check-broken-link.ktable",
            table("Links.ktable", |doc| {
                let target = projects(doc)?;
                field(doc, TASKS, json!({ "title": "Project", "kind": "linkToRecord", "options": { "targetTable": target } }))?;
                task(doc, json!({ "title": "Write the plan" }))?;
                call(doc, "table.delete", json!({ "tableId": target })).map(|_| ())
            })?,
        ),
        (
            "check-broken-lookup.ktable",
            table("Lookups.ktable", |doc| {
                let target = projects(doc)?;
                let link = field(doc, TASKS, json!({ "title": "Project", "kind": "linkToRecord", "options": { "targetTable": target } }))?;
                let target_title = call(doc, "field.list", json!({ "tableId": target }))?;
                let read = target_title
                    .as_array()
                    .or_else(|| target_title["items"].as_array())
                    .and_then(|fields| fields.first())
                    .map(id)
                    .ok_or("no field in Projects")??;
                field(doc, TASKS, json!({ "title": "Project name", "kind": "lookup", "options": { "linkField": link, "targetField": read } }))?;
                task(doc, json!({ "title": "Write the plan" }))?;
                call(doc, "field.delete", json!({ "tableId": TASKS, "fieldId": link })).map(|_| ())
            })?,
        ),
        (
            "check-dashboard-missing-table.ktable",
            table("Dashboards.ktable", |doc| {
                let target = projects(doc)?;
                call(
                    doc,
                    "dashboard.set",
                    json!({ "dashboardId": "projects", "title": "Projects", "sourceTable": target, "layout": [], "widgets": [] }),
                )?;
                call(doc, "table.delete", json!({ "tableId": target })).map(|_| ())
            })?,
        ),
        (
            "check-formula-error.ktable",
            table("Formulas.ktable", |doc| {
                field(doc, TASKS, json!({ "title": "Score", "kind": "formula", "formula": "1 +" }))?;
                task(doc, json!({ "title": "Write the plan" })).map(|_| ())
            })?,
        ),
        (
            "check-formula-unknown-field.ktable",
            table("Formulas.ktable", |doc| {
                field(doc, TASKS, json!({ "title": "Score", "kind": "formula", "formula": "{effort} * 2" }))?;
                task(doc, json!({ "title": "Write the plan" })).map(|_| ())
            })?,
        ),
        (
            "check-field-type-mismatch.ktable",
            table("Types.ktable", |doc| {
                field(doc, TASKS, json!({ "title": "Effort", "kind": "number" }))?;
                task(doc, json!({ "title": "Write the plan", "effort": "three" })).map(|_| ())
            })?,
        ),
        (
            "check-select-option-missing.ktable",
            table("Options.ktable", |doc| task(doc, json!({ "title": "Write the plan", "status": "Blocked" })).map(|_| ()))?,
        ),
        (
            "check-required-empty.ktable",
            table("Required.ktable", |doc| {
                task(doc, json!({ "title": "Write the plan" }))?;
                // The notes field becomes required after the record was written without notes.
                call(doc, "field.set", json!({ "tableId": TASKS, "fieldId": 3, "required": true })).map(|_| ())
            })?,
        ),
        (
            "check-duplicate-primary.ktable",
            table("Duplicates.ktable", |doc| {
                task(doc, json!({ "title": "Write the plan" }))?;
                task(doc, json!({ "title": "Write the plan" })).map(|_| ())
            })?,
        ),
    ])
}
