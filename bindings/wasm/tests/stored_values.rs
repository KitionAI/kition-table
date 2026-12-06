//! What a table stores follows the stored-value rules (kition-sdk `KitModel` M28 to M30): in the
//! `content.json` of a document using every field type with the options each reads, a view's
//! settings, filters, sorts and groups, a dashboard with widgets, attachments (bytes the session
//! holds and an asset a host keeps) and a document link, no value at any depth is `null` (a
//! member that is not set is left out), no member name is snake_case (the host's own `meta`
//! aside), a field's type is a lower camelCase word, a record's `createdAt` is an ISO 8601 UTC
//! time, an attachment is the shared asset reference `{"asset":"kition-asset:<sha256>","mime",…}`
//! with nothing beside it but the kit's `packed` when the document's package carries the bytes,
//! and a document link is a `kdm.Link`; and the
//! content holds no value of another kind or shape than the schema declares (the conformance
//! check's violations). The commands and the API keep their words: every value reads back as it
//! was written, and an attachment whose bytes the session holds reads as `kition-blob:`. Every
//! committed `.ktable` (written by the generators) stores no `null`, no snake_case member, only the
//! stored field type words and ISO record times.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use base64::Engine as _;
use kition_kit::KitDocument;
use kition_kit::kdm::asset::is_asset_ref_value;
use kition_table_kit::TableDocument;
use serde_json::{Value, json};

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
    assert!(report.violations.is_empty(), "{report}");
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
        for object in content["objects"].as_object().unwrap().values() {
            if object["$type"] == "Field" && !object["type"].as_str().is_some_and(|word| stored_types.contains(&word)) {
                found.push(format!("{name}: a field of type {}", object["type"]));
            }
            if object["$type"] == "Record" && object.get("createdAt").is_some_and(|created| !created.is_string()) {
                found.push(format!("{name}: a record created at {}", object["createdAt"]));
            }
        }
    }
    assert!(found.is_empty(), "{found:#?}");
}
