//! What a table stores follows the stored-value rules (kition-sdk `KitModel` M28 to M30): in the
//! `content.json` of a document using every field type with the options each reads, a view's
//! settings, filters, sorts and groups, a dashboard with widgets, attachments (bytes the session
//! holds and an asset a host keeps) and a document link, no value at any depth is `null` (a
//! member that is not set is left out), no member name is snake_case (the host's own `meta`
//! aside), a field's type is a lower camelCase word, a record's `createdAt` is an ISO 8601 UTC
//! time, an attachment is the shared asset reference `{"asset":"kition-asset:<sha256>","mime",…}`
//! with nothing beside it but the kit's `packed` when the document's package carries the bytes,
//! and a document link is a `kdm.Link`. The schema describes every value the table stores
//! (`KitModel` M31), and the content holds exactly what it describes: the conformance check is
//! clean for that document, read back from its bytes too. The commands and the API keep their
//! words: every value reads back as it was written, and an attachment whose bytes the session holds
//! reads as `kition-blob:`. Every committed `.ktable` (written by the generators) stores no `null`,
//! no snake_case member, only the stored field type words and ISO record times, and conforms to the
//! schema. The minimal file of `docs/format.md` is what the kit stores for a new document with one
//! record, its ids and times aside.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use base64::Engine as _;
use kition_kit::KitDocument;
use kition_kit::kdm::asset::is_asset_ref_value;
use kition_table_kit::TableDocument;
use serde_json::{Map, Value, json};
use std::collections::{HashMap, VecDeque};

/// A command's result (what its answer holds under `result`).
fn run(doc: &mut TableDocument, command: &str, params: Value) -> Value {
    let answer = doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"));
    answer.get("result").cloned().unwrap_or(answer)
}

fn id(value: &Value) -> i64 {
    value["id"].as_i64().unwrap_or_else(|| panic!("no id: {value}"))
}

/// The id of the field named `name` in `table`.
fn field_id(doc: &mut TableDocument, table: i64, name: &str) -> i64 {
    let fields = run(doc, "field.list", json!({ "tableId": table }));
    items(&fields).iter().find(|field| field["name"] == name).map(id).unwrap_or_else(|| panic!("no field {name}: {fields}"))
}

/// A list command's items.
fn items(list: &Value) -> Vec<Value> {
    list.as_array().or_else(|| list["items"].as_array()).cloned().unwrap_or_else(|| panic!("no items: {list}"))
}

const HOSTED: &str = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08";

/// A document using every field type, view settings, a dashboard, attachments and a document
/// link; answers it with the session's attachment value.
fn every_value() -> (TableDocument, Value) {
    let mut doc = TableDocument::create("Every value.ktable", 0, 0).unwrap();
    let people = id(&run(
        &mut doc,
        "table.add",
        json!({ "title": "People", "fields": [{ "name": "name", "title": "Name", "type": "text", "primary": true }, { "name": "age", "title": "Age", "type": "number" }] }),
    ));
    let tasks = id(&run(
        &mut doc,
        "table.add",
        json!({ "title": "Tasks", "fields": [{ "name": "title", "title": "Title", "type": "text", "primary": true }] }),
    ));
    let (name, age, title) = (field_id(&mut doc, people, "name"), field_id(&mut doc, people, "age"), field_id(&mut doc, tasks, "title"));
    let owner = id(&run(
        &mut doc,
        "field.add",
        json!({ "tableId": tasks, "name": "owner", "title": "Owner", "type": "link_to_record", "options": { "target_table_id": people, "allow_multiple": false } }),
    ));
    for (field, ty, options) in [
        ("notes", "long_text", json!({ "showAs": "markdown" })),
        ("points", "number", json!({})),
        ("due", "date", json!({ "date_format": "year_month_day_dash" })),
        ("start", "datetime", json!({ "date_format": "year_month_day_time_zone_slash" })),
        ("stage", "single_select", json!({ "choices": ["Open", "Done"] })),
        ("tags", "multi_select", json!({ "choices": ["red", "blue"] })),
        ("done", "checkbox", json!({})),
        ("site", "url", json!({})),
        ("files", "attachment", json!({})),
        ("brief", "document_link", json!({})),
        ("summary", "ai", json!({ "ai_config": { "type": "summarize", "source_field_id": title, "max_words": 40 } })),
        ("stars", "rating", json!({ "max": 5, "icon": "heart" })),
        ("assignee", "user", json!({})),
        ("owner_name", "lookup", json!({ "link_field_id": owner, "target_field_id": name, "multi_value_mode": "concat" })),
        ("owner_age", "rollup", json!({ "link_field_id": owner, "target_field_id": age, "aggregation": "sum" })),
        ("open", "button", json!({ "label": "Open", "action": { "kind": "open_url", "url": "https://kition.ai" } })),
        ("made", "created_time", json!({})),
        ("changed", "last_modified_time", json!({})),
        ("maker", "created_by", json!({})),
        ("changer", "last_modified_by", json!({})),
        ("number", "auto_number", json!({})),
    ] {
        run(&mut doc, "field.add", json!({ "tableId": tasks, "name": field, "title": field, "type": ty, "options": options }));
    }
    run(&mut doc, "field.add", json!({ "tableId": tasks, "name": "score", "title": "Score", "type": "formula", "formula": "{points} * 2" }));
    let ada = run(&mut doc, "record.add", json!({ "tableId": people, "values": { "name": "Ada", "age": 36 } }));
    let data = base64::engine::general_purpose::STANDARD.encode(b"a picture's bytes");
    let held = run(&mut doc, "attachment.add", json!({ "tableId": tasks, "name": "held.png", "mimeType": "image/png", "data": data }));
    let hosted = json!({ "url": format!("kition-asset:{HOSTED}"), "name": "hosted.png", "mimeType": "image/png", "sizeBytes": 3, "sha256": HOSTED });
    let task = id(&run(
        &mut doc,
        "record.add",
        json!({ "tableId": tasks, "values": {
            "title": "Ship", "notes": "Long **text**", "points": 3, "due": "2026-12-06", "start": "2026-12-06T10:00:00Z", "stage": "Open",
            "tags": ["red", "blue"], "done": true, "site": "https://kition.ai", "files": [held, hosted], "brief": "notes/Plan.md", "stars": 4,
            "assignee": "ada",
        } }),
    ));
    let keys = [ada["row_key"].as_str().unwrap()];
    run(&mut doc, "recordLink.replace", json!({ "tableId": tasks, "recordId": task, "field_id": owner, "target_row_keys": keys }));
    let points = field_id(&mut doc, tasks, "points");
    let stage = field_id(&mut doc, tasks, "stage");
    let view = id(&run(&mut doc, "tableView.add", json!({ "tableId": tasks, "title": "Board", "type": "kanban" })));
    let at = |more: Value| {
        let mut params = json!({ "tableId": tasks, "viewId": view });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        params
    };
    run(&mut doc, "tableView.setConfig", at(json!({ "row_height": "extra_tall", "frozen_column_count": 1 })));
    run(
        &mut doc,
        "tableView.setFilterTree",
        at(json!({ "tree": { "conjunction": "or", "children": [
            { "condition": { "field_id": points, "operator": "greater_than", "value": 2 } },
            { "condition": { "field_id": title, "operator": "isNotEmpty", "value": null } },
        ] } })),
    );
    run(&mut doc, "tableView.setSorts", at(json!({ "items": [{ "field_id": points, "direction": "desc" }] })));
    run(&mut doc, "tableView.setGroups", at(json!({ "items": [{ "field_id": stage, "direction": "asc" }] })));
    run(&mut doc, "tableView.setField", at(json!({ "fieldId": points, "visible": false, "width": 120 })));
    run(&mut doc, "tableView.setField", at(json!({ "fieldId": title, "position": 0, "frozen": true })));
    run(
        &mut doc,
        "field.add",
        json!({ "tableId": tasks, "name": "effort", "title": "Effort", "type": "number", "options": { "column_tone": "blue", "description": "Days of work" } }),
    );
    run(
        &mut doc,
        "dashboard.set",
        json!({ "dashboardId": "d2", "title": "Lists", "order": 2, "source_table_id": tasks,
            "layout": [{ "widget_id": "w3", "x": 0, "y": 0, "w": 12, "h": 4 }],
            "widgets": [
                { "id": "w3", "title": "Open tasks", "type": "table", "description": "What is left",
                    "query": { "aggregation": "count", "columns": ["title", "points"], "limit": 5,
                        "filters": [{ "field_name": "done", "operator": "falsy" }, { "field_name": "stage", "operator": "equals", "value": "Open" }] },
                    "config": { "value_label": "Open", "color": "purple", "category_order": ["Open"] } },
            ] }),
    );
    run(
        &mut doc,
        "dashboard.set",
        json!({ "dashboardId": "d1", "title": "Overview", "order": 1, "source_table_id": tasks,
            "layout": [{ "widget_id": "w1", "x": 0, "y": 0, "w": 4, "h": 2, "min_w": 2, "min_h": 1 }],
            "widgets": [
                { "id": "w1", "title": "Done", "type": "metric", "query": { "aggregation": "count_true", "field_name": "done" }, "value_label": "Done" },
                { "id": "w2", "title": "By stage", "type": "bar", "query": { "aggregation": "count", "group_by_field_name": "stage", "category_order": ["Open", "Done"] } },
            ] }),
    );
    (doc, held)
}

/// Every place below `value` that breaks M28 (a `null`, a snake_case member name), by path; the
/// host's `meta` is the host's.
fn breaks(value: &Value, path: &str, out: &mut Vec<String>) {
    match value {
        Value::Null => out.push(format!("{path}: null")),
        Value::Array(items) => items.iter().enumerate().for_each(|(index, item)| breaks(item, &format!("{path}[{index}]"), out)),
        Value::Object(members) => {
            for (key, member) in members {
                if key == "meta" {
                    continue;
                }
                if key.contains('_') {
                    out.push(format!("{path}.{key}: a snake_case member name"));
                }
                breaks(member, &format!("{path}.{key}"), out);
            }
        }
        _ => {}
    }
}

#[test]
fn a_document_using_every_value_stores_them_by_the_stored_value_rules() {
    let (doc, held) = every_value();
    let content: Value = serde_json::from_slice(&doc.file().replica().content_snapshot().unwrap()).unwrap();
    let objects = content["objects"].as_object().unwrap();
    let of_type = |ty: &'static str| objects.values().filter(move |object| object["$type"] == ty);

    let mut found = Vec::new();
    breaks(&content, "content", &mut found);
    assert!(found.is_empty(), "{found:#?}");

    let types: Vec<&str> = of_type("Field").filter_map(|field| field["type"].as_str()).collect();
    for word in kition_table_file::kdm::words::stored_field_types() {
        assert!(types.contains(&word), "a field of type {word}: {types:?}");
    }
    assert!(types.iter().all(|word| !word.contains('_')), "{types:?}");
    let options = |name: &str| of_type("Field").find(|field| field["name"] == name).map(|field| field["options"].clone()).unwrap();
    assert_eq!(options("summary")["aiConfig"]["kind"], "summarize", "an AI action is told apart by kind: {}", options("summary"));
    assert_eq!(options("due")["dateFormat"], "yearMonthDayDash");
    assert_eq!(options("open")["action"], json!({ "kind": "openUrl", "url": "https://kition.ai" }));

    for record in of_type("Record") {
        let created = record["createdAt"].as_str().unwrap_or_else(|| panic!("a record's createdAt is a time: {record}"));
        let millis = kition_table_file::kdm::times::millis(&json!(created)).unwrap_or_else(|| panic!("{created}"));
        assert_eq!(created, kition_table_file::kdm::times::text(millis), "an ISO 8601 UTC time");
    }

    let task = of_type("Record").find(|record| record["cells"].as_object().unwrap().len() > 5).unwrap();
    let cells: Vec<&Value> = task["cells"].as_object().unwrap().values().collect();
    let files = cells.iter().find(|cell| cell.as_array().is_some_and(|items| items.len() == 2 && items.iter().all(Value::is_object))).unwrap();
    let held_hash = held["sha256"].as_str().unwrap();
    assert_eq!(
        **files,
        json!([
            { "asset": format!("kition-asset:{held_hash}"), "mime": "image/png", "name": "held.png", "size": 17, "packed": true },
            { "asset": format!("kition-asset:{HOSTED}"), "mime": "image/png", "name": "hosted.png", "size": 3 },
        ]),
        "attachments are asset references; the one whose bytes the package carries says so"
    );
    assert!(files.as_array().unwrap().iter().all(is_asset_ref_value));
    assert!(cells.contains(&&json!({ "kind": "link", "target": { "path": "notes/Plan.md" } })), "a document link is a kdm.Link: {cells:?}");

    let report = kition_kit::kdm::testing::conformance(doc.file().replica()).unwrap();
    assert!(report.is_clean(), "{report}");
}

/// The schema describes every value a table stores (`KitModel` M31): nothing is undescribed, every
/// type it names resolves, and the document using every value holds what the schema describes, the
/// view's columns, a dashboard's widgets with their places, queries and settings, the editor's own
/// options and the attachments as `Attachment`s among them. Read back from its saved bytes, it
/// conforms too.
#[test]
fn a_document_using_every_value_conforms_to_the_schema() {
    let (doc, _) = every_value();
    let content: Value = serde_json::from_slice(&doc.file().replica().content_snapshot().unwrap()).unwrap();
    let objects = content["objects"].as_object().unwrap();
    let held = |ty: &str, field: &str| objects.values().any(|object| object["$type"] == ty && object.get(field).is_some());
    for (ty, field) in [
        ("View", "config"),
        ("View", "hiddenFields"),
        ("View", "layout"),
        ("View", "widths"),
        ("Filter", "value"),
        ("Field", "options"),
        ("Dashboard", "config"),
        ("Widget", "query"),
        ("Widget", "settings"),
        ("Widget", "layout"),
        ("Record", "cells"),
    ] {
        assert!(held(ty, field), "a {ty} with `{field}`");
    }
    let report = kition_kit::kdm::testing::conformance(doc.file().replica()).unwrap();
    assert!(report.is_clean(), "{report}");
    let back = kition_table_file::TableFile::open_bytes(&doc.saved_bytes().unwrap()).unwrap();
    let report = kition_kit::kdm::testing::conformance(back.replica()).unwrap();
    assert!(report.is_clean(), "read back from its .ktable:\n{report}");
}

#[test]
fn every_value_reads_back_in_the_words_it_was_written() {
    let (mut doc, held) = every_value();
    let tasks = run(&mut doc, "table.list", json!({}));
    let tasks = items(&tasks).iter().find(|table| table["title"] == "Tasks").map(id).unwrap();
    let fields = run(&mut doc, "field.list", json!({ "tableId": tasks })).to_string();
    for word in [
        "long_text",
        "single_select",
        "link_to_record",
        "last_modified_by",
        "\"ai_config\"",
        "\"type\":\"summarize\"",
        "year_month_day_dash",
        "open_url",
    ] {
        assert!(fields.contains(word), "{word} reads back: {fields}");
    }
    let records = run(&mut doc, "record.list", json!({ "tableId": tasks })).to_string();
    assert!(records.contains(&format!("\"url\":\"kition-blob:{}\"", held["sha256"].as_str().unwrap())), "the session's bytes: {records}");
    assert!(records.contains(&format!("\"url\":\"kition-asset:{HOSTED}\"")), "the host's asset: {records}");
    assert!(records.contains("\"notes/Plan.md\""), "{records}");
    let mut back = TableDocument::open("Every value.ktable", &doc.saved_bytes().unwrap()).unwrap();
    let again = run(&mut back, "record.list", json!({ "tableId": tasks })).to_string();
    assert!(again.contains(&format!("\"url\":\"kition-blob:{}\"", held["sha256"].as_str().unwrap())), "a package's bytes are the session's: {again}");
}

/// The committed `.ktable` files (the conformance fixtures and the case inputs).
fn committed() -> Vec<std::path::PathBuf> {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut found = Vec::new();
    let mut stack: Vec<std::path::PathBuf> = ["conformance", "cases"].iter().map(|dir| repo.join(dir)).collect();
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|extension| extension == "ktable") {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

#[test]
fn every_committed_file_stores_its_values_by_the_stored_value_rules() {
    let files = committed();
    assert!(files.len() >= 15, "{files:?}");
    let stored_types = kition_table_file::kdm::words::stored_field_types();
    let mut found = Vec::new();
    for path in files {
        let doc = kition_table_file::TableFile::open_bytes(&std::fs::read(&path).unwrap()).unwrap_or_else(|error| panic!("{path:?}: {error}"));
        let content: Value = serde_json::from_slice(&doc.replica().content_snapshot().unwrap()).unwrap();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        breaks(&content, &name, &mut found);
        let report = kition_kit::kdm::testing::conformance(doc.replica()).unwrap();
        if !report.is_clean() {
            found.push(format!("{}: does not conform to the schema (KitModel M31):\n{report}", path.display()));
        }
        for object in content["objects"].as_object().unwrap().values() {
            if object["$type"] == "Field" && !object["type"].as_str().is_some_and(|word| stored_types.contains(&word)) {
                found.push(format!("{name}: a field of type {}", object["type"]));
            }
            if object["$type"] == "Record" && object.get("createdAt").is_some_and(|created| !created.is_string()) {
                found.push(format!("{name}: a record created at {}", object["createdAt"]));
            }
        }
    }
    assert!(found.is_empty(), "{}", found.join("\n"));
}

/// The JSON block of `docs/format.md`'s "A minimal file" section.
fn minimal_file_on_the_format_page() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/format.md");
    let page = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let section = page.split_once("## A minimal file").map_or("", |(_, rest)| rest);
    let block = section.split_once("```json\n").and_then(|(_, rest)| rest.split_once("\n```")).map(|(block, _)| block);
    let block = block.unwrap_or_else(|| panic!("docs/format.md: no ```json block under \"A minimal file\""));
    serde_json::from_str(block).unwrap_or_else(|error| panic!("docs/format.md: the minimal file is not JSON: {error}"))
}

/// `value` with every string and member name that `ids` names replaced by its pair.
fn rename(value: &Value, ids: &HashMap<String, String>) -> Value {
    match value {
        Value::String(text) => Value::String(ids.get(text).cloned().unwrap_or_else(|| text.clone())),
        Value::Array(items) => Value::Array(items.iter().map(|item| rename(item, ids)).collect()),
        Value::Object(members) => {
            Value::Object(members.iter().map(|(key, member)| (ids.get(key).cloned().unwrap_or_else(|| key.clone()), rename(member, ids))).collect())
        }
        other => other.clone(),
    }
}

/// `stored` (a `content.json`) with the ids the kit minted replaced by the page's, paired by where
/// they stand (the document's id, the base, every list in order, every reference, every cell by
/// its field), and each time a write stamped (`createdAt`, `updatedAt`) replaced by the page's
/// once it is checked to be an ISO 8601 UTC time: the kit mints new ones for every document.
fn as_on_the_page(stored: &Value, page: &Value) -> Value {
    let objects = |content: &Value| content["objects"].as_object().cloned().unwrap_or_default();
    let (ours, theirs) = (objects(stored), objects(page));
    let base = |objects: &Map<String, Value>| objects.iter().find(|(_, object)| object["$type"] == "Base").map(|(id, _)| id.clone());
    let mut ids: HashMap<String, String> = HashMap::new();
    if let (Some(ours), Some(theirs)) = (stored["docId"].as_str(), page["docId"].as_str()) {
        ids.insert(ours.to_owned(), theirs.to_owned());
    }
    let mut queue: VecDeque<(String, String)> = base(&ours).zip(base(&theirs)).into_iter().collect();
    let pair = |queue: &mut VecDeque<(String, String)>, left: &Value, right: &Value| {
        if let (Some(left), Some(right)) = (left.as_str(), right.as_str())
            && ours.contains_key(left)
        {
            queue.push_back((left.to_owned(), right.to_owned()));
        }
    };
    let mut records = Vec::new();
    loop {
        while let Some((left, right)) = queue.pop_front() {
            if ids.contains_key(&left) {
                continue;
            }
            ids.insert(left.clone(), right.clone());
            let (Some(Value::Object(object)), Some(other)) = (ours.get(&left), theirs.get(&right)) else { continue };
            for (name, value) in object {
                match value {
                    Value::Array(items) => items.iter().zip(other[name].as_array().into_iter().flatten()).for_each(|(l, r)| pair(&mut queue, l, r)),
                    Value::String(_) => pair(&mut queue, value, &other[name]),
                    _ => {}
                }
            }
            if object.contains_key("cells") {
                records.push((left, right));
            }
        }
        for (left, right) in std::mem::take(&mut records) {
            let theirs_cells = &theirs[&right]["cells"];
            for (field, value) in ours[&left]["cells"].as_object().into_iter().flatten() {
                let Some(field) = ids.get(field) else { continue };
                match value {
                    Value::Array(items) => {
                        items.iter().zip(theirs_cells[field].as_array().into_iter().flatten()).for_each(|(l, r)| pair(&mut queue, l, r))
                    }
                    _ => pair(&mut queue, value, &theirs_cells[field]),
                }
            }
        }
        if queue.is_empty() {
            break;
        }
    }
    let mut out = rename(stored, &ids);
    for (id, object) in out["objects"].as_object_mut().into_iter().flatten() {
        for member in ["createdAt", "updatedAt"] {
            let Some(time) = object.get(member).and_then(Value::as_str).map(str::to_owned) else { continue };
            let millis = kition_table_file::kdm::times::millis(&json!(time)).unwrap_or_else(|| panic!("{id} {member}: {time}"));
            assert_eq!(time, kition_table_file::kdm::times::text(millis), "{id} {member}: an ISO 8601 UTC time");
            if let Some(theirs) = page["objects"][id.as_str()].get(member).filter(|value| value.is_string()) {
                object[member] = theirs.clone();
            }
        }
    }
    out
}

/// The minimal file `docs/format.md` shows is what the kit stores for a new document (the starter
/// table) with one record, but for the ids and times it mints; and it conforms to the schema.
#[test]
fn the_minimal_file_on_the_format_page_is_what_the_kit_stores() {
    let mut doc = TableDocument::create("Plan.ktable", 0, 0).unwrap();
    run(&mut doc, "record.add", json!({ "tableId": 1, "values": { "title": "Write the plan", "status": "To do" } }));
    let stored: Value = serde_json::from_slice(&doc.file().replica().content_snapshot().unwrap()).unwrap();
    let page = minimal_file_on_the_format_page();
    let stored = as_on_the_page(&stored, &page);
    let pretty = serde_json::to_string_pretty(&stored).unwrap_or_default();
    assert!(stored == page, "docs/format.md's minimal file is not what the kit stores; the kit stores:\n{pretty}");
    let report = kition_kit::kdm::testing::conformance(doc.file().replica()).unwrap();
    assert!(report.is_clean(), "{report}");
}
